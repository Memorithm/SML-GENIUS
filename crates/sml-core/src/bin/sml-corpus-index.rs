#![forbid(unsafe_code)]
//! R1 bounded immutable metadata index. Exact keys and provenance links only;
//! no approximation, corpus split, review, or training admission is made here.
use sml_core::elastic_ngram_paged_sha::{hex, parse_hex, sha256, Sha256};
use std::cmp::Reverse;
use std::collections::{BTreeSet, BinaryHeap};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

type R<T> = Result<T, Box<dyn std::error::Error>>;
const MAGIC: &[u8; 8] = b"SMLIDX1\n";
const EDGE_MAGIC: &[u8; 8] = b"SMLEDG1\n";
const HEADER: &str = "document\traw_sha256\tnormalized_sha256\tmetadata_sha256\tsource_family\tauthor_group\ttranslation_group\n";
const SIZE: usize = 97;
const MAX_ROWS: usize = 8192;
const MAX_LINE: u64 = 1024;
const MAX_SEGMENTS: usize = 32;
const MAX_POSTINGS: u64 = 600_000;
const MAX_WIDE_POSTINGS: u64 = 6_000_000;
const MAX_WIDE_NEAR_PAIRS: usize = 1_000_000;
const MAX_WIDE_NEAR_READ: u64 = 16 * 1024 * 1024 * 1024;
type Digest = [u8; 32];
type Posting = [u8; SIZE];
fn fail<T>(s: &str) -> R<T> {
    Err(s.into())
}
fn exact_pin(s: &str) -> R<Digest> {
    if s.len() != 64
        || !s
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    {
        return fail("noncanonical digest");
    }
    let p = parse_hex(s).ok_or("invalid digest")?;
    if p == [0; 32] {
        return fail("zero digest");
    }
    Ok(p)
}
fn token(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
        && s != "."
        && s != ".."
}
fn key(kind: u8, s: &str) -> Digest {
    let mut h = Sha256::default();
    h.update(b"SML_CORPUS_INDEX_KEY_V1\0");
    h.update(&[kind]);
    h.update(s.as_bytes());
    h.finish()
}
fn posting(kind: u8, k: Digest, id: Digest, record: Digest) -> Posting {
    let mut p = [0; SIZE];
    p[0] = kind;
    p[1..33].copy_from_slice(&k);
    p[33..65].copy_from_slice(&id);
    p[65..].copy_from_slice(&record);
    p
}
fn absolute_file(path: &Path) -> R<File> {
    if !path.is_absolute() || path.canonicalize()? != path || !fs::symlink_metadata(path)?.is_file()
    {
        return fail("input path alias or nonregular file");
    }
    let f = File::open(path)?;
    if !f.metadata()?.is_file() {
        return fail("opened nonregular file");
    }
    Ok(f)
}
fn stage(out: &Path) -> R<PathBuf> {
    if !out.is_absolute()
        || out.exists()
        || out.is_symlink()
        || out.parent().ok_or("not a child")?.canonicalize()? != out.parent().unwrap()
    {
        return fail("output exists or alias");
    }
    let millis = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let p = out
        .parent()
        .unwrap()
        .join(format!(".sml-index-{}-{millis}", std::process::id()));
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new().mode(0o700).create(&p)?;
    }
    #[cfg(not(unix))]
    fs::create_dir(&p)?;
    Ok(p)
}
fn publish(staged: &Path, out: &Path) -> R<()> {
    if out.exists() || out.is_symlink() {
        return fail("output already exists");
    }
    File::open(staged)?.sync_all()?;
    fs::rename(staged, out)?;
    File::open(out.parent().ok_or("no parent")?)?.sync_all()?;
    Ok(())
}
struct Writer {
    file: BufWriter<File>,
    h: Sha256,
    count: u64,
}
impl Writer {
    fn new(path: &Path, magic: &[u8; 8], source: &Digest) -> R<Self> {
        let mut s = Self {
            file: BufWriter::new(OpenOptions::new().write(true).create_new(true).open(path)?),
            h: Sha256::default(),
            count: 0,
        };
        s.write(magic)?;
        s.write(source)?;
        Ok(s)
    }
    fn write(&mut self, bytes: &[u8]) -> R<()> {
        self.file.write_all(bytes)?;
        self.h.update(bytes);
        Ok(())
    }
    fn append(&mut self, p: &Posting) -> R<()> {
        self.count = self.count.checked_add(1).ok_or("count overflow")?;
        self.write(p)
    }
    fn finish(mut self) -> R<(Digest, u64)> {
        self.file.flush()?;
        self.file.get_ref().sync_all()?;
        Ok((self.h.finish(), self.count))
    }
}
fn read_line<B: BufRead>(r: &mut B, line: &mut Vec<u8>) -> R<bool> {
    read_line_cap(r, line, MAX_LINE)
}
fn read_line_cap<B: BufRead>(r: &mut B, line: &mut Vec<u8>, cap: u64) -> R<bool> {
    line.clear();
    let n = r.take(cap + 1).read_until(b'\n', line)?;
    if n == 0 {
        return Ok(false);
    }
    if n as u64 > cap || !line.ends_with(b"\n") || line.contains(&b'\r') {
        return fail("invalid line framing or bound");
    }
    Ok(true)
}
fn receipt(dir: &Path, text: &str) -> R<()> {
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dir.join("receipt.tsv"))?;
    f.write_all(text.as_bytes())?;
    f.sync_all()?;
    Ok(())
}
fn build(input: &Path, pin: Digest, out: &Path, max_rows: usize) -> R<()> {
    if max_rows == 0 || max_rows > MAX_ROWS {
        return fail("row cap");
    }
    let mut r = BufReader::new(absolute_file(input)?);
    let mut h = Sha256::default();
    let mut line = Vec::new();
    if !read_line(&mut r, &mut line)? || line != HEADER.as_bytes() {
        return fail("bad input header");
    }
    h.update(&line);
    let mut rows = 0;
    let mut postings = Vec::new();
    let mut ids = BTreeSet::new();
    while read_line(&mut r, &mut line)? {
        rows += 1;
        if rows > max_rows {
            return fail("row cap exceeded");
        }
        h.update(&line);
        let fields = std::str::from_utf8(&line[..line.len() - 1])?
            .split('\t')
            .collect::<Vec<_>>();
        if fields.len() != 7
            || ![fields[0], fields[4], fields[5], fields[6]]
                .iter()
                .all(|s| token(s))
        {
            return fail("invalid metadata row");
        }
        let raw = exact_pin(fields[1])?;
        let norm = exact_pin(fields[2])?;
        exact_pin(fields[3])?;
        let id = key(0, fields[0]);
        if !ids.insert(id) {
            return fail("duplicate document in batch");
        }
        let record = sha256(&line);
        for (kind, k) in [
            (0, id),
            (1, raw),
            (2, norm),
            (3, key(3, fields[4])),
            (4, key(4, fields[5])),
            (5, key(5, fields[6])),
        ] {
            postings.push(posting(kind, k, id, record));
        }
    }
    if rows == 0 || h.finish() != pin {
        return fail("empty or input digest mismatch");
    }
    write_segment(postings, pin, out, rows, 0, "metadata_fixture")
}
fn write_segment(
    mut postings: Vec<Posting>,
    pin: Digest,
    out: &Path,
    rows: usize,
    body_bytes: u64,
    kind: &str,
) -> R<()> {
    postings.sort_unstable();
    let staged = stage(out)?;
    let mut w = Writer::new(&staged.join("index.bin"), MAGIC, &pin)?;
    for p in &postings {
        w.append(p)?;
    }
    let (digest, count) = w.finish()?;
    receipt(&staged,&format!("schema\tSML_CORPUS_INDEX_SEGMENT_R1\nsource_sha256\t{}\nsegment_sha256\t{}\nrecords\t{rows}\npostings\t{count}\nsource_kind\t{kind}\nverified_body_bytes\t{body_bytes}\nadmitted\tfalse\n",hex(&pin),hex(&digest)))?;
    publish(&staged, out)?;
    println!("SEGMENT_COMMITTED {} {rows} {count}", hex(&digest));
    Ok(())
}
const CANDIDATE_HEADER:&str="document\tpath\tbytes\tsha256\tsource\trevision\turl\ttitle\tcreator\tauthor_group\tsource_family\ttranslation_group\tlanguage\tdomain\tlicense\n";
fn pinned_bytes(path: &Path, pin: Digest, cap: u64) -> R<Vec<u8>> {
    let mut b = Vec::new();
    absolute_file(path)?.take(cap + 1).read_to_end(&mut b)?;
    if b.is_empty() || b.len() as u64 > cap || sha256(&b) != pin {
        return fail("table digest or bound");
    }
    Ok(b)
}
fn build_candidates(root: &Path, pin: Digest, out: &Path, max_rows: usize, byte_cap: u64) -> R<()> {
    if max_rows == 0 || max_rows > MAX_ROWS || byte_cap == 0 || byte_cap > 64 * 1024 * 1024 {
        return fail("candidate row/body cap");
    }
    if !root.is_absolute()
        || root.canonicalize()? != root
        || !root.is_dir()
        || out.starts_with(root)
        || root.starts_with(out)
    {
        return fail("candidate root alias or overlap");
    }
    let table = pinned_bytes(&root.join("candidates.tsv"), pin, 16 * 1024 * 1024)?;
    let mut r = BufReader::new(std::io::Cursor::new(table));
    let mut line = Vec::new();
    let mut h = Sha256::default();
    if !read_line_cap(&mut r, &mut line, 32768)? || line != CANDIDATE_HEADER.as_bytes() {
        return fail("candidate header");
    }
    h.update(&line);
    let mut rows = 0;
    let mut total = 0;
    let mut ids = BTreeSet::new();
    let mut paths = BTreeSet::new();
    let mut postings = Vec::new();
    while read_line_cap(&mut r, &mut line, 32768)? {
        h.update(&line);
        rows += 1;
        if rows > max_rows {
            return fail("candidate row cap");
        }
        let c = std::str::from_utf8(&line[..line.len() - 1])?
            .split('\t')
            .collect::<Vec<_>>();
        if c.len() != 15 || ![c[0], c[9], c[10], c[11]].into_iter().all(token) {
            return fail("candidate metadata shape");
        }
        if c[1].is_empty()
            || c[1].chars().any(|x| x.is_control() || x == '\\')
            || c[1]
                .split('/')
                .any(|p| p.is_empty() || p == "." || p == "..")
            || Path::new(c[1]).is_absolute()
        {
            return fail("candidate unsafe path");
        }
        let p = root.join(c[1]);
        let id = key(0, c[0]);
        if !ids.insert(id) || !paths.insert(p.clone()) {
            return fail("candidate duplicate identity or path");
        }
        let n = c[2].parse::<u64>()?;
        let hash = exact_pin(c[3])?;
        if !(128..=BODY_LIMIT).contains(&n) || n > byte_cap - total {
            return fail("candidate body budget");
        }
        let mut bytes = Vec::new();
        absolute_file(&p)?.take(n + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 != n || sha256(&bytes) != hash {
            return fail("candidate raw digest mismatch");
        }
        total += n;
        let text = std::str::from_utf8(&bytes)?;
        let norm = text
            .split_whitespace()
            .map(str::to_lowercase)
            .collect::<Vec<_>>()
            .join(" ");
        if norm.is_empty() {
            return fail("empty normalized candidate");
        }
        let nd = sha256(norm.as_bytes());
        let simplified = format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            c[0],
            hex(&hash),
            hex(&nd),
            hex(&sha256(&line)),
            c[10],
            c[9],
            c[11]
        );
        let record = sha256(simplified.as_bytes());
        for (kind, k) in [
            (0, id),
            (1, hash),
            (2, nd),
            (3, key(3, c[10])),
            (4, key(4, c[9])),
            (5, key(5, c[11])),
        ] {
            postings.push(posting(kind, k, id, record));
        }
    }
    if rows == 0 || h.finish() != pin {
        return fail("candidate table digest mismatch");
    }
    write_segment(
        postings,
        pin,
        out,
        rows,
        total,
        "native_r0_candidates_unreviewed",
    )
}
struct Cursor {
    r: BufReader<File>,
    h: Sha256,
    pin: Digest,
    previous: Option<Posting>,
    done: bool,
}
impl Cursor {
    fn new(path: &Path, pin: Digest) -> R<Self> {
        let mut r = BufReader::new(absolute_file(path)?);
        let mut head = [0; 40];
        r.read_exact(&mut head)?;
        if &head[..8] != MAGIC {
            return fail("segment magic");
        }
        let mut h = Sha256::default();
        h.update(&head);
        Ok(Self {
            r,
            h,
            pin,
            previous: None,
            done: false,
        })
    }
    fn next(&mut self) -> R<Option<Posting>> {
        if self.done {
            return Ok(None);
        }
        let mut p = [0; SIZE];
        let n = self.r.read(&mut p[..1])?;
        if n == 0 {
            self.done = true;
            if self.h.clone().finish() != self.pin {
                return fail("segment digest mismatch");
            }
            if self.previous.is_none() {
                return fail("empty segment");
            }
            return Ok(None);
        }
        self.r.read_exact(&mut p[1..])?;
        self.h.update(&p);
        if p[0] > 5
            || p[1..33] == [0; 32]
            || p[33..65] == [0; 32]
            || p[65..] == [0; 32]
            || (p[0] == 0 && p[1..33] != p[33..65])
            || self.previous.is_some_and(|last| last >= p)
        {
            return fail("invalid or unsorted posting");
        }
        self.previous = Some(p);
        Ok(Some(p))
    }
}
fn merge(specs: &[(PathBuf, Digest)], out: &Path, cap: u64, ceiling: u64) -> R<()> {
    if specs.is_empty() || specs.len() > MAX_SEGMENTS || cap == 0 || cap > ceiling {
        return fail("segment or posting cap");
    }
    // Whole identical segment retries are idempotent; require a unique path per pin
    // and reject conflicting pins for the same path. Pins are caller-trusted receipts.
    let mut sorted = specs.to_vec();
    sorted.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
    let mut path_pins = std::collections::BTreeMap::new();
    for (p, h) in &sorted {
        if let Some(prev) = path_pins.insert(p, h) {
            if prev != h {
                return fail("conflicting pins for path");
            }
        }
    }
    // Validate every distinct supplied path including duplicate-content copies;
    // never accept an invalid extra file by collapsing it before hashing.
    let mut manifest = Sha256::default();
    manifest.update(b"SML_CORPUS_INDEX_MERGE_R1\0");
    let mut last = None;
    for (_, h) in &sorted {
        if last != Some(*h) {
            manifest.update(h);
            last = Some(*h);
        }
    }
    let root = manifest.finish();
    let mut cursors = Vec::new();
    let mut heap = BinaryHeap::new();
    sorted.dedup();
    for (i, (path, pin)) in sorted.iter().enumerate() {
        let mut c = Cursor::new(path, *pin)?;
        if let Some(p) = c.next()? {
            heap.push(Reverse((p, i)));
        }
        cursors.push(c);
    }
    let staged = stage(out)?;
    let mut index = Writer::new(&staged.join("index.bin"), MAGIC, &root)?;
    let mut edges = Writer::new(&staged.join("edges.bin"), EDGE_MAGIC, &root)?;
    let mut input_count = 0;
    let mut docs = 0;
    let mut duplicates = 0;
    let mut exact_edges = 0;
    let mut group_edges = 0;
    let mut last_posting: Option<Posting> = None;
    let mut rep: Option<Posting> = None;
    while let Some(Reverse((p, i))) = heap.pop() {
        input_count += 1;
        if input_count > cap {
            return fail("aggregate posting cap exceeded");
        }
        if let Some(q) = cursors[i].next()? {
            heap.push(Reverse((q, i)));
        }
        if last_posting == Some(p) {
            duplicates += 1;
            continue;
        }
        // Identity postings come first. Same ID with different complete-row digest
        // is a conflict, not a duplicate or an opportunity to overwrite history.
        if p[0] == 0 {
            if last_posting.is_some_and(|q| q[..33] == p[..33]) {
                return fail("conflicting document identity across segments");
            }
            docs += 1;
        } else if rep.is_some_and(|r| r[..33] == p[..33]) {
            let root_post = rep.unwrap();
            let mut e = [0; SIZE];
            e[..33].copy_from_slice(&p[..33]);
            e[33..65].copy_from_slice(&root_post[33..65]);
            e[65..].copy_from_slice(&p[33..65]);
            if e[33..65] == e[65..] {
                return fail("inconsistent repeated identity");
            }
            edges.append(&e)?;
            if p[0] <= 2 {
                exact_edges += 1;
            } else {
                group_edges += 1;
            }
        } else {
            rep = Some(p);
        }
        index.append(&p)?;
        last_posting = Some(p);
    }
    if !cursors.iter().all(|c| c.done) || docs == 0 || index.count != docs * 6 {
        return fail("missing identity postings or incomplete cursor");
    }
    let (idx, posts) = index.finish()?;
    let (edg, links) = edges.finish()?;
    receipt(&staged,&format!("schema\tSML_CORPUS_INDEX_MERGE_R1\ninput_root_sha256\t{}\nsegment_sha256\t{}\nedges_sha256\t{}\nidentity_count\t{docs}\npostings\t{posts}\nrepeated_postings\t{duplicates}\nexact_key_edges\t{exact_edges}\nprovenance_edges\t{group_edges}\nedges\t{links}\nadmitted\tfalse\n",hex(&root),hex(&idx),hex(&edg)))?;
    publish(&staged, out)?;
    println!(
        "MERGE_COMMITTED {} {} {docs} {posts} {links}",
        hex(&idx),
        hex(&edg)
    );
    Ok(())
}
const ROLE_HEADER: &str = "document_sha256\trole\n";
const NEAR_HEADER: &str = "left_document_sha256\tright_document_sha256\n";
const BODY_LIMIT: u64 = 256 * 1024;
const NEAR_READ_LIMIT: u64 = 64 * 1024 * 1024;
const TRAIN: u8 = 1;
const DEV: u8 = 2;
const TEST: u8 = 4;
#[derive(Clone)]
struct Identity {
    id: Digest,
    record: Digest,
    mask: u8,
    raw: Digest,
    normalized: Digest,
    role: Option<u8>,
}
struct Components {
    parent: Vec<usize>,
    rank: Vec<u8>,
}
impl Components {
    fn new() -> Self {
        Self {
            parent: Vec::new(),
            rank: Vec::new(),
        }
    }
    fn push(&mut self) {
        self.parent.push(self.parent.len());
        self.rank.push(0);
    }
    fn root(&mut self, mut i: usize) -> usize {
        while self.parent[i] != i {
            self.parent[i] = self.parent[self.parent[i]];
            i = self.parent[i];
        }
        i
    }
    fn union(&mut self, a: usize, b: usize) {
        let mut a = self.root(a);
        let mut b = self.root(b);
        if a == b {
            return;
        }
        if self.rank[a] < self.rank[b] {
            std::mem::swap(&mut a, &mut b);
        }
        self.parent[b] = a;
        if self.rank[a] == self.rank[b] {
            self.rank[a] += 1;
        }
    }
}
fn get_digest(s: &[u8]) -> Digest {
    s.try_into().expect("fixed posting digest")
}
fn identify(ids: &[Identity], id: &Digest) -> R<usize> {
    ids.binary_search_by_key(id, |i| i.id)
        .map_err(|_| "unknown index identity".into())
}
fn open_pinned_table(path: &Path, header: &str) -> R<(BufReader<File>, Sha256, Vec<u8>)> {
    let mut r = BufReader::new(absolute_file(path)?);
    let mut h = Sha256::default();
    let mut line = Vec::new();
    if !read_line(&mut r, &mut line)? || line != header.as_bytes() {
        return fail("invalid pinned table header");
    }
    h.update(&line);
    Ok((r, h, line))
}
fn role(s: &str) -> R<u8> {
    Ok(match s {
        "NEW" => 0,
        "TRAIN_EXPOSED" => TRAIN,
        "DEV_FROZEN" => DEV,
        "TEST_FROZEN" => TEST,
        "TRAIN_EXPOSED,DEV_FROZEN" => TRAIN | DEV,
        "TRAIN_EXPOSED,TEST_FROZEN" => TRAIN | TEST,
        "DEV_FROZEN,TEST_FROZEN" => DEV | TEST,
        "TRAIN_EXPOSED,DEV_FROZEN,TEST_FROZEN" => TRAIN | DEV | TEST,
        _ => return fail("unknown history role"),
    })
}
fn body_shingles(root: &Path, doc: &Identity, remaining: &mut u64) -> R<BTreeSet<Digest>> {
    let path = root.join(format!("{}.txt", hex(&doc.id)));
    let file = absolute_file(&path)?;
    let mut body = Vec::new();
    let bound = BODY_LIMIT.min(*remaining);
    file.take(bound + 1).read_to_end(&mut body)?;
    if body.len() < 128 || body.len() as u64 > bound || sha256(&body) != doc.raw {
        return fail("raw body pin or bound");
    }
    *remaining -= body.len() as u64;
    let norm = std::str::from_utf8(&body)?
        .split_whitespace()
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ");
    if sha256(norm.as_bytes()) != doc.normalized {
        return fail("normalization pin mismatch");
    }
    let words = norm.split(' ').collect::<Vec<_>>();
    if words.len() < 5 || words.len() > 65536 {
        return fail("near token cap");
    }
    Ok(words
        .windows(5)
        .map(|p| sha256(p.join(" ").as_bytes()))
        .collect())
}
fn read_index(index: &Path, index_pin: Digest, cap: u64) -> R<(Vec<Identity>, Components)> {
    let mut ids = Vec::new();
    let mut components = Components::new();
    let mut cur = Cursor::new(index, index_pin)?;
    let mut count = 0;
    let mut group: Option<(u8, Digest, usize)> = None;
    // Reconstruct from the pinned index rather than trusting an edge file. Each
    // document must supply exactly one posting of every kind and the same record hash.
    while let Some(p) = cur.next()? {
        count += 1;
        if count > cap {
            return fail("index posting cap");
        }
        let id = get_digest(&p[33..65]);
        let record = get_digest(&p[65..]);
        let k = get_digest(&p[1..33]);
        if p[0] == 0 {
            if ids.last().is_some_and(|x: &Identity| x.id >= id) {
                return fail("duplicate or unsorted identity");
            }
            ids.push(Identity {
                id,
                record,
                mask: 1,
                raw: [0; 32],
                normalized: [0; 32],
                role: None,
            });
            components.push();
            continue;
        }
        let i = identify(&ids, &id)?;
        let item = &mut ids[i];
        let bit = 1 << p[0];
        if item.mask & bit != 0 || item.record != record {
            return fail("missing or conflicting posting record");
        }
        item.mask |= bit;
        if p[0] == 1 {
            item.raw = k;
        }
        if p[0] == 2 {
            item.normalized = k;
        }
        if let Some((kind, old, rep)) = group {
            if kind == p[0] && old == k {
                components.union(i, rep);
                continue;
            }
        }
        group = Some((p[0], k, i));
    }
    if ids.is_empty() || ids.iter().any(|d| d.mask != 63) {
        return fail("incomplete document posting roster");
    }
    Ok((ids, components))
}
#[derive(Clone, Copy)]
struct Limits {
    postings: u64,
    pairs: usize,
    read: u64,
}
const LEGACY_LIMITS: Limits = Limits {
    postings: MAX_POSTINGS,
    pairs: 4096,
    read: NEAR_READ_LIMIT,
};
impl Limits {
    fn wide(postings: u64, pairs: usize, read: u64) -> R<Self> {
        if !(1..=MAX_WIDE_POSTINGS).contains(&postings)
            || !(1..=MAX_WIDE_NEAR_PAIRS).contains(&pairs)
            || !(1..=MAX_WIDE_NEAR_READ).contains(&read)
        {
            return fail("wide index resource envelope");
        }
        Ok(Self {
            postings,
            pairs,
            read,
        })
    }
    fn near_bytes(self) -> u64 {
        // 64 hex + tab + 64 hex + newline, plus canonical header.
        (130 * self.pairs as u64 + NEAR_HEADER.len() as u64).max(4 * 1024 * 1024)
    }
}
fn visit_near_pairs(
    near: &Path,
    near_pin: Digest,
    body_root: &Path,
    ids: &[Identity],
    limits: Limits,
    mut visit: impl FnMut(usize, usize, usize, usize) -> R<()>,
) -> R<usize> {
    if !body_root.is_absolute() || body_root.canonicalize()? != body_root || !body_root.is_dir() {
        return fail("body root alias");
    }
    let table = pinned_bytes(near, near_pin, limits.near_bytes())?;
    let mut r = BufReader::new(std::io::Cursor::new(table));
    let mut h = Sha256::default();
    let mut line = Vec::new();
    if !read_line(&mut r, &mut line)? || line != NEAR_HEADER.as_bytes() {
        return fail("invalid near header");
    }
    h.update(&line);
    let mut near_count = 0;
    let mut prior = None;
    let mut remaining = limits.read;
    while read_line(&mut r, &mut line)? {
        h.update(&line);
        near_count += 1;
        if near_count > limits.pairs {
            return fail("near pair cap");
        }
        let f = std::str::from_utf8(&line[..line.len() - 1])?
            .split('\t')
            .collect::<Vec<_>>();
        if f.len() != 2 {
            return fail("near row shape");
        }
        let a = exact_pin(f[0])?;
        let b = exact_pin(f[1])?;
        if a >= b || prior.is_some_and(|p| p >= (a, b)) {
            return fail("unordered or duplicate near pair");
        }
        prior = Some((a, b));
        let i = identify(ids, &a)?;
        let j = identify(ids, &b)?;
        let x = body_shingles(body_root, &ids[i], &mut remaining)?;
        let y = body_shingles(body_root, &ids[j], &mut remaining)?;
        let n = x.intersection(&y).count();
        let total = x.len() + y.len() - n;
        if total == 0 {
            return fail("empty near union");
        }
        visit(i, j, n, total)?;
    }
    if h.finish() != near_pin {
        return fail("near proposal pin mismatch");
    }
    Ok(near_count)
}
fn filter_near(
    (index, index_pin): (&Path, Digest),
    (proposals, proposal_pin): (&Path, Digest),
    body_root: &Path,
    out: &Path,
    limits: Limits,
) -> R<()> {
    let (ids, _) = read_index(index, index_pin, limits.postings)?;
    let mut accepted = NEAR_HEADER.as_bytes().to_vec();
    let mut rejected =
        b"left_document_sha256\tright_document_sha256\tintersection\tunion\treason\n".to_vec();
    let mut verified_count = 0;
    let mut rejected_count = 0;
    // Input order is canonical, all body pins must validate. A score below
    // threshold is a negative observation, not an integrity failure. Any
    // malformed row, wrong body, budget or pin fails the entire publication.
    let examined = visit_near_pairs(
        proposals,
        proposal_pin,
        body_root,
        &ids,
        limits,
        |i, j, n, total| {
            let a = hex(&ids[i].id);
            let b = hex(&ids[j].id);
            if 5 * n >= 4 * total {
                verified_count += 1;
                writeln!(&mut accepted, "{a}\t{b}")?;
            } else {
                rejected_count += 1;
                writeln!(
                    &mut rejected,
                    "{a}\t{b}\t{n}\t{total}\tBELOW_EXACT_THRESHOLD"
                )?;
            }
            Ok(())
        },
    )?;
    if examined != verified_count + rejected_count {
        return fail("near disposition mismatch");
    }
    let staged = stage(out)?;
    for (name, bytes) in [("verified.tsv", &accepted), ("rejected.tsv", &rejected)] {
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(staged.join(name))?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    let va = sha256(&accepted);
    let vr = sha256(&rejected);
    receipt(&staged,&format!("schema\tSML_CORPUS_NEAR_FILTER_R2\nindex_sha256\t{}\nproposals_sha256\t{}\nverified_sha256\t{}\nrejected_sha256\t{}\nexamined\t{examined}\nverified\t{verified_count}\nrejected\t{rejected_count}\nnear_search_complete\tfalse\nsplit_admitted\tfalse\ntraining_started\tfalse\n",hex(&index_pin),hex(&proposal_pin),hex(&va),hex(&vr)))?;
    publish(&staged, out)?;
    println!("NEAR_FILTER_COMMITTED examined={examined} verified={verified_count} rejected={rejected_count} near_search_complete=false");
    Ok(())
}

fn reconcile(
    (index, index_pin): (&Path, Digest),
    (roles, role_pin): (&Path, Digest),
    (near, near_pin): (&Path, Digest),
    body_root: &Path,
    out: &Path,
    limits: Limits,
) -> R<()> {
    if !body_root.is_absolute() || body_root.canonicalize()? != body_root || !body_root.is_dir() {
        return fail("body root alias");
    }
    let (mut ids, mut components) = read_index(index, index_pin, limits.postings)?;
    let (mut r, mut h, mut line) = open_pinned_table(roles, ROLE_HEADER)?;
    let mut role_count = 0;
    let mut prior = None;
    while read_line(&mut r, &mut line)? {
        h.update(&line);
        let fields = std::str::from_utf8(&line[..line.len() - 1])?
            .split('\t')
            .collect::<Vec<_>>();
        if fields.len() != 2 {
            return fail("history row shape");
        }
        let id = exact_pin(fields[0])?;
        if prior.is_some_and(|p| p >= id) {
            return fail("history must be complete and ordered");
        }
        prior = Some(id);
        let i = identify(&ids, &id)?;
        ids[i].role = Some(role(fields[1])?);
        role_count += 1;
    }
    if h.finish() != role_pin || role_count != ids.len() || ids.iter().any(|d| d.role.is_none()) {
        return fail("history roster or pin mismatch");
    }
    let near_count =
        visit_near_pairs(near, near_pin, body_root, &ids, limits, |i, j, n, total| {
            if 5 * n < 4 * total {
                return fail("proposed near pair not verified by exact oracle");
            }
            components.union(i, j);
            Ok(())
        })?;
    // Absence of a MinHash candidate is not proof of no near match. The output
    // never certifies a clean split; it only reports conflicts observed so far.
    let mut masks = vec![0u8; ids.len()];
    let mut minima = vec![None; ids.len()];
    for (i, d) in ids.iter().enumerate() {
        let root = components.root(i);
        masks[root] |= d.role.unwrap();
        if minima[root].is_none() {
            minima[root] = Some(d.id);
        }
    }
    let staged = stage(out)?;
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(staged.join("reconciliation.tsv"))?;
    let mut w = BufWriter::new(file);
    let mut output_hash = Sha256::default();
    let head = b"document_sha256\tcomponent_sha256\thistory_mask\tdecision\n";
    w.write_all(head)?;
    output_hash.update(head);
    let mut quarantine = 0;
    let mut retire = 0;
    let mut historical = 0;
    let mut conflicting_components = 0;
    for (i, d) in ids.iter().enumerate() {
        let root = components.root(i);
        let local = d.role.unwrap();
        let conflict = masks[root].count_ones() > 1;
        if conflict && Some(d.id) == minima[root] {
            conflicting_components += 1;
        }
        let decision = if conflict && local == 0 {
            quarantine += 1;
            "QUARANTINE_NEW"
        } else if conflict && local & (DEV | TEST) != 0 {
            retire += 1;
            "RETIRE_EVAL_SUCCESSOR"
        } else if local != 0 {
            historical += 1;
            "PRESERVE_HISTORY"
        } else {
            "PENDING_REVIEW"
        };
        let row = format!(
            "{}\t{}\t{}\t{}\n",
            hex(&d.id),
            hex(&minima[root].unwrap()),
            local,
            decision
        );
        w.write_all(row.as_bytes())?;
        output_hash.update(row.as_bytes());
    }
    w.flush()?;
    w.get_ref().sync_all()?;
    let output_pin = output_hash.finish();
    receipt(&staged,&format!("schema\tSML_CORPUS_INDEX_CONFLICT_R1\nindex_sha256\t{}\nhistory_sha256\t{}\nnear_proposal_sha256\t{}\nreconciliation_sha256\t{}\nverified_near_pairs\t{near_count}\nconflicting_components\t{conflicting_components}\nquarantined_new\t{quarantine}\nretire_evaluation_successor\t{retire}\nretained_historical\t{historical}\nnear_search_complete\tfalse\nsplit_admitted\tfalse\ntraining_started\tfalse\n",hex(&index_pin),hex(&role_pin),hex(&near_pin),hex(&output_pin)))?;
    publish(&staged, out)?;
    println!("RECONCILIATION_COMMITTED verified_pairs={near_count} conflicting_components={conflicting_components} quarantined_new={quarantine} retire_eval={retire} no_split_admission=true");
    Ok(())
}

fn main() -> R<()> {
    let a = std::env::args().skip(1).collect::<Vec<_>>();
    match a.first().map(String::as_str) {
        Some("build-candidates") if a.len() == 6 => build_candidates(
            Path::new(&a[1]),
            exact_pin(&a[2])?,
            Path::new(&a[3]),
            a[4].parse()?,
            a[5].parse()?,
        ),
        Some("filter-near") if a.len() == 7 => filter_near(
            (Path::new(&a[1]), exact_pin(&a[2])?),
            (Path::new(&a[3]), exact_pin(&a[4])?),
            Path::new(&a[5]),
            Path::new(&a[6]),
            LEGACY_LIMITS,
        ),
        Some("filter-near-wide") if a.len() == 10 => filter_near(
            (Path::new(&a[1]), exact_pin(&a[2])?),
            (Path::new(&a[3]), exact_pin(&a[4])?),
            Path::new(&a[5]),
            Path::new(&a[6]),
            Limits::wide(a[7].parse()?, a[8].parse()?, a[9].parse()?)?,
        ),
        Some("reconcile") if a.len() == 9 => reconcile(
            (Path::new(&a[1]), exact_pin(&a[2])?),
            (Path::new(&a[3]), exact_pin(&a[4])?),
            (Path::new(&a[5]), exact_pin(&a[6])?),
            Path::new(&a[7]),
            Path::new(&a[8]),
            LEGACY_LIMITS,
        ),
        Some("reconcile-wide") if a.len() == 12 => reconcile(
            (Path::new(&a[1]), exact_pin(&a[2])?),
            (Path::new(&a[3]), exact_pin(&a[4])?),
            (Path::new(&a[5]), exact_pin(&a[6])?),
            Path::new(&a[7]),
            Path::new(&a[8]),
            Limits::wide(a[9].parse()?, a[10].parse()?, a[11].parse()?)?,
        ),
        Some("build") if a.len() == 5 => build(
            Path::new(&a[1]),
            exact_pin(&a[2])?,
            Path::new(&a[3]),
            a[4].parse()?,
        ),
        Some("merge" | "merge-wide") if a.len() >= 5 && (a.len() - 3) % 2 == 0 => {
            let specs = a[3..]
                .chunks_exact(2)
                .map(|p| Ok((PathBuf::from(&p[0]), exact_pin(&p[1])?)))
                .collect::<R<Vec<_>>>()?;
            merge(
                &specs,
                Path::new(&a[1]),
                a[2].parse()?,
                if a[0] == "merge" {
                    MAX_POSTINGS
                } else {
                    MAX_WIDE_POSTINGS
                },
            )
        }
        _ => {
            let _ = io::stderr()
                .write_all(b"build input pin out max_rows | build-candidates root pin out max_rows byte_cap | merge out cap (segment pin)+ | merge-wide out cap (segment pin)+ | filter-near index pin proposals pin bodies out | filter-near-wide index pin proposals pin bodies out posting_cap pair_cap read_cap | reconcile index pin roles pin near pin bodies out | reconcile-wide index pin roles pin near pin bodies out posting_cap pair_cap read_cap\n");
            fail("arguments")
        }
    }
}

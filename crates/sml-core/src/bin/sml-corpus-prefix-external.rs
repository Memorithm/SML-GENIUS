#![forbid(unsafe_code)]
//! Exact 4/5 Jaccard prefix join with bounded disk partitions; not a corpus admission.
use sml_core::elastic_ngram_paged_sha::{hex, sha256, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::{env, fs, time::Instant};

type R<T> = Result<T, Box<dyn std::error::Error>>;
type Digest = [u8; 32];
const HEADER:&str="document\tpath\tbytes\tsha256\tsource\trevision\turl\ttitle\tcreator\tauthor_group\tsource_family\ttranslation_group\tlanguage\tdomain\tlicense";
const MAX_DOCS: usize = 1_000_000;
const MAX_INPUT: u64 = 10 * 1024 * 1024 * 1024;
const MAX_DISK: u64 = 256 * 1024 * 1024 * 1024;
const META_CAP: u64 = 512 * 1024 * 1024;
const TABLE_CAP: u64 = 16 * 1024 * 1024;
const MAX_BODY: u64 = 256 * 1024;
const MAX_PART: u64 = 512 * 1024 * 1024;
const MAX_WORK: u64 = 1_000_000_000;
const MAX_PAIR_OCCURRENCES: u64 = 100_000_000;
const BINS: usize = 256;
fn fail<T>(s: &str) -> R<T> {
    Err(s.into())
}
fn file(path: &Path) -> R<fs::File> {
    if !path.is_absolute() || path.canonicalize()? != path || !fs::symlink_metadata(path)?.is_file()
    {
        return fail("noncanonical or nonregular path");
    }
    Ok(fs::File::open(path)?)
}
fn read(path: &Path, cap: u64) -> R<Vec<u8>> {
    let f = file(path)?;
    if f.metadata()?.len() > cap {
        return fail("read cap");
    }
    let mut b = Vec::new();
    f.take(cap + 1).read_to_end(&mut b)?;
    if b.len() as u64 > cap {
        return fail("read cap");
    }
    Ok(b)
}
fn valid_digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && s.bytes().any(|b| b != b'0')
}
fn id(s: &str) -> Digest {
    let mut b = b"SML_CORPUS_INDEX_KEY_V1\0\x00".to_vec();
    b.extend_from_slice(s.as_bytes());
    sha256(&b)
}
#[derive(Clone)]
struct Input {
    id: Digest,
    path: PathBuf,
    bytes: u64,
    hash: String,
}
struct Doc {
    start: u64,
    len: u32,
}
fn inputs(args: &[String], max_input: u64) -> R<(Vec<Input>, u64, Digest)> {
    let mut map = BTreeMap::new();
    let mut paths = BTreeSet::new();
    let (mut total, mut meta) = (0u64, 0u64);
    let mut cfg = Sha256::default();
    for a in args.chunks_exact(2) {
        let root = Path::new(&a[0]);
        if !root.is_dir() || root.canonicalize()? != root || !valid_digest(&a[1]) {
            return fail("invalid root/pin");
        }
        let b = read(&root.join("candidates.tsv"), TABLE_CAP)?;
        if hex(&sha256(&b)) != a[1] {
            return fail("candidate table digest mismatch");
        }
        meta = meta
            .checked_add(b.len() as u64)
            .ok_or("metadata overflow")?;
        if meta > META_CAP {
            return fail("metadata cap");
        }
        cfg.update(a[1].as_bytes());
        let t = std::str::from_utf8(&b)?;
        if !t.ends_with('\n') || t.contains('\r') {
            return fail("noncanonical candidate table");
        }
        let mut lines = t.lines();
        if lines.next() != Some(HEADER) {
            return fail("candidate table header");
        }
        let mut count = 0;
        for l in lines {
            let c: Vec<_> = l.split('\t').collect();
            if c.len() != 15
                || c[0].is_empty()
                || c[0].len() > 128
                || !c[0]
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
                || !valid_digest(c[3])
                || c[1].chars().any(|x| x.is_control() || x == '\\')
                || c[1]
                    .split('/')
                    .any(|p| p.is_empty() || p == "." || p == "..")
                || Path::new(c[1]).is_absolute()
            {
                return fail("candidate metadata shape");
            }
            let n: u64 = c[2].parse()?;
            total = total.checked_add(n).ok_or("input overflow")?;
            if !(128..=MAX_BODY).contains(&n) || total > max_input {
                return fail("body byte cap");
            }
            let key = id(c[0]);
            let p = root.join(c[1]);
            if !paths.insert(p.clone())
                || map
                    .insert(
                        key,
                        Input {
                            id: key,
                            path: p,
                            bytes: n,
                            hash: c[3].into(),
                        },
                    )
                    .is_some()
            {
                return fail("duplicate candidate identity or path");
            }
            count += 1;
            if map.len() > MAX_DOCS {
                return fail("document cap");
            }
        }
        if count == 0 {
            return fail("empty candidate table");
        }
    }
    Ok((map.into_values().collect(), total, cfg.finish()))
}
struct Budget {
    used: u64,
    cap: u64,
}
impl Budget {
    fn add(&mut self, n: u64) -> R<()> {
        self.used = self.used.checked_add(n).ok_or("spool overflow")?;
        if self.used > self.cap {
            return fail("spool byte cap");
        }
        Ok(())
    }
}
struct Parts {
    writers: Vec<Option<BufWriter<fs::File>>>,
    lengths: [u64; BINS],
    dir: PathBuf,
    part_cap: u64,
}
impl Parts {
    fn new(dir: PathBuf, part_cap: u64) -> R<Self> {
        fs::create_dir(&dir)?;
        Ok(Self {
            writers: (0..BINS).map(|_| None).collect(),
            lengths: [0; BINS],
            dir,
            part_cap,
        })
    }
    fn path(&self, i: usize) -> PathBuf {
        self.dir.join(format!("{i:03}.bin"))
    }
    fn push(&mut self, i: usize, buf: &[u8], budget: &mut Budget) -> R<()> {
        let n = buf.len() as u64;
        self.lengths[i] = self.lengths[i].checked_add(n).ok_or("partition overflow")?;
        if self.lengths[i] > self.part_cap {
            return fail("partition byte cap");
        }
        budget.add(n)?;
        if self.writers[i].is_none() {
            self.writers[i] = Some(BufWriter::new(
                fs::OpenOptions::new()
                    .create_new(true)
                    .write(true)
                    .open(self.path(i))?,
            ));
        }
        self.writers[i]
            .as_mut()
            .expect("writer established")
            .write_all(buf)?;
        Ok(())
    }
    fn close(&mut self) -> R<()> {
        for f in &mut self.writers {
            if let Some(mut f) = f.take() {
                f.flush()?;
                f.get_ref().sync_all()?;
            }
        }
        Ok(())
    }
    fn get(&self, i: usize) -> R<Vec<u8>> {
        if self.lengths[i] == 0 {
            return Ok(Vec::new());
        }
        let b = read(&self.path(i), self.part_cap)?;
        if b.len() as u64 != self.lengths[i] {
            return fail("partition size changed");
        }
        Ok(b)
    }
}
fn set(b: &[u8], allow_short: bool) -> R<(Vec<Digest>, usize)> {
    let s = std::str::from_utf8(b)?;
    let norm = s
        .split_whitespace()
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ");
    let w: Vec<_> = norm.split_whitespace().collect();
    if w.len() < 5 {
        if allow_short {
            return Ok((Vec::new(), w.len()));
        }
        return fail("too few words");
    }
    let mut result: Vec<_> = w
        .windows(5)
        .map(|x| sha256(x.join(" ").as_bytes()))
        .collect();
    result.sort_unstable();
    result.dedup();
    if result.is_empty() {
        return fail("empty shingle set");
    }
    Ok((result, w.len()))
}
fn prefix(n: usize) -> usize {
    n - (4 * n).div_ceil(5) + 1
}
fn length_ok(a: u32, b: u32) -> bool {
    5 * u64::from(a.min(b)) >= 4 * u64::from(a.max(b))
}
fn load_set(f: &mut fs::File, d: &Doc) -> R<Vec<Digest>> {
    f.seek(SeekFrom::Start(d.start))?;
    let mut result = vec![[0u8; 32]; d.len as usize];
    for entry in &mut result {
        f.read_exact(entry)?;
    }
    Ok(result)
}
fn exact(a: &[Digest], b: &[Digest], work: &mut u64) -> R<bool> {
    if a.is_empty() || b.is_empty() {
        return fail("undefined empty-set near similarity");
    }
    let (mut i, mut j, mut n) = (0, 0, 0);
    while i < a.len() && j < b.len() {
        *work += 1;
        if *work > MAX_WORK {
            return fail("exact comparison work cap");
        }
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => {
                n += 1;
                i += 1;
                j += 1;
            }
        }
    }
    Ok(5 * n >= 4 * (a.len() + b.len() - n))
}
fn get_u32(bytes: &[u8]) -> u32 {
    u32::from_be_bytes(bytes.try_into().expect("fixed record"))
}
// Sort by global document frequency (rarer first), then by the same SHA digest.
// This changes only the common total order used by the exact prefix lemma.
fn rare_prefix(
    stage: &Path,
    inputs: &[Input],
    docs: &[Doc],
    all: &Parts,
    part: u64,
    budget: &mut Budget,
) -> R<(Parts, u64)> {
    let mut ranked = Parts::new(stage.join("ranked"), part)?;
    for bin in 0..BINS {
        let data = all.get(bin)?;
        if data.len() % 36 != 0 {
            return fail("frequency framing");
        }
        let mut records: Vec<[u8; 36]> = data
            .chunks_exact(36)
            .map(|r| r.try_into().expect("full posting"))
            .collect();
        drop(data);
        records.sort_unstable();
        let mut start = 0;
        while start < records.len() {
            let mut end = start + 1;
            while end < records.len() && records[start][..32] == records[end][..32] {
                end += 1;
            }
            let freq = u32::try_from(end - start)?;
            let mut previous = None;
            for r in &records[start..end] {
                let i = get_u32(&r[32..]);
                if previous == Some(i) {
                    return fail("repeat shingle posting");
                }
                previous = Some(i);
                let mut record = [0u8; 40];
                record[..4].copy_from_slice(&i.to_be_bytes());
                record[4..8].copy_from_slice(&freq.to_be_bytes());
                record[8..].copy_from_slice(&r[..32]);
                ranked.push(inputs[i as usize].id[0] as usize, &record, budget)?;
            }
            start = end;
        }
    }
    ranked.close()?;
    let mut output = Parts::new(stage.join("prefix"), part)?;
    let (mut entries, mut total_docs) = (0u64, 0usize);
    for bin in 0..BINS {
        let data = ranked.get(bin)?;
        if data.len() % 40 != 0 {
            return fail("ranked framing");
        }
        let mut records: Vec<[u8; 40]> = data
            .chunks_exact(40)
            .map(|r| r.try_into().expect("ranked posting"))
            .collect();
        drop(data);
        records.sort_unstable();
        let mut start = 0;
        while start < records.len() {
            let i = get_u32(&records[start][..4]);
            let mut end = start + 1;
            while end < records.len() && records[start][..4] == records[end][..4] {
                end += 1;
            }
            if end - start != docs[i as usize].len as usize {
                return fail("rank document size mismatch");
            }
            total_docs += 1;
            for r in &records[start..start + prefix(end - start)] {
                let mut record = [0u8; 36];
                record[..32].copy_from_slice(&r[8..]);
                record[32..].copy_from_slice(&i.to_be_bytes());
                output.push(record[0] as usize, &record, budget)?;
                entries += 1;
            }
            start = end;
        }
    }
    if total_docs != docs.iter().filter(|d| d.len != 0).count() {
        return fail("ranked roster incomplete");
    }
    output.close()?;
    drop(ranked);
    fs::remove_dir_all(stage.join("ranked"))?;
    Ok((output, entries))
}
struct JoinOptions {
    rare: bool,
    allow_short: bool,
}
fn execute(
    stage: &Path,
    inputs: &[Input],
    input_bytes: u64,
    catalog: Digest,
    disk: u64,
    part: u64,
    options: JoinOptions,
) -> R<()> {
    let JoinOptions { rare, allow_short } = options;
    let started = Instant::now();
    let scroll = stage.join("vectors.bin");
    let mut w = BufWriter::new(
        fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&scroll)?,
    );
    let mut budget = Budget { used: 0, cap: disk };
    let mut prefix_files = Parts::new(
        stage.join(if rare { "all-postings" } else { "prefix" }),
        part,
    )?;
    let mut docs = Vec::with_capacity(inputs.len());
    let (mut entries, mut prefix_entries) = (0u64, 0u64);
    let mut short_count = 0usize;
    let mut short_bytes = 0u64;
    let mut short_ledger = Vec::new();
    if allow_short {
        short_ledger
            .extend_from_slice(b"document_sha256\tcontent_sha256\tbytes\twords\tdisposition\n");
    }
    for (i, d) in inputs.iter().enumerate() {
        let b = read(&d.path, d.bytes)?;
        if b.len() as u64 != d.bytes || hex(&sha256(&b)) != d.hash {
            return fail("candidate body digest mismatch");
        }
        let (v, words) = set(&b, allow_short)?;
        let len = u32::try_from(v.len())?;
        docs.push(Doc {
            start: entries * 32,
            len,
        });
        if len == 0 {
            // Undefined five-gram Jaccard: retain in the original identity/provenance
            // index and record a pinned quarantine, never infer a near edge.
            short_count += 1;
            short_bytes += d.bytes;
            let row = format!(
                "{}\t{}\t{}\t{}\tWITHHELD_NO_FIVEGRAMS\n",
                hex(&d.id),
                d.hash,
                d.bytes,
                words
            );
            if short_ledger
                .len()
                .checked_add(row.len())
                .ok_or("short ledger overflow")? as u64
                > META_CAP
            {
                return fail("short ledger cap");
            }
            short_ledger.extend_from_slice(row.as_bytes());
            continue;
        }
        entries += u64::from(len);
        budget.add(u64::from(len) * 32)?;
        for k in &v {
            w.write_all(k)?;
        }
        let posting_count = if rare { v.len() } else { prefix(v.len()) };
        for k in &v[..posting_count] {
            let mut rec = [0u8; 36];
            rec[..32].copy_from_slice(k);
            rec[32..].copy_from_slice(&(i as u32).to_be_bytes());
            prefix_files.push(k[0] as usize, &rec, &mut budget)?;
            prefix_entries += 1;
        }
    }
    let short_pin = if allow_short {
        budget.add(short_ledger.len() as u64)?;
        let mut f = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(stage.join("short-documents.tsv"))?;
        f.write_all(&short_ledger)?;
        f.sync_all()?;
        Some(hex(&sha256(&short_ledger)))
    } else {
        None
    };
    drop(short_ledger);
    w.flush()?;
    w.get_ref().sync_all()?;
    drop(w);
    prefix_files.close()?;
    let prefix_files = if rare {
        let (p, n) = rare_prefix(stage, inputs, &docs, &prefix_files, part, &mut budget)?;
        prefix_entries = n;
        drop(prefix_files);
        fs::remove_dir_all(stage.join("all-postings"))?;
        p
    } else {
        prefix_files
    };
    let mut pairs = Parts::new(stage.join("pairs"), part)?;
    let mut occurrences = 0u64;
    let mut visits = 0u64;
    for bin in 0..BINS {
        let data = prefix_files.get(bin)?;
        if data.len() % 36 != 0 {
            return fail("prefix framing");
        }
        let mut records: Vec<[u8; 36]> = data
            .chunks_exact(36)
            .map(|r| r.try_into().expect("prefix record"))
            .collect();
        drop(data);
        records.sort_unstable();
        let mut start = 0;
        while start < records.len() {
            let mut end = start + 1;
            while end < records.len() && records[start][..32] == records[end][..32] {
                end += 1;
            }
            for a in start..end {
                let i = get_u32(&records[a][32..]);
                for rec in &records[a + 1..end] {
                    visits += 1;
                    if visits > MAX_PAIR_OCCURRENCES {
                        return fail("prefix collision visit cap");
                    }
                    let j = get_u32(&rec[32..]);
                    if i == j {
                        return fail("duplicate prefix posting");
                    }
                    if length_ok(docs[i as usize].len, docs[j as usize].len) {
                        let mut key = [0u8; 8];
                        key[..4].copy_from_slice(&i.min(j).to_be_bytes());
                        key[4..].copy_from_slice(&i.max(j).to_be_bytes());
                        pairs.push(inputs[i.min(j) as usize].id[0] as usize, &key, &mut budget)?;
                        occurrences += 1;
                        if occurrences > MAX_PAIR_OCCURRENCES {
                            return fail("pair occurrence cap");
                        }
                    }
                }
            }
            start = end;
        }
    }
    pairs.close()?;
    let mut vectors = file(&scroll)?;
    let out = stage.join("exact.tsv");
    let mut result = BufWriter::new(
        fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&out)?,
    );
    let mut sha = Sha256::default();
    let header = b"left_document_sha256\tright_document_sha256\n";
    result.write_all(header)?;
    sha.update(header);
    budget.add(header.len() as u64)?;
    let (mut verified, mut candidates, mut work) = (0u64, 0u64, 0u64);
    for bin in 0..BINS {
        let data = pairs.get(bin)?;
        if data.len() % 8 != 0 {
            return fail("pair framing");
        }
        let mut records: Vec<[u8; 8]> = data
            .chunks_exact(8)
            .map(|r| r.try_into().expect("pair record"))
            .collect();
        drop(data);
        records.sort_unstable();
        records.dedup();
        let mut prior = None;
        let mut left = Vec::new();
        for r in records {
            let i = get_u32(&r[..4]);
            let j = get_u32(&r[4..]);
            if i >= j {
                return fail("pair order");
            }
            if prior != Some(i) {
                left = load_set(&mut vectors, &docs[i as usize])?;
                prior = Some(i);
            }
            let right = load_set(&mut vectors, &docs[j as usize])?;
            candidates += 1;
            if exact(&left, &right, &mut work)? {
                let row = format!(
                    "{}\t{}\n",
                    hex(&inputs[i as usize].id),
                    hex(&inputs[j as usize].id)
                );
                budget.add(row.len() as u64)?;
                result.write_all(row.as_bytes())?;
                sha.update(row.as_bytes());
                verified += 1;
            }
        }
    }
    result.flush()?;
    result.get_ref().sync_all()?;
    drop(result);
    drop(vectors);
    // Keep only the certificate and exact pairs; every spool path belongs to this private stage.
    drop(prefix_files);
    drop(pairs);
    fs::remove_dir_all(stage.join("prefix"))?;
    fs::remove_dir_all(stage.join("pairs"))?;
    fs::remove_file(scroll)?;
    let mut receipt=format!("schema\tSML_CORPUS_EXTERNAL_PREFIX_V1\nprefix_order\t{}\ncatalog_pin_sequence_sha256\t{}\nexact_sha256\t{}\ndocuments\t{}\ninput_bytes\t{input_bytes}\nshingle_entries\t{entries}\nprefix_entries\t{prefix_entries}\nprefix_visits\t{visits}\npair_occurrences\t{occurrences}\nunique_candidates\t{candidates}\nexact_positive\t{verified}\ncomparison_work\t{work}\nspool_written_bytes\t{}\ncomplete_prefix_join\ttrue\nrights_admitted\tfalse\ntraining_started\tfalse\n",if rare {"global_document_frequency_then_sha256"} else {"sha256"},hex(&catalog),hex(&sha.finish()),inputs.len(),budget.used);
    if let Some(pin) = short_pin {
        receipt.push_str(&format!("near_scope\tnonempty_fivegram_sets\nnear_eligible_documents\t{}\nshort_no_fivegrams_documents\t{short_count}\nshort_no_fivegrams_bytes\t{short_bytes}\nshort_ledger_sha256\t{pin}\nall_documents_near_evaluated\t{}\nall_originals_identity_provenance_index_required\ttrue\n", inputs.len() - short_count, short_count == 0));
    }
    let mut f = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(stage.join("receipt.tsv"))?;
    f.write_all(receipt.as_bytes())?;
    f.sync_all()?;
    println!("CORPUS_EXTERNAL_PREFIX_STAGED documents={} input_bytes={input_bytes} exact_positive={verified} seconds={:.3}",inputs.len(),started.elapsed().as_secs_f64());
    Ok(())
}
fn run() -> R<()> {
    let a: Vec<_> = env::args().skip(1).collect();
    let mut rare = false;
    let mut allow_short = false;
    let mut start = 0;
    while let Some(flag) = a.get(start) {
        match flag.as_str() {
            "--rare-first" if !rare => rare = true,
            "--short-quarantine" if !allow_short => allow_short = true,
            s if s.starts_with("--") => return fail("unknown or repeated prefix option"),
            _ => break,
        }
        start += 1;
    }
    let a = &a[start..];
    if a.len() < 6 || (a.len() - 4) % 2 != 0 {
        return fail("usage: sml-corpus-prefix-external [--rare-first] [--short-quarantine] OUT MAX_INPUT_BYTES MAX_SPOOL_BYTES MAX_PARTITION_BYTES (ROOT CANDIDATE_SHA)+");
    }
    let out = Path::new(&a[0]);
    let parent = out.parent().ok_or("output parent")?;
    if !out.is_absolute()
        || parent.canonicalize()? != parent
        || out.exists()
        || out.is_symlink()
        || out.file_name().is_none()
    {
        return fail("output alias/existing");
    }
    let input: u64 = a[1].parse()?;
    let disk: u64 = a[2].parse()?;
    let part: u64 = a[3].parse()?;
    if input == 0
        || input > MAX_INPUT
        || disk == 0
        || disk > MAX_DISK
        || !(36..=MAX_PART).contains(&part)
    {
        return fail("resource envelope");
    }
    for path in a[4..].chunks_exact(2) {
        if out.starts_with(Path::new(&path[0])) || Path::new(&path[0]).starts_with(out) {
            return fail("input output overlap");
        }
    }
    let (docs, n, catalog) = inputs(&a[4..], input)?;
    let stage = parent.join(format!(
        ".prefix-stage-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    let mut dir = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        dir.mode(0o700);
    }
    dir.create(&stage)?;
    let result = (|| -> R<()> {
        execute(
            &stage,
            &docs,
            n,
            catalog,
            disk,
            part,
            JoinOptions { rare, allow_short },
        )?;
        if out.exists() || out.is_symlink() {
            return fail("output appeared");
        }
        fs::rename(&stage, out)?;
        fs::File::open(parent)?.sync_all()?;
        println!("CORPUS_EXTERNAL_PREFIX_COMMITTED");
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&stage);
    }
    result
}
fn main() {
    if let Err(e) = run() {
        eprintln!("CORPUS_EXTERNAL_PREFIX_REFUSED: {e}");
        std::process::exit(2);
    }
}

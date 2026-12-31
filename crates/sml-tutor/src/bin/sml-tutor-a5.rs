//! A5 research pilot. Frozen next-byte evaluation, no certification or deployment.
//! Only the two SHA-pinned A4 CC BY 4.0 rosters are accepted.
//!
//! Run sml-tutor-a5 ROSTER TRAIN_BIN DEV_DOCS NEW_OUTPUT.
//! ROSTER is LF-terminated TSV with no header: TRAIN or DEV, fr or en,
//! UTF-8 byte length, lowercase SHA256. Use A4 pilot manifest order
//! (paired.bin), or A4 ledger order (train.bin) then pilot DEV then
//! remaining DEV in science.jsonl.gz order. DEV_DOCS is A4 dev/docs.
//! Each TRAIN record has one additional LF separator. No cross-document
//! state in history. Read COMPLETE before trusting results. No promotion.
//!
//! The pilot and full runs use the same ~150 MiB counter budget. The
//! smoothed 2-byte model is exact. Longer histories use bounded residual
//! counters and a fixed 50% fallback at each depth. All scores are bits
//! per predicted byte, excluding the first two bytes of each document.
//! Review ranks only TRAIN prefixes. It is not a certified lesson plan.
#![forbid(unsafe_code)]
use sml_core::tutor::{hash::Digest, mastery::check_partitions};
use std::{
    collections::BTreeSet,
    env,
    error::Error,
    fs::{self, File},
    io::{BufReader, BufWriter, Read, Write},
    path::Path,
};
type Result<T> = std::result::Result<T, Box<dyn Error>>;
const PILOT: &str = "5ac7a5659422077d81e11cd3f5ffad77991b24c2a99192e1a74716a6bf3f03d8";
const SCIENCE: &str = "53731ede6677ac54d8a3371fbf41e31f134a75976536913f1773eac968ec3d92";
const DEPTHS: [usize; 5] = [3, 4, 5, 6, 8];
const CAP: usize = 1 << 19;
const ROWS: usize = 1 + 256 + 65536;
#[derive(Clone, Copy, Default)]
struct Cell {
    key: u64,
    credit: u8,
    symbols: [u8; 6],
    counts: [u16; 6],
}
impl Cell {
    // Direct mapped, full key comparison. Collisions age the incumbent,
    // never pooling observations from unrelated contexts.
    fn add(&mut self, key: u64, y: u8) {
        if self.credit == 0 || self.key != key {
            if self.credit > 1 {
                self.credit -= 1;
                return;
            }
            *self = Self {
                key,
                ..Self::default()
            };
        }
        self.credit = self.credit.saturating_add(1);
        if let Some(i) = self.symbols.iter().position(|&s| s == y) {
            self.counts[i] = self.counts[i].saturating_add(1);
        } else if let Some(i) = self.counts.iter().position(|&n| n == 0) {
            self.symbols[i] = y;
            self.counts[i] = 1;
        } else {
            // Misra-Gries residual counts, not an exact follower histogram.
            for n in &mut self.counts {
                *n -= 1;
            }
        }
    }
    fn prob(&self, key: u64, y: u8, p: f64) -> f64 {
        if self.key != key || self.credit == 0 {
            return p;
        }
        let mut total = 0u32;
        let mut hits = 0;
        let mut types = 0;
        for (&s, &n) in self.symbols.iter().zip(&self.counts) {
            total += u32::from(n);
            types += u32::from(n > 0);
            if s == y {
                hits += u32::from(n);
            }
        }
        // Residual counts omit the tail. Preserve at least half the shorter model.
        0.5 * (p + smooth(hits, total, types, p))
    }
}
fn smooth(hits: u32, n: u32, k: u32, p: f64) -> f64 {
    if n == 0 {
        return p;
    }
    let back = 2.0 * f64::from(k);
    (f64::from(hits) + back * p) / (f64::from(n) + back)
}
fn address(h: u64, depth: usize) -> (u64, usize) {
    let key = h & (u64::MAX >> (64 - 8 * depth));
    let mixed = (key ^ (key >> 29)).wrapping_mul(0x9e3779b97f4a7c15);
    (key, (mixed >> 45) as usize)
}
#[derive(Clone)]
struct Row {
    freq: [u32; 256],
    n: u32,
    k: u32,
}
struct Model {
    base: Vec<Row>,
    levels: Vec<Vec<Cell>>,
}
fn short(h: u64) -> [usize; 3] {
    [0, 1 + (h & 255) as usize, 257 + (h & 65535) as usize]
}
impl Model {
    fn new() -> Self {
        Self {
            base: vec![
                Row {
                    freq: [0; 256],
                    n: 0,
                    k: 0
                };
                ROWS
            ],
            levels: DEPTHS.map(|_| vec![Cell::default(); CAP]).into(),
        }
    }
    fn train(&mut self, b: &[u8]) {
        let mut h = 0;
        for (i, &y) in b.iter().enumerate() {
            if i >= 2 {
                for j in short(h) {
                    let r = &mut self.base[j];
                    let f = &mut r.freq[y as usize];
                    r.k += u32::from(*f == 0);
                    *f += 1;
                    r.n += 1;
                }
                for (level, d) in self.levels.iter_mut().zip(DEPTHS) {
                    if i < d {
                        break;
                    }
                    let (k, j) = address(h, d);
                    level[j].add(k, y);
                }
            }
            h = (h << 8) | u64::from(y);
        }
    }
    fn loss(&self, b: &[u8]) -> [f64; 4] {
        let mut h = 0;
        let mut l = [0.; 4];
        for (i, &y) in b.iter().enumerate() {
            if i >= 2 {
                let mut p = 1. / 256.;
                for j in short(h) {
                    let r = &self.base[j];
                    let f = r.freq[y as usize];
                    p = smooth(f, r.n, r.k, p);
                    if j >= 257 {
                        l[0] -= ((f64::from(f) + 1.) / (f64::from(r.n) + 256.)).log2();
                    }
                }
                l[1] -= p.log2();
                for (level, d) in self.levels.iter().zip(DEPTHS) {
                    if i >= d {
                        let (k, j) = address(h, d);
                        p = level[j].prob(k, y, p);
                    }
                    if d == 4 {
                        l[2] -= p.log2();
                    }
                }
                l[3] -= p.log2();
            }
            h = (h << 8) | u64::from(y);
        }
        l
    }
    fn save(&self, p: &Path, pin: &str) -> Result<()> {
        let mut f = BufWriter::new(File::create_new(p)?);
        f.write_all(b"SML-A5-02")?;
        f.write_all(pin.as_bytes())?;
        for r in &self.base {
            for x in r.freq {
                f.write_all(&x.to_le_bytes())?;
            }
        }
        for c in self.levels.iter().flatten() {
            f.write_all(&c.key.to_le_bytes())?;
            f.write_all(&[c.credit])?;
            f.write_all(&c.symbols)?;
            for x in c.counts {
                f.write_all(&x.to_le_bytes())?;
            }
        }
        f.flush()?;
        Ok(())
    }
    fn restore(p: &Path, pin: &str) -> Result<Self> {
        let mut f = BufReader::new(File::open(p)?);
        let mut header = [0; 73];
        f.read_exact(&mut header)?;
        if header[..9] != *b"SML-A5-02" || header[9..] != *pin.as_bytes() {
            return Err("wrong A5 source".into());
        }
        let mut m = Self::new();
        for r in &mut m.base {
            for v in &mut r.freq {
                let mut b = [0; 4];
                f.read_exact(&mut b)?;
                *v = u32::from_le_bytes(b);
                r.n = r.n.checked_add(*v).ok_or("bad count")?;
                r.k += u32::from(*v > 0);
            }
        }
        for c in m.levels.iter_mut().flatten() {
            let mut b = [0; 8];
            f.read_exact(&mut b)?;
            c.key = u64::from_le_bytes(b);
            f.read_exact(std::slice::from_mut(&mut c.credit))?;
            f.read_exact(&mut c.symbols)?;
            for v in &mut c.counts {
                let mut b = [0; 2];
                f.read_exact(&mut b)?;
                *v = u16::from_le_bytes(b);
            }
        }
        if f.read(&mut [0])? != 0 {
            return Err("trailing model bytes".into());
        }
        Ok(m)
    }
}
#[derive(Clone)]
struct Doc {
    lang: String,
    len: usize,
    id: Digest,
}
fn checked(d: &Doc, mut reader: impl Read) -> Result<Vec<u8>> {
    let mut b = vec![0; d.len];
    reader.read_exact(&mut b)?;
    if Digest::of(&b) != d.id {
        return Err("changed document".into());
    }
    Ok(b)
}
fn visit(train: &[Doc], stream: &Path, mut apply: impl FnMut(&Doc, &[u8])) -> Result<()> {
    let mut f = BufReader::new(File::open(stream)?);
    for d in train {
        let b = checked(d, &mut f)?;
        let mut sep = [0];
        f.read_exact(&mut sep)?;
        if sep != [10] {
            return Err("document boundary".into());
        }
        apply(d, &b);
    }
    if f.read(&mut [0])? != 0 {
        return Err("trailing TRAIN".into());
    }
    Ok(())
}
fn roster(raw: &str) -> Result<(Vec<Doc>, Vec<Doc>, Digest)> {
    let (mut train, mut dev) = (vec![], vec![]);
    let mut seen = BTreeSet::new();
    for l in raw.lines() {
        let fields: Vec<_> = l.split('\t').collect();
        let [role, lang, n, k] = fields.as_slice() else {
            return Err("invalid roster".into());
        };
        let id = Digest::from_hex(k).ok_or("digest")?;
        let len = n.parse()?;
        if !seen.insert(id) || !matches!(*lang, "fr" | "en") || !(2048..=262144).contains(&len) {
            return Err("duplicate or invalid document".into());
        }
        let d = Doc {
            lang: lang.to_string(),
            len,
            id,
        };
        match *role {
            "TRAIN" if dev.is_empty() => train.push(d),
            "DEV" => dev.push(d),
            _ => return Err("partition order".into()),
        }
    }
    if train.is_empty() || dev.is_empty() {
        return Err("empty split".into());
    }
    let ids = |v: &[Doc]| v.iter().map(|d| d.id).collect::<Vec<_>>();
    let identity =
        check_partitions(&ids(&train), &ids(&dev), &[], &[]).map_err(|_| "Tutor split leak")?;
    Ok((train, dev, identity.digest()))
}
fn run(manifest: &Path, stream: &Path, dir: &Path, out: &Path) -> Result<()> {
    if fs::metadata(manifest)?.len() > 2_000_000 {
        return Err("oversized manifest".into());
    }
    let raw = fs::read_to_string(manifest)?;
    let pin = Digest::of(raw.as_bytes()).to_hex();
    if !matches!(pin.as_str(), PILOT | SCIENCE) {
        return Err("unapproved A4 roster".into());
    }
    let (train, dev, identity) = roster(&raw)?;
    fs::create_dir(out)?;
    let mut m = Model::new();
    visit(&train, stream, |_, b| m.train(b))?;
    let path = out.join("counts.a5");
    m.save(&path, &pin)?;
    drop(m);
    let m = Model::restore(&path, &pin)?;
    // Rank TRAIN prefixes only. No DEV-dependent replay or automatic writes to the knowledge store.
    let mut review = Vec::new();
    visit(&train, stream, |d, b| {
        let t = &b[..b.len().min(2048)];
        review.push((m.loss(t)[3] / (t.len() - 2) as f64, d.clone()));
    })?;
    review.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut plan = File::create_new(out.join("review.tsv"))?;
    writeln!(plan, "language\tsha256\ttrain_prefix_bpb")?;
    for lang in ["fr", "en"] {
        for (loss, d) in review.iter().filter(|x| x.1.lang == lang).take(32) {
            writeln!(plan, "{lang}\t{}\t{loss:.9}", d.id.to_hex())?;
        }
    }
    let mut f = File::create_new(out.join("dev.tsv"))?;
    writeln!(
        f,
        "language\tsha256\tevents\tadd_one_2\tsmooth_2\tdepth_4\tdepth_8"
    )?;
    for d in dev {
        let name = d.id.to_hex();
        let p = dir.join(format!("{name}.md"));
        if fs::symlink_metadata(&p)?.len() != d.len as u64 || !fs::symlink_metadata(&p)?.is_file() {
            return Err("DEV file".into());
        }
        let b = checked(&d, File::open(p)?)?;
        let n = b.len() - 2;
        let [a, b, c, e] = m.loss(&b).map(|x| x / n as f64);
        writeln!(
            f,
            "{}\t{name}\t{n}\t{a:.12}\t{b:.12}\t{c:.12}\t{e:.12}",
            d.lang
        )?;
    }
    let digest = Digest::of(&fs::read(path)?).to_hex();
    let mut seal = File::create_new(out.join("COMPLETE"))?;
    writeln!(
        seal,
        "A5_V2\t{pin}\t{}\t{digest}\tTEST_UNOPENED\tNOT_PROMOTED",
        identity.to_hex()
    )?;
    Ok(())
}
#[path = "sml-tutor-a5/a6.rs"]
mod a6;
#[path = "sml-tutor-a5/document_closure.rs"]
mod document_closure;
#[path = "sml-tutor-a5/referent_proposals.rs"]
mod referent_proposals;
#[path = "sml-tutor-a5/relation_closure.rs"]
mod relation_closure;
#[path = "sml-tutor-a5/semantic_certified.rs"]
mod semantic_certified;
#[path = "sml-tutor-a5/source_custody.rs"]
mod source_custody;
fn main() -> Result<()> {
    let a: Vec<_> = env::args_os().collect();
    if a.get(1)
        .is_some_and(|x| x == "--numeric-referent-proposals")
    {
        return referent_proposals::run(&a[2..]);
    }
    if a.get(1).is_some_and(|x| x == "--numeric-relation-closure") {
        return relation_closure::run(&a[2..]);
    }
    if a.get(1).is_some_and(|x| x == "--numeric-source-custody") {
        return source_custody::run(&a[2..]);
    }
    if a.get(1).is_some_and(|x| x == "--numeric-document-closure") {
        return document_closure::run(&a[2..]);
    }
    if a.get(1)
        .is_some_and(|x| x == "--numeric-semantic-transform-certified")
    {
        return semantic_certified::run(&a[2..], false);
    }
    if a.get(1)
        .is_some_and(|x| x == "--numeric-semantic-transform-certified-chain")
    {
        return semantic_certified::run(&a[2..], true);
    }
    // Host opt-in. The actual ordinary readers publish their pending intent
    // before waiting for a bounded study unit to yield. Existing callers with
    // no configured priority root see no new lock or behavioral change.
    let _study_inference = if a.get(1).is_some_and(|x| {
        matches!(
            x.to_str(),
            Some(
                "--a23-read"
                    | "--a24-read"
                    | "--a25-read"
                    | "--a26-read"
                    | "--a26-baseline-read"
                    | "--a26-semantic-r2-eval"
                    | "--a26-nir-read"
                    | "--a26-residual-read"
                    | "--a27-read"
                    | "--a27-memory-query"
                    | "--a27-candidate-read"
                    | "--a27-r3-read"
                    | "--episodic-read"
                    | "--supervised-read"
                    | "--g25-read"
            )
        )
    }) {
        if let Some(root) = env::var_os("SML_STUDY_PRIORITY_ROOT") {
            Some(
                sml_tutor::study_priority::StudyArbiter::open(std::path::Path::new(&root))?
                    .inference()?,
            )
        } else {
            None
        }
    } else {
        None
    };
    if a.get(1).is_some_and(|x| {
        x.to_string_lossy().starts_with("--a7-")
            || x.to_string_lossy().starts_with("--a8-")
            || x.to_string_lossy().starts_with("--a9-")
            || x.to_string_lossy().starts_with("--a10-")
            || x.to_string_lossy().starts_with("--a11-")
            || x.to_string_lossy().starts_with("--a12-")
            || x.to_string_lossy().starts_with("--a13-")
            || x.to_string_lossy().starts_with("--a14-")
            || x.to_string_lossy().starts_with("--a15-")
            || x.to_string_lossy().starts_with("--a16-")
            || x.to_string_lossy().starts_with("--a17-")
            || x.to_string_lossy().starts_with("--a18-")
            || x.to_string_lossy().starts_with("--a19-")
            || x.to_string_lossy().starts_with("--a20-")
            || x.to_string_lossy().starts_with("--a21-")
            || x.to_string_lossy().starts_with("--a22-")
            || x == "--a23-read"
            || x == "--a24-read"
            || x == "--a25-read"
            || x == "--a26-nir-read"
            || x == "--episodic-nir-probe"
            || x == "--a26-read"
            || x == "--a26-baseline-read"
            || x == "--a26-semantic-r2-eval"
            || x == "--a27-read"
            || x == "--a27-memory-query"
            || x == "--episodic-memory-probe"
            || x == "--memory-snapshot-build"
            || x == "--a27-candidate-read"
            || x == "--a27-r3-read"
            || x == "--episodic-r3-probe"
            || x == "--a26-residual-read"
            || x == "--episodic-read"
            || x == "--supervised-read"
            || x.to_string_lossy().starts_with("--numeric-")
            || x == "--g25-read"
    }) {
        return a6::a7::cli(&a[1..]);
    }
    if let [_, flag, manifest, stream, out] = a.as_slice() {
        if flag == "--a6-fit" {
            return a6::fit(manifest.as_ref(), stream.as_ref(), out.as_ref());
        }
    }
    if let [_, flag, manifest, root, pin, a5, dev, out] = a.as_slice() {
        if flag == "--a6-score" {
            return a6::evaluate(
                manifest.as_ref(),
                root.as_ref(),
                pin.to_str().ok_or("invalid pin")?,
                a5.as_ref(),
                dev.as_ref(),
                out.as_ref(),
            );
        }
    }
    let [_, manifest, stream, dir, out] = a.as_slice() else {
        return Err("ROSTER TRAIN_BIN DEV_DOCS NEW_OUTPUT".into());
    };
    run(
        manifest.as_ref(),
        stream.as_ref(),
        dir.as_ref(),
        out.as_ref(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zero_and_collision() {
        let mut c = Cell::default();
        c.add(0, 0);
        c.add(0, 0);
        c.add(42, 8);
        assert_eq!(c.prob(42, 8, 0.25), 0.25);
        assert!(c.prob(0, 0, 0.25) > 0.25);
        c.add(42, 8);
        assert_eq!(c.prob(0, 0, 0.25), 0.25);
        assert!(c.prob(42, 8, 0.25) > 0.25);
    }
    #[test]
    fn residual_distribution_is_normalized() {
        let mut c = Cell::default();
        for y in 0..=255 {
            c.add(3, y);
        }
        for y in [0, 0, 2, 2, 4, 0] {
            c.add(3, y);
        }
        let mass: f64 = (0..=255).map(|y| c.prob(3, y, 1. / 256.)).sum();
        assert!((mass - 1.).abs() < 1e-12);
    }
    #[test]
    fn exact_suffix_and_boundary() {
        assert_eq!(address(0x61626364, 3), address(0x78626364, 3));
        assert_ne!(address(0x61626364, 4), address(0x78626364, 4));
        assert_eq!(address(u64::MAX, 8).0, u64::MAX);
        let mut m = Model::new();
        m.train(b"ab");
        m.train(b"cde");
        assert_eq!(m.base[0].n, 1);
        assert_eq!(m.base[0].freq[b'e' as usize], 1);
        assert_eq!(m.loss(b"cde")[1], m.loss(b"cde")[3]);
        for _ in 0..20 {
            m.train(b"alphabet");
            m.train(b"elephant");
        }
        let l = m.loss(b"elephant");
        assert!(l[3] < l[1]);
        assert_eq!(l, m.loss(b"elephant"));
    }
    #[test]
    fn refuse_held_out_data_and_duplicates() {
        let a = Digest::of(b"a").to_hex();
        let b = Digest::of(b"b").to_hex();
        let s = format!("TRAIN\tfr\t2048\t{a}\nDEV\ten\t2048\t{b}\n");
        assert!(roster(&s).is_ok());
        for bad in [
            s.replace(&b, &a),
            s.replace("DEV", "TEST"),
            s.replace("DEV", "TRAIN"),
            s.replace("fr", "de"),
        ] {
            assert!(roster(&bad).is_err());
        }
    }
    #[test]
    fn damaged_or_short_document() {
        let doc = Doc {
            lang: "fr".into(),
            len: 3,
            id: Digest::of(b"abc"),
        };
        assert!(checked(&doc, &b"abc"[..]).is_ok());
        assert!(checked(&doc, &b"ab"[..]).is_err());
        assert!(checked(&doc, &b"abd"[..]).is_err());
    }
}

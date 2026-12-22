//! A6. Language is supplied by the pinned roster. No automatic detection.
//! Fit only consumes TRAIN. The scoring command never trains.
use super::*;
#[path = "a7.rs"]
pub(crate) mod a7;
use std::thread;

const SLOTS: usize = 1 << 18;
const LANGS: [&str; 2] = ["fr", "en"];
const DEPTHS_LONG: [usize; 3] = [16, 32, 64];
const MAGIC: &[u8; 8] = b"SML-A6-1";
// In A7 only, zero in the one-byte depth field denotes 256.
fn table_magic(depth: usize) -> &'static [u8; 8] {
    if depth > 64 {
        b"SML-A7-1"
    } else {
        MAGIC
    }
}
const BANK_LEN: u64 = 138_150_985;

fn input(p: &Path) -> Result<(Vec<Doc>, Vec<Doc>, Digest)> {
    if fs::metadata(p)?.len() > 2_000_000 {
        return Err("oversized roster".into());
    }
    let raw = fs::read_to_string(p)?;
    if Digest::of(raw.as_bytes()).to_hex() != SCIENCE {
        return Err("A6 requires the full A4 science roster".into());
    }
    roster(&raw)
}
fn lane(d: &Doc) -> usize {
    usize::from(d.lang == "en")
}

// Each table owns one depth. Hashes choose a slot only. The complete
// suffix must match before the follower distribution can be used.
fn slot(context: &[u8]) -> usize {
    let mut h = 0x9e3779b97f4a7c15u64;
    for chunk in context.chunks_exact(8) {
        let x = u64::from_le_bytes(chunk.try_into().expect("chunk of eight"));
        h = (h ^ x).rotate_left(27).wrapping_mul(0xbf58476d1ce4e5b9);
    }
    ((h ^ (h >> 32)) as usize) & (SLOTS - 1)
}
struct Table {
    depth: usize,
    keys: Vec<u8>,
    cells: Vec<Cell>,
}
impl Table {
    fn new(depth: usize) -> Self {
        Self {
            depth,
            keys: vec![0; depth * SLOTS],
            cells: vec![Cell::default(); SLOTS],
        }
    }
    fn observe(&mut self, context: &[u8], y: u8) {
        let j = slot(context);
        let c = &mut self.cells[j];
        let key = &mut self.keys[j * self.depth..(j + 1) * self.depth];
        if c.credit == 0 || key != context {
            if c.credit > 1 {
                c.credit -= 1;
                return;
            }
            *c = Cell::default();
            key.copy_from_slice(context);
        }
        // The key lives in keys rather than in the A5 cell's u64.
        c.add(0, y);
    }
    fn train(&mut self, b: &[u8]) {
        for w in b.windows(self.depth + 1) {
            self.observe(&w[..self.depth], w[self.depth]);
        }
    }
    fn save(&self, p: &Path, lang: usize) -> Result<()> {
        let mut f = BufWriter::new(File::create_new(p)?);
        f.write_all(table_magic(self.depth))?;
        f.write_all(&[lang as u8, self.depth as u8])?;
        f.write_all(&self.keys)?;
        for c in &self.cells {
            f.write_all(&[c.credit])?;
            f.write_all(&c.symbols)?;
            for n in c.counts {
                f.write_all(&n.to_le_bytes())?;
            }
        }
        f.flush()?;
        Ok(())
    }
}
fn names(lang: usize) -> [String; 4] {
    [8, 16, 32, 64].map(|d| format!("{}-{d}.bank", LANGS[lang]))
}
fn len(i: usize) -> u64 {
    if i == 0 {
        BANK_LEN
    } else {
        10 + ((DEPTHS_LONG[i - 1] + 19) * SLOTS) as u64
    }
}
fn digest(p: &Path, size: u64) -> Result<String> {
    let md = fs::symlink_metadata(p)?;
    if !md.is_file() || md.len() != size {
        return Err("bad bank size or type".into());
    }
    Ok(Digest::of(&fs::read(p)?).to_hex())
}
fn receipt(out: &Path, id: Digest) -> Result<String> {
    let mut s = format!("A6_V1\t{SCIENCE}\t{}\tTRAIN_ONLY\n", id.to_hex());
    for lang in 0..2 {
        for (i, name) in names(lang).iter().enumerate() {
            s.push_str(&format!("{name}\t{}\n", digest(&out.join(name), len(i))?));
        }
    }
    Ok(s)
}
pub(super) fn fit(manifest: &Path, stream: &Path, out: &Path) -> Result<()> {
    let (train, _, id) = input(manifest)?;
    fs::create_dir(out)?;
    let mut docs: [Vec<Vec<u8>>; 2] = [vec![], vec![]];
    visit(&train, stream, |d, b| docs[lane(d)].push(b.to_vec()))?;
    // Fixed roster bounds retained text to 857,403,356 bytes. One writer
    // per bank, preserving the original per-language order.
    thread::scope(|scope| -> Result<()> {
        let mut jobs = vec![];
        for (lang, part) in docs.iter().enumerate() {
            for (i, name) in names(lang).into_iter().enumerate() {
                let path = out.join(name);
                jobs.push(scope.spawn(move || {
                    if i == 0 {
                        let mut m = Model::new();
                        for b in part {
                            m.train(b);
                        }
                        m.save(&path, SCIENCE).map_err(|e| e.to_string())
                    } else {
                        let mut t = Table::new(DEPTHS_LONG[i - 1]);
                        for b in part {
                            t.train(b);
                        }
                        t.save(&path, lang).map_err(|e| e.to_string())
                    }
                }));
            }
        }
        for j in jobs {
            j.join().map_err(|_| "A6 worker failed")??;
        }
        Ok(())
    })?;
    let seal = receipt(out, id)?;
    File::create_new(out.join("COMPLETE"))?.write_all(seal.as_bytes())?;
    println!("A6_TRAIN_COMPLETE {}", Digest::of(seal.as_bytes()).to_hex());
    Ok(())
}

impl Table {
    fn restore(p: &Path, depth: usize, lang: usize) -> Result<Self> {
        let mut f = BufReader::new(File::open(p)?);
        let mut header = [0; 10];
        f.read_exact(&mut header)?;
        if &header[..8] != table_magic(depth) || header[8..] != [lang as u8, depth as u8] {
            return Err("wrong lane or window".into());
        }
        let mut table = Self::new(depth);
        f.read_exact(&mut table.keys)?;
        for c in &mut table.cells {
            f.read_exact(std::slice::from_mut(&mut c.credit))?;
            f.read_exact(&mut c.symbols)?;
            for n in &mut c.counts {
                let mut b = [0; 2];
                f.read_exact(&mut b)?;
                *n = u16::from_le_bytes(b);
            }
        }
        if f.read(&mut [0])? != 0 {
            return Err("trailing bytes".into());
        }
        Ok(table)
    }
    fn predict(&self, history: &[u8], y: u8, p: f64) -> (f64, bool) {
        let Some(start) = history.len().checked_sub(self.depth) else {
            return (p, false);
        };
        let context = &history[start..];
        let j = slot(context);
        let c = &self.cells[j];
        if c.credit == 0 || &self.keys[j * self.depth..(j + 1) * self.depth] != context {
            return (p, false);
        }
        (c.prob(0, y, p), true)
    }
}
struct Lane {
    short: Model,
    long: Vec<Table>,
}
impl Lane {
    fn load(root: &Path, lang: usize) -> Result<Self> {
        let n = names(lang);
        let short = Model::restore(&root.join(&n[0]), SCIENCE)?;
        let mut long = vec![];
        for (i, d) in DEPTHS_LONG.into_iter().enumerate() {
            long.push(Table::restore(&root.join(&n[i + 1]), d, lang)?);
        }
        Ok(Self { short, long })
    }
    fn score(&self, b: &[u8]) -> ([f64; 4], [usize; 3]) {
        self.measure::<4, 3>(b)
    }
    fn measure<const N: usize, const M: usize>(&self, b: &[u8]) -> ([f64; N], [usize; M]) {
        assert_eq!((N, M), (self.long.len() + 1, self.long.len()));
        let mut losses = [0.; N];
        let mut matched = [0; M];
        let mut h = 0;
        for (i, &y) in b.iter().enumerate() {
            if i >= 2 {
                let mut p = 1. / 256.;
                for j in short(h) {
                    let r = &self.short.base[j];
                    p = smooth(r.freq[y as usize], r.n, r.k, p);
                }
                for (level, d) in self.short.levels.iter().zip(DEPTHS) {
                    if i >= d {
                        let (k, j) = address(h, d);
                        p = level[j].prob(k, y, p);
                    }
                }
                losses[0] -= p.log2();
                for (j, t) in self.long.iter().enumerate() {
                    let (next, hit) = t.predict(&b[..i], y, p);
                    matched[j] += usize::from(hit);
                    p = next;
                    losses[j + 1] -= p.log2();
                }
            }
            h = (h << 8) | u64::from(y);
        }
        (losses, matched)
    }
}
const PRIOR: [&str; 2] = [
    "cecba76b9cb36793b45d481ce8074792578e65bd64e8d85ed701538156f66cab",
    "160eab7b3d92096a679082ec5c303dcb7735419f1f6fbb59b03c3f5ee7a1c8ce",
];
fn reference(path: &Path, i: usize) -> Result<Model> {
    let p = path.join(["pilot", "science"][i]).join("counts.a5");
    if digest(&p, BANK_LEN)? != PRIOR[i] {
        return Err("changed A5 weights".into());
    }
    Model::restore(&p, [PILOT, SCIENCE][i])
}
#[derive(Clone, Copy, Default)]
struct Group {
    events: usize,
    loss: [f64; 6],
}
impl Group {
    fn add(&mut self, n: usize, loss: [f64; 6]) {
        self.events += n;
        for (v, x) in self.loss.iter_mut().zip(loss) {
            *v += x;
        }
    }
}
// Evaluate each candidate as a single policy for the whole language.
// Both cohorts must meet both A5 baselines. No per-document cherry picking.
fn guard(groups: &[Group; 2]) -> Result<Option<usize>> {
    if groups
        .iter()
        .any(|g| g.events == 0 || g.loss.iter().any(|x| !x.is_finite() || *x < 0.))
    {
        return Err("missing or invalid validation group".into());
    }
    Ok((2..6)
        .filter(|&j| groups.iter().all(|g| g.loss[j] <= g.loss[0].min(g.loss[1])))
        .min_by(|&a, &b| {
            let score = |j: usize| groups.iter().map(|g| g.loss[j]).sum::<f64>();
            score(a).total_cmp(&score(b))
        }))
}
// Negative log probability of a uniform document-level mixture. By
// telescoping, this equals sequential prediction with weights proportional
// to the two likelihoods of the already observed prefix. Reset per document.
fn mixture(a: f64, b: f64) -> f64 {
    a.min(b) + 1.0 - (1.0 + (-(a - b).abs()).exp2()).log2()
}
fn verify(root: &Path, id: Digest, pin: &str) -> Result<()> {
    let seal = receipt(root, id)?;
    if Digest::of(seal.as_bytes()).to_hex() != pin
        || fs::read_to_string(root.join("COMPLETE"))? != seal
    {
        return Err("bank receipt mismatch".into());
    }
    Ok(())
}
pub(super) fn evaluate(
    manifest: &Path,
    root: &Path,
    pin: &str,
    a5: &Path,
    devdir: &Path,
    out: &Path,
) -> Result<()> {
    let (_, dev, id) = input(manifest)?;
    verify(root, id, pin)?;
    let prior = [reference(a5, 0)?, reference(a5, 1)?];
    let lanes = [Lane::load(root, 0)?, Lane::load(root, 1)?];
    fs::create_dir(out)?;
    let mut groups = [[Group::default(); 2]; 2];
    let mut adaptive = groups;
    let mut report = BufWriter::new(File::create_new(out.join("dev.tsv"))?);
    writeln!(report,"language\tcohort\tsha256\tevents\ta5_pilot\ta5_science\ta6_8\ta6_16\ta6_32\ta6_64\thits16\thits32\thits64\tmix_8\tmix_16\tmix_32\tmix_64")?;
    for (i, d) in dev.iter().enumerate() {
        let l = lane(d);
        let name = d.id.to_hex();
        let path = devdir.join(format!("{name}.md"));
        let md = fs::symlink_metadata(&path)?;
        if !md.is_file() || md.len() != d.len as u64 {
            return Err("changed DEV file".into());
        }
        let b = checked(d, File::open(path)?)?;
        let n = b.len() - 2;
        let (loss, matched) = lanes[l].score(&b);
        let values = [
            prior[0].loss(&b)[3],
            prior[1].loss(&b)[3],
            loss[0],
            loss[1],
            loss[2],
            loss[3],
        ];
        // SCIENCE pins the ordering, including the first 83 A4 pilot documents.
        let cohort = usize::from(i >= 83);
        groups[l][cohort].add(n, values);
        let (other, _) = lanes[1 - l].score(&b);
        let mut mixed = values;
        for j in 0..4 {
            mixed[j + 2] = mixture(loss[j], other[j]);
        }
        adaptive[l][cohort].add(n, mixed);
        write!(
            report,
            "{}\t{}\t{name}\t{n}",
            d.lang,
            ["pilot", "extra"][cohort]
        )?;
        for x in values {
            write!(report, "\t{:.12}", x / n as f64)?;
        }
        write!(report, "\t{}\t{}\t{}", matched[0], matched[1], matched[2])?;
        for x in &mixed[2..] {
            write!(report, "\t{:.12}", x / n as f64)?;
        }
        writeln!(report)?;
    }
    report.flush()?;
    let mut decision = String::from("language\tmetadata\tmixture\n");
    for (l, g) in groups.iter().enumerate() {
        let choice = guard(g)?.map_or("KEEP_A5", |i| ["A6_8", "A6_16", "A6_32", "A6_64"][i - 2]);
        let policy = guard(&adaptive[l])?.map_or("KEEP_A5", |i| {
            ["MIX_8", "MIX_16", "MIX_32", "MIX_64"][i - 2]
        });
        decision.push_str(&format!("{}\t{choice}\t{policy}\n", LANGS[l]));
    }
    verify(root, id, pin)?;
    File::create_new(out.join("guard.tsv"))?.write_all(decision.as_bytes())?;
    let hash = Digest::of(&fs::read(out.join("dev.tsv"))?).to_hex();
    let guard_hash = Digest::of(decision.as_bytes()).to_hex();
    writeln!(
        File::create_new(out.join("COMPLETE"))?,
        "A6_DEV_V2\t{pin}\t{hash}\t{guard_hash}\tTEST_UNOPENED\tNOT_PROMOTED"
    )?;
    print!("{decision}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mixture_matches_sequential_prefix_only_prediction() {
        let mut w = 0.5;
        let (mut a, mut b, mut online) = (0.0, 0.0, 0.0);
        for (p, q) in [(0.8_f64, 0.2_f64), (0.4, 0.1), (0.2, 0.9), (0.99, 0.3)] {
            let prediction = w * p + (1.0 - w) * q;
            online -= prediction.log2();
            w = w * p / prediction;
            a -= p.log2();
            b -= q.log2();
            assert!((online - mixture(a, b)).abs() < 1e-12);
        }
        assert_eq!(mixture(1e6, 1e6), 1e6);
        assert_eq!(mixture(1e6, 2.), 3.);
        assert_eq!(mixture(a, b), mixture(b, a));
    }
    #[test]
    fn guard_fails_closed_for_either_cohort() {
        let mut g = Group::default();
        g.add(100, [15., 14., 14.5, 12., 11., 10.]);
        assert_eq!(guard(&[g, g]).unwrap(), Some(5));
        let mut other = g;
        other.loss[5] = 14.01;
        assert_eq!(guard(&[g, other]).unwrap(), Some(4));
        other.loss[1] = 9.;
        assert_eq!(guard(&[g, other]).unwrap(), None);
        other.loss[4] = f64::NAN;
        assert!(guard(&[g, other]).is_err());
        assert!(guard(&[Group::default(), g]).is_err());
    }
    #[test]
    fn complete_suffix_is_checked_even_on_collision() {
        let mut t = Table::new(16);
        let a = [0u8; 16];
        let mut b = a;
        b[0] = 1;
        let j = slot(&a);
        // Deliberately place another suffix in the queried bucket.
        t.keys[j * 16..(j + 1) * 16].copy_from_slice(&b);
        t.cells[j].add(0, 7);
        assert_eq!(t.predict(&a, 7, 0.2), (0.2, false));
        t.observe(&a, 7);
        assert!(t.predict(&a, 7, 0.2).0 > 0.2);
        assert_eq!(t.predict(&a[1..], 7, 0.2), (0.2, false));
        let mass: f64 = (0..=255).map(|y| t.predict(&a, y, 1. / 256.).0).sum();
        assert!((mass - 1.).abs() < 1e-10);
    }
    #[test]
    fn history_resets_and_lanes_stay_separate() {
        for d in DEPTHS_LONG {
            let mut fr = Table::new(d);
            let en = Table::new(d);
            let b = vec![5; d + 1];
            fr.train(&b[..d]);
            fr.train(&b[d..]);
            assert_eq!(fr.predict(&b[..d], 5, 0.1), (0.1, false));
            fr.train(&b);
            assert!(fr.predict(&b[..d], 5, 0.1).1);
            assert_eq!(en.predict(&b[..d], 5, 0.1), (0.1, false));
            let mut other = b.clone();
            other[0] = 8;
            assert_eq!(fr.predict(&other[..d], 5, 0.1), (0.1, false));
        }
    }
    #[test]
    fn table_roundtrip_rejects_wrong_bank_and_trailing_data() -> Result<()> {
        let dir = env::temp_dir().join(format!("sml-a6-{}", std::process::id()));
        fs::create_dir(&dir)?;
        let path = dir.join("test.bank");
        let mut t = Table::new(16);
        t.train(&[1; 17]);
        t.save(&path, 0)?;
        assert_eq!(fs::metadata(&path)?.len(), len(1));
        assert_eq!(
            Table::restore(&path, 16, 0)?.predict(&[1; 16], 1, 0.2),
            t.predict(&[1; 16], 1, 0.2)
        );
        assert!(Table::restore(&path, 32, 0).is_err());
        assert!(Table::restore(&path, 16, 1).is_err());
        File::options().append(true).open(&path)?.write_all(&[0])?;
        assert!(Table::restore(&path, 16, 0).is_err());
        fs::remove_file(path)?;
        fs::remove_dir(dir)?;
        Ok(())
    }
}

//! A26 language-bank sufficient-statistics transport. The packed quantized bank
//! is not invertible. Rebuild the old bank exactly before adding new TRAIN deltas.
use sml_core::tutor::hash::Digest;
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::Read,
    path::{Component, Path, PathBuf},
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const TRI: usize = 1 << 24;
const SIZE: usize = 1 << 25;
const DIM: usize = 128;
const DELTA_BYTES: usize = 40 + SIZE * 4;
pub(super) const BANK_BYTES: usize = 40 + SIZE;
pub(super) const BANK_MAGIC: &[u8] = b"SML10V01";
const DELTA_MAGIC: &[u8] = b"SML10D01";
const RESEARCH_DELTA_MAGIC: &[u8] = b"SML10R01";
const MAX_DELTAS: usize = 512;
const MAX_CATALOG: usize = 1024 * 1024;

fn pin(text: &str) -> Result<Digest> {
    let d = Digest::from_hex(text).ok_or("invalid independent delta pin")?;
    if d == Digest::ZERO || d.to_hex() != text {
        return Err("noncanonical delta pin".into());
    }
    Ok(d)
}
fn read(p: &Path, cap: usize) -> Result<Vec<u8>> {
    let meta = fs::symlink_metadata(p)?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > cap as u64 {
        return Err("delta input bound or alias".into());
    }
    let mut b = Vec::new();
    b.try_reserve_exact(meta.len() as usize)?;
    File::open(p)?.take(cap as u64 + 1).read_to_end(&mut b)?;
    if b.len() as u64 != meta.len() || b.len() > cap {
        return Err("delta input length changed".into());
    }
    Ok(b)
}
fn resolved(root: &Path, relative: &str) -> Result<PathBuf> {
    let p = Path::new(relative);
    if relative.is_empty()
        || relative.len() > 512
        || !relative.is_ascii()
        || relative.chars().any(char::is_control)
        || !p.components().all(|c| matches!(c, Component::Normal(_)))
    {
        return Err("unsafe delta catalog path".into());
    }
    let p = root.join(p);
    if fs::canonicalize(&p)? != p || !p.starts_with(root) {
        return Err("delta path alias or escape".into());
    }
    Ok(p)
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Parent,
    New,
    Research,
}
impl Phase {
    fn magic(self) -> &'static [u8] {
        match self {
            Self::Parent | Self::New => DELTA_MAGIC,
            Self::Research => RESEARCH_DELTA_MAGIC,
        }
    }
}
struct Entry {
    phase: Phase,
    path: PathBuf,
    digest: Digest,
}
fn roster_scope(
    root: &Path,
    catalog: &Path,
    pin_expected: Digest,
    language: &str,
    parent_required: bool,
    research: bool,
) -> Result<Vec<Entry>> {
    if !root.is_absolute()
        || fs::canonicalize(root)? != root
        || !fs::symlink_metadata(root)?.is_dir()
    {
        return Err("delta root must be canonical directory".into());
    }
    let bytes = read(catalog, MAX_CATALOG)?;
    if Digest::of(&bytes) != pin_expected || pin_expected == Digest::ZERO {
        return Err("delta catalog pin mismatch".into());
    }
    let text = std::str::from_utf8(&bytes)?;
    if !text.ends_with('\n') || text.contains('\r') || !text.is_ascii() {
        return Err("delta catalog framing".into());
    }
    let mut ls = text.lines();
    if ls.next()
        != Some(if research {
            "SML_A10_DELTA_RESEARCH_V1"
        } else {
            "SML_A10_DELTA_CATALOG_V1"
        })
        || ls.next() != Some(language)
        || ls.next() != Some("phase\tpath\tsha256")
    {
        return Err("delta catalog language or header".into());
    }
    let mut entries = Vec::new();
    let mut paths = BTreeSet::new();
    let mut digests = BTreeSet::new();
    let mut seen_new = false;
    for row in ls {
        let fields: Vec<_> = row.split('\t').collect();
        let [phase, path, sha] = fields.as_slice() else {
            return Err("delta catalog row".into());
        };
        let phase = match *phase {
            "PARENT" if parent_required && !seen_new => Phase::Parent,
            "NEW" if !research => {
                seen_new = true;
                Phase::New
            }
            "RESEARCH" if research => {
                seen_new = true;
                Phase::Research
            }
            _ => return Err("delta phase order".into()),
        };
        let path = resolved(root, path)?;
        let digest = pin(sha)?;
        if !paths.insert(path.clone()) || !digests.insert(digest) || entries.len() >= MAX_DELTAS {
            return Err("duplicate or oversized delta catalog".into());
        }
        entries.push(Entry {
            phase,
            path,
            digest,
        });
    }
    if !seen_new || (parent_required && entries.first().is_none_or(|e| e.phase != Phase::Parent)) {
        return Err("missing parent or new sufficient statistics".into());
    }
    Ok(entries)
}
fn roster(root: &Path, catalog: &Path, pin_expected: Digest, language: &str) -> Result<Vec<Entry>> {
    roster_scope(root, catalog, pin_expected, language, true, false)
}

/// Separate language residual, built only from independently pinned NEW data.
/// Never attempts to infer or replace the parent's sufficient statistics.
pub(super) fn residual_bank(
    root: &Path,
    catalog: &Path,
    pin_expected: Digest,
    language: &str,
) -> Result<Vec<u8>> {
    let rows = roster_scope(root, catalog, pin_expected, language, false, false)?;
    let mut a = Accumulator::new()?;
    for row in &rows {
        a.add(row)?;
    }
    a.bank()
}

/// Explicit research-only data; history overlap not qualified, separate catalog.
pub(super) fn research_residual_bank(
    root: &Path,
    catalog: &Path,
    pin_expected: Digest,
    language: &str,
) -> Result<Vec<u8>> {
    let rows = roster_scope(root, catalog, pin_expected, language, false, true)?;
    let mut a = Accumulator::new()?;
    for row in &rows {
        a.add(row)?;
    }
    a.bank()
}

struct Accumulator {
    totals: [u64; 4],
    weights: Vec<i64>,
}
impl Accumulator {
    fn new() -> Result<Self> {
        let mut weights = Vec::new();
        weights.try_reserve_exact(SIZE)?;
        weights.resize(SIZE, 0);
        Ok(Self {
            totals: [0; 4],
            weights,
        })
    }
    fn add(&mut self, entry: &Entry) -> Result<()> {
        let data = read(&entry.path, DELTA_BYTES)?;
        if data.len() != DELTA_BYTES
            || &data[..8] != entry.phase.magic()
            || Digest::of(&data) != entry.digest
        {
            return Err("delta size, type or digest mismatch".into());
        }
        let mut totals = [0u64; 4];
        for (dst, b) in totals.iter_mut().zip(data[8..40].chunks_exact(8)) {
            *dst = u64::from_le_bytes(b.try_into()?);
        }
        if totals[0] == 0
            || totals[1] > 2_100_000_000
            || totals[0].checked_mul(3).is_none_or(|n| n > totals[1])
            || totals[3] > totals[2]
            || totals[2] > totals[1]
        {
            return Err("delta impossible counters".into());
        }
        let mut byte_events = 0i64;
        let mut vector_abs = 0u64;
        for (i, (dst, b)) in self
            .weights
            .iter_mut()
            .zip(data[40..].chunks_exact(4))
            .enumerate()
        {
            let x = i32::from_le_bytes(b.try_into()?);
            if i < TRI {
                if x < 0 {
                    return Err("negative trigram delta".into());
                }
                byte_events = byte_events
                    .checked_add(i64::from(x))
                    .ok_or("trigram count overflow")?;
            } else {
                vector_abs = vector_abs
                    .checked_add(u64::from(x.unsigned_abs()))
                    .ok_or("vector count overflow")?;
            }
            *dst = dst
                .checked_add(i64::from(x))
                .ok_or("delta accumulator overflow")?;
        }
        if i128::from(byte_events) != i128::from(totals[1]) - 2 * i128::from(totals[0])
            || totals[3].checked_mul(12).is_none_or(|x| vector_abs > x)
        {
            return Err("inconsistent delta events".into());
        }
        for (dst, x) in self.totals.iter_mut().zip(totals) {
            *dst = dst.checked_add(x).ok_or("delta counter overflow")?;
        }
        Ok(())
    }
    fn bank(&self) -> Result<Vec<u8>> {
        let mut b = Vec::new();
        b.try_reserve_exact(BANK_BYTES)?;
        b.extend(BANK_MAGIC);
        for t in self.totals {
            b.extend(t.to_le_bytes());
        }
        // Exact algorithm from scripts/a10/pretrain.rs::reduce; no quantized inverse.
        for row in self.weights[..TRI].chunks_exact(256) {
            let denom = row.iter().sum::<i64>() as f64 + 256.;
            for &x in row {
                let loss = (denom / (x as f64 + 1.)).log2();
                b.push((loss * 8.).round().min(255.) as u8);
            }
        }
        for row in self.weights[TRI..].chunks_exact(DIM) {
            let norm = row
                .iter()
                .map(|&x| x.unsigned_abs() as f64)
                .sum::<f64>()
                .sqrt()
                .max(1.);
            for &x in row {
                let z = (x as f64).abs().sqrt() * (x.signum() as f64) / norm;
                b.push((z * 127.).round() as i8 as u8);
            }
        }
        Ok(b)
    }
}

/// The exact old-bank test binds the archived statistics to the actual packed
/// parent; independently pinned catalog order/source evidence is still required.
/// No claim of independent rights, GPU calculation, retention or promotion.
pub(super) fn continue_bank(
    parent: &[u8],
    root: &Path,
    catalog: &Path,
    catalog_pin: Digest,
    language: &str,
) -> Result<Vec<u8>> {
    if parent.len() != BANK_BYTES || !parent.starts_with(BANK_MAGIC) {
        return Err("incompatible parent language bank".into());
    }
    let entries = roster(root, catalog, catalog_pin, language)?;
    let mut a = Accumulator::new()?;
    let boundary = entries
        .iter()
        .position(|e| e.phase == Phase::New)
        .ok_or("missing NEW phase")?;
    for e in &entries[..boundary] {
        a.add(e)?;
    }
    if a.bank()?.as_slice() != parent {
        return Err("parent sufficient statistics do not reproduce the image bank".into());
    }
    for e in &entries[boundary..] {
        a.add(e)?;
    }
    a.bank()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::Write,
        time::{SystemTime, UNIX_EPOCH},
    };
    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let p = std::env::temp_dir().join(format!(
                "sml-a26-delta-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            fs::create_dir(&p).unwrap();
            Self(p)
        }
        fn delta(&self, name: &str, a: i32, b: i32) -> Digest {
            let p = self.0.join(name);
            let mut f = File::create_new(&p).unwrap();
            f.write_all(DELTA_MAGIC).unwrap();
            for v in [1u64, (a + b + 2) as u64, 0, 0] {
                f.write_all(&v.to_le_bytes()).unwrap();
            }
            for v in [a, b] {
                f.write_all(&v.to_le_bytes()).unwrap();
            }
            f.set_len(DELTA_BYTES as u64).unwrap();
            drop(f);
            Digest::of(&fs::read(p).unwrap())
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    #[test]
    fn catalog_refuses_unsafe_or_unordered_delta_paths() {
        let f = Fixture::new();
        let path = f.0.join("catalog");
        let one = "a".repeat(64);
        let two = "b".repeat(64);
        fs::write(f.0.join("one"), b"x").unwrap();
        fs::write(f.0.join("two"), b"y").unwrap();
        let cases = [
            format!("PARENT\tone\t{one}\nNEW\t../escape\t{two}\n"),
            format!("NEW\tone\t{one}\nPARENT\ttwo\t{two}\n"),
            format!("PARENT\tone\t{one}\nNEW\tone\t{two}\n"),
            format!("PARENT\tone\t{one}\nNEW\ttwo\t{one}\n"),
        ];
        for rows in cases {
            let b = format!("SML_A10_DELTA_CATALOG_V1\nFR\nphase\tpath\tsha256\n{rows}");
            fs::write(&path, &b).unwrap();
            assert!(roster(&f.0, &path, Digest::of(b.as_bytes()), "FR").is_err());
        }
    }
    #[test]
    fn residual_roster_allows_only_new_stats() {
        let f = Fixture::new();
        let path = f.0.join("catalog");
        fs::write(f.0.join("one"), b"x").unwrap();
        let p = "a".repeat(64);
        let good = format!("SML_A10_DELTA_CATALOG_V1\nFR\nphase\tpath\tsha256\nNEW\tone\t{p}\n");
        fs::write(&path, &good).unwrap();
        assert_eq!(
            roster_scope(&f.0, &path, Digest::of(good.as_bytes()), "FR", false, false)
                .unwrap()
                .len(),
            1
        );
        assert!(roster(&f.0, &path, Digest::of(good.as_bytes()), "FR").is_err());
        let bad = good.replace("NEW\t", "PARENT\t");
        fs::write(&path, &bad).unwrap();
        assert!(roster_scope(&f.0, &path, Digest::of(bad.as_bytes()), "FR", false, false).is_err());
    }

    #[test]
    fn research_catalog_cannot_be_used_as_admitted_new() {
        assert_eq!(Phase::Research.magic(), b"SML10R01");
        assert_ne!(Phase::Research.magic(), Phase::New.magic());
        assert_eq!(Phase::Parent.magic(), Phase::New.magic());
        let f = Fixture::new();
        let path = f.0.join("catalog");
        fs::write(f.0.join("one"), b"x").unwrap();
        let good = format!(
            "SML_A10_DELTA_RESEARCH_V1\nFR\nphase\tpath\tsha256\nRESEARCH\tone\t{}\n",
            "c".repeat(64)
        );
        fs::write(&path, &good).unwrap();
        let pin = Digest::of(good.as_bytes());
        assert!(roster_scope(&f.0, &path, pin, "FR", false, true).is_ok());
        assert!(roster_scope(&f.0, &path, pin, "FR", false, false).is_err());
        assert!(roster(&f.0, &path, pin, "FR").is_err());
        let admitted = good
            .replace("SML_A10_DELTA_RESEARCH_V1", "SML_A10_DELTA_CATALOG_V1")
            .replace("RESEARCH\t", "NEW\t");
        fs::write(&path, &admitted).unwrap();
        assert!(roster_scope(
            &f.0,
            &path,
            Digest::of(admitted.as_bytes()),
            "FR",
            false,
            true
        )
        .is_err());
    }
    #[test]
    #[ignore = "full native A10 bank allocation and sparse 128MiB delta fixture; dedicated qualification"]
    fn native_full_size_parent_rebuild_and_continuation_matches_reference_reducer() {
        let f = Fixture::new();
        let old = f.delta("old", 12, 13);
        let new = f.delta("new", 1, 0);
        let wrong = f.delta("wrong", 14, 11);
        let mut a = Accumulator::new().unwrap();
        a.add(&Entry {
            phase: Phase::Parent,
            path: f.0.join("old"),
            digest: old,
        })
        .unwrap();
        let bank = a.bank().unwrap();
        drop(a);
        // Independent, actual scripts/a10/pretrain.rs::reduce receipts for the same authored stats.
        assert_eq!(
            Digest::of(&bank).to_hex(),
            "69bec58a088bea4440b14bac0d3baab56490c26f066ec11127014d5a0540b594"
        );
        let p = f.0.join("catalog");
        let form = |base: &str, d: Digest| {
            format!("SML_A10_DELTA_CATALOG_V1\nFR\nphase\tpath\tsha256\nPARENT\t{base}\t{}\nNEW\tnew\t{}\n",d.to_hex(),new.to_hex())
        };
        let b = form("old", old);
        fs::write(&p, &b).unwrap();
        let successor = continue_bank(&bank, &f.0, &p, Digest::of(b.as_bytes()), "FR").unwrap();
        assert_eq!(
            Digest::of(&successor).to_hex(),
            "047bf54950c7910f2740e02a6ec182994c873bbcdfce94b96c1473006ed25360"
        );
        let b = form("wrong", wrong);
        fs::write(&p, &b).unwrap();
        assert!(continue_bank(&bank, &f.0, &p, Digest::of(b.as_bytes()), "FR").is_err());
        let b = form("old", old);
        fs::write(&p, &b).unwrap();
        assert!(continue_bank(&bank, &f.0, &p, Digest::of(b.as_bytes()), "EN").is_err());
    }
}

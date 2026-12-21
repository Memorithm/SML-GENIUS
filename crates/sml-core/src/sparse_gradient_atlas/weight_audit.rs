//! Read-only audit of a pair of sparse-gradient checkpoints produced by the
//! resident trainer.
//! A pin identifies a snapshot, not its genealogy; use the run receipt.
use super::{
    feature_sign, feature_slot, manifest_version, route, sigmoid, ByteFactorization, Result,
    SparseConfig, FEATURES, PAGE_PARAMETERS, SCALE, TOUCH_BYTES, VERSION, VERSION_MSB_TREE,
};
use crate::elastic_ngram_paged_sha::{parse_hex, sha256, Sha256};
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::Path;

const MAX_PAGES: u64 = 48_829;
const MASTER_BYTES: usize = PAGE_PARAMETERS * 4;
const MAX_MANIFEST_BYTES: u64 = 4096;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Probe {
    pub a: u8,
    pub b: u8,
    pub head: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Edge {
    pub slot: usize,
    pub parent_touched: bool,
    pub child_touched: bool,
    pub changed: bool,
    pub probability_changes_when_zeroed: bool,
}

#[derive(Debug, PartialEq)]
pub struct WeightAudit {
    pub parameters: u64,
    pub changed: u64,
    pub changed_pages: u64,
    pub new_touches: u64,
    pub previously_touched_changes: u64,
    pub probe_page: u64,
    pub probe_edges: [Edge; FEATURES],
}

fn open_regular(path: &Path, size: u64) -> Result<File> {
    let before = fs::symlink_metadata(path)?;
    if !before.is_file() || before.len() != size {
        return Err("wrong checkpoint file type or length".into());
    }
    let file = File::open(path)?;
    if !file.metadata()?.is_file() || file.metadata()?.len() != size {
        return Err("opened checkpoint file changed geometry".into());
    }
    Ok(file)
}

struct Snapshot {
    config: SparseConfig,
    factorization: ByteFactorization,
    decisions: u64,
    updates: u64,
    distinct: u64,
    master_pin: [u8; 32],
    touches_pin: [u8; 32],
    master: BufReader<File>,
    touches: BufReader<File>,
}

impl Snapshot {
    fn open(root: &Path, pin: [u8; 32]) -> Result<Self> {
        if !fs::symlink_metadata(root)?.is_dir() || root.canonicalize()? != root {
            return Err("checkpoint path must be a canonical absolute directory".into());
        }
        let manifest = root.join("snapshot.tsv");
        let length = fs::symlink_metadata(&manifest)?.len();
        if length == 0 || length > MAX_MANIFEST_BYTES {
            return Err("checkpoint manifest outside audit envelope".into());
        }
        let mut raw = Vec::new();
        open_regular(&manifest, length)?
            .take(MAX_MANIFEST_BYTES + 1)
            .read_to_end(&mut raw)?;
        if raw.len() as u64 != length || sha256(&raw) != pin {
            return Err("checkpoint manifest pin mismatch".into());
        }
        let fields: Vec<&str> = std::str::from_utf8(&raw)?
            .strip_suffix('\n')
            .ok_or("missing manifest terminator")?
            .split('\t')
            .collect();
        let [version, pages, cache, rate, decisions, updates, distinct, loads, master_pin, touches_pin] =
            fields.as_slice()
        else {
            return Err("wrong checkpoint schema".into());
        };
        let factorization = match *version {
            VERSION => ByteFactorization::IndependentBits,
            VERSION_MSB_TREE => ByteFactorization::MsbTree,
            _ => return Err("unknown checkpoint version".into()),
        };
        let config = SparseConfig {
            pages: pages.parse()?,
            max_cached_pages: cache.parse()?,
            learning_rate: f32::from_bits(rate.parse()?),
        }
        .validate()?;
        let decisions: u64 = decisions.parse()?;
        let updates: u64 = updates.parse()?;
        let distinct: u64 = distinct.parse()?;
        let loads: u64 = loads.parse()?;
        let master_pin = parse_hex(master_pin).ok_or("invalid master digest")?;
        let touches_pin = parse_hex(touches_pin).ok_or("invalid bitmap digest")?;
        if format!(
            "{}\t{}\t{}\t{}\t{decisions}\t{updates}\t{distinct}\t{loads}\t{}\t{}\n",
            manifest_version(factorization),
            config.pages,
            config.max_cached_pages,
            config.learning_rate.to_bits(),
            super::hex(&master_pin),
            super::hex(&touches_pin)
        )
        .as_bytes()
            != raw
            || config.pages > MAX_PAGES
            || decisions.checked_mul(FEATURES as u64) != Some(updates)
            || distinct > updates
            || distinct > config.total_parameters()
        {
            return Err("checkpoint violates resident audit envelope".into());
        }
        let master = open_regular(&root.join("master.f32"), config.train_master_bytes())?;
        let touches = open_regular(&root.join("touched.bit"), config.pages * TOUCH_BYTES as u64)?;
        Ok(Self {
            config,
            factorization,
            decisions,
            updates,
            distinct,
            master_pin,
            touches_pin,
            master: BufReader::with_capacity(65_536, master),
            touches: BufReader::with_capacity(65_536, touches),
        })
    }
}

fn weight(page: &[u8; MASTER_BYTES], slot: usize) -> f32 {
    f32::from_le_bytes(page[slot * 4..slot * 4 + 4].try_into().expect("fixed f32"))
}

fn touched(page: &[u8; TOUCH_BYTES], slot: usize) -> bool {
    page[slot / 8] & (1 << (slot % 8)) != 0
}

/// Scan all slots of the two frozen checkpoints; audit a single chosen output
/// head by independently zeroing each selected coefficient in the child score.
/// Individual coefficients and scores are deliberately absent from the receipt.
pub fn compare(
    parent_root: &Path,
    parent_pin: [u8; 32],
    child_root: &Path,
    child_pin: [u8; 32],
    probe: Probe,
) -> Result<WeightAudit> {
    let mut parent = Snapshot::open(parent_root, parent_pin)?;
    let mut child = Snapshot::open(child_root, child_pin)?;
    if parent.config != child.config
        || parent.factorization != child.factorization
        || !child.factorization.is_head(probe.head)
        || child.decisions < parent.decisions
        || child.updates < parent.updates
        || child.distinct < parent.distinct
    {
        return Err("incompatible checkpoint pair or output head".into());
    }
    let mut receipt = WeightAudit {
        parameters: child.config.total_parameters(),
        changed: 0,
        changed_pages: 0,
        new_touches: 0,
        previously_touched_changes: 0,
        probe_page: route(probe.a, probe.b, probe.head, child.config.pages),
        probe_edges: [Edge::default(); FEATURES],
    };
    let (mut p, mut c) = ([0; MASTER_BYTES], [0; MASTER_BYTES]);
    let (mut pt, mut ct) = ([0; TOUCH_BYTES], [0; TOUCH_BYTES]);
    let [mut ph, mut ch, mut pth, mut cth] = std::array::from_fn(|_| Sha256::default());
    let mut parent_distinct = 0u64;
    let mut child_distinct = 0u64;
    for page in 0..child.config.pages {
        parent.master.read_exact(&mut p)?;
        child.master.read_exact(&mut c)?;
        parent.touches.read_exact(&mut pt)?;
        child.touches.read_exact(&mut ct)?;
        ph.update(&p);
        ch.update(&c);
        pth.update(&pt);
        cth.update(&ct);
        let before = receipt.changed;
        for slot in 0..PAGE_PARAMETERS {
            let from = weight(&p, slot);
            let to = weight(&c, slot);
            let old = touched(&pt, slot);
            let new = touched(&ct, slot);
            // Compare numeric weights, treating +0 and -0 as the same value.
            let changed = from != to;
            if !(-4.0..=4.0).contains(&from)
                || !(-4.0..=4.0).contains(&to)
                || (old && !new)
                || (changed && !new)
            {
                return Err("inconsistent weight or touch history".into());
            }
            parent_distinct += u64::from(old);
            child_distinct += u64::from(new);
            receipt.changed += u64::from(changed);
            receipt.new_touches += u64::from(new && !old);
            receipt.previously_touched_changes += u64::from(changed && old);
        }
        receipt.changed_pages += u64::from(receipt.changed != before);
        if page == receipt.probe_page {
            let slots: [usize; FEATURES] =
                std::array::from_fn(|i| feature_slot(probe.a, probe.b, probe.head, i));
            let predict = |excluded: Option<usize>| {
                let score = (0..FEATURES).fold(0.0, |sum, i| {
                    let contribution =
                        f64::from(weight(&c, slots[i])) * feature_sign(probe.a, probe.b, i);
                    sum + if excluded == Some(i) {
                        0.0
                    } else {
                        contribution
                    }
                });
                sigmoid(score / SCALE)
            };
            let baseline = predict(None);
            receipt.probe_edges = std::array::from_fn(|i| {
                let slot = slots[i];
                Edge {
                    slot,
                    parent_touched: touched(&pt, slot),
                    child_touched: touched(&ct, slot),
                    changed: weight(&p, slot) != weight(&c, slot),
                    probability_changes_when_zeroed: predict(Some(i)) != baseline,
                }
            });
        }
    }
    if [
        &mut parent.master,
        &mut child.master,
        &mut parent.touches,
        &mut child.touches,
    ]
    .into_iter()
    .any(|file| !matches!(file.read(&mut [0]), Ok(0)))
        || ph.finish() != parent.master_pin
        || ch.finish() != child.master_pin
        || pth.finish() != parent.touches_pin
        || cth.finish() != child.touches_pin
        || parent_distinct != parent.distinct
        || child_distinct != child.distinct
        || receipt.previously_touched_changes + receipt.new_touches > child.updates - parent.updates
    {
        return Err("checkpoint changed, failed digest validation or contradicts counters".into());
    }
    Ok(receipt)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sparse_gradient_atlas::{SparseCounters, SparseGradientAtlas};
    use std::{
        path::PathBuf,
        sync::atomic::{AtomicU64, Ordering},
    };

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let root = std::env::temp_dir().canonicalize().unwrap().join(format!(
                "sml-weight-audit-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&root).unwrap();
            Self(root)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn config() -> SparseConfig {
        SparseConfig {
            pages: 8,
            max_cached_pages: 2,
            learning_rate: 0.1,
        }
    }

    fn pin(root: &Path) -> [u8; 32] {
        sha256(&fs::read(root.join("snapshot.tsv")).unwrap())
    }

    #[test]
    fn checks_all_slots_but_reports_only_a_bounded_route_for_both_factorizations() {
        for factorization in [
            ByteFactorization::IndependentBits,
            ByteFactorization::MsbTree,
        ] {
            let fixture = Fixture::new();
            let parent = fixture.0.join("parent");
            let child = fixture.0.join("child");
            let probe = Probe {
                a: 12,
                b: 55,
                head: 3,
            };
            let mut atlas =
                SparseGradientAtlas::create_with_factorization(&parent, config(), factorization)
                    .unwrap();
            atlas.checkpoint(&parent).unwrap();
            drop(atlas);
            let source = fs::read(parent.join("master.f32")).unwrap();
            let bitmap = fs::read(parent.join("touched.bit")).unwrap();
            let mut model = SparseGradientAtlas::create_from_resident_export(
                &child,
                config(),
                factorization,
                &source,
                &bitmap,
                SparseCounters::default(),
            )
            .unwrap();
            model.train_bit(probe.a, probe.b, probe.head, true).unwrap();
            model.checkpoint(&child).unwrap();
            let before = fs::read(child.join("master.f32")).unwrap();
            let got = compare(&parent, pin(&parent), &child, pin(&child), probe).unwrap();
            assert_eq!(got.parameters, 8_192);
            assert_eq!(
                (got.changed, got.changed_pages, got.new_touches),
                (17, 1, 17)
            );
            assert_eq!(got.previously_touched_changes, 0);
            let mut seen = std::collections::BTreeSet::new();
            let baseline = model
                .probability_on_page(got.probe_page, probe.a, probe.b, probe.head)
                .unwrap();
            // The independent oracle edits a copy and calls the normal score path.
            for (i, edge) in got.probe_edges.iter().enumerate() {
                assert!(seen.insert(edge.slot));
                assert!(edge.changed && edge.child_touched && !edge.parent_touched);
                let mut modified = before.clone();
                let offset = (got.probe_page as usize * PAGE_PARAMETERS + edge.slot) * 4;
                modified[offset..offset + 4].fill(0);
                let altered = fixture.0.join(format!("altered-{i}"));
                let mut model_altered = SparseGradientAtlas::create_from_resident_export(
                    &altered,
                    config(),
                    factorization,
                    &modified,
                    &fs::read(child.join("touched.bit")).unwrap(),
                    model.counters(),
                )
                .unwrap();
                let without = model_altered
                    .probability_on_page(got.probe_page, probe.a, probe.b, probe.head)
                    .unwrap();
                assert_eq!(edge.probability_changes_when_zeroed, without != baseline);
                assert!(edge.probability_changes_when_zeroed);
            }
            assert_eq!(before, fs::read(child.join("master.f32")).unwrap());
        }
    }

    #[test]
    fn rejects_wrong_pins_changed_bytes_and_invalid_heads() {
        let fixture = Fixture::new();
        let parent = fixture.0.join("p");
        let child = fixture.0.join("c");
        let mut a = SparseGradientAtlas::create(&parent, config()).unwrap();
        let mut b = SparseGradientAtlas::create(&child, config()).unwrap();
        a.checkpoint(&parent).unwrap();
        b.checkpoint(&child).unwrap();
        let base = Probe {
            a: 0,
            b: 0,
            head: 0,
        };
        assert!(compare(&parent, [0; 32], &child, pin(&child), base).is_err());
        let inv = Probe { head: 8, ..base };
        assert!(compare(&parent, pin(&parent), &child, pin(&child), inv).is_err());
        let pristine = compare(&parent, pin(&parent), &child, pin(&child), base).unwrap();
        assert_eq!(pristine.changed, 0);
        assert!(pristine
            .probe_edges
            .iter()
            .all(|e| !e.probability_changes_when_zeroed));
        let path = child.join("master.f32");
        let mut bytes = fs::read(&path).unwrap();
        bytes[3] = 128; // -0 is numerically equal but the exact content pin differs.
        fs::write(&path, bytes).unwrap();
        assert!(compare(&parent, pin(&parent), &child, pin(&child), base).is_err());
    }

    #[test]
    fn touched_does_not_imply_changed_or_effective() {
        let fixture = Fixture::new();
        let parent = fixture.0.join("p");
        let child = fixture.0.join("c");
        let mut atlas = SparseGradientAtlas::create(&parent, config()).unwrap();
        atlas.checkpoint(&parent).unwrap();
        let probe = Probe {
            a: 12,
            b: 55,
            head: 3,
        };
        let page = route(probe.a, probe.b, probe.head, config().pages) as usize;
        let slot = feature_slot(probe.a, probe.b, probe.head, 0);
        let mut bits = vec![0; config().pages as usize * TOUCH_BYTES];
        bits[page * TOUCH_BYTES + slot / 8] = 1 << (slot % 8);
        let master = fs::read(parent.join("master.f32")).unwrap();
        let counters = SparseCounters {
            supervised_bits: 1,
            parameter_updates: 17,
            distinct_updated_parameters: 1,
            ..SparseCounters::default()
        };
        drop(
            SparseGradientAtlas::create_from_resident_export(
                &child,
                config(),
                ByteFactorization::IndependentBits,
                &master,
                &bits,
                counters,
            )
            .unwrap(),
        );
        let got = compare(&parent, pin(&parent), &child, pin(&child), probe).unwrap();
        assert_eq!((got.changed, got.new_touches), (0, 1));
        assert!(got.probe_edges[0].child_touched);
        assert!(!got.probe_edges[0].probability_changes_when_zeroed);
        assert!(compare(&child, pin(&child), &parent, pin(&parent), probe).is_err());
    }
}

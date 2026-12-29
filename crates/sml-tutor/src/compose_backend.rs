//! Compositional learner path for ANF lessons (CSL-1), enabled by default.
//!
//! With [`AnfLearnerMode::Witness`] the engine behaves exactly as before:
//! dense GF(2) elimination over every monomial of the declared degree. With
//! [`AnfLearnerMode::Compose`] the same witness runs first and is kept when it
//! determines the function. On abstention, Witness first tries an exact GF(2)
//! fit over previously certified Compose features, then the compositional
//! portfolio discovers new shared circuits using the same admitted TRAIN rows.
//! Teacher, oracle, partitions, examiner and the 100 % rule are unchanged.

#[cfg(test)]
use crate::anf_lesson::evaluate;
use crate::hypothesis::{Hypothesis, CIRCUIT_MAGIC};
use sml_compose::bits::Col;
use std::collections::{BTreeSet, HashMap};
use std::sync::{Mutex, OnceLock};

use sml_compose::data::Dataset;
use sml_compose::learn::compose::exact_portfolio_with_factor_fallback;
use sml_compose::learn::{Budget, FitContext, Library, Model};
use sml_compose::net::{Id, Net};
use sml_compose::tasks;

use crate::anf_lesson::{monomials, random_task, AnfTask};

/// Which learner fits ANF lessons.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AnfLearnerMode {
    /// Dense GF(2) elimination only (the historical engine, kept as witness).
    Witness,
    /// Witness, certified structure transfer, then compositional discovery.
    #[default]
    Compose,
}

impl AnfLearnerMode {
    pub(crate) const fn model_version(self) -> &'static str {
        match self {
            Self::Witness => "sml-tutor-anf-gf2-v1",
            Self::Compose => "sml-tutor-anf-compose-v2",
        }
    }
}

/// Target family of an ANF lesson. `Dense` is the historical generator and
/// keeps the historical parameter encoding (and therefore lesson identity).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum AnfFamily {
    #[default]
    Dense,
    /// Product of `factors` parities of `width` inputs each.
    ProductOfParities { factors: u8, width: u8 },
    /// Inner product on `pairs` pairs XOR a parity of `width` other inputs.
    MaskedInnerProduct { pairs: u8, width: u8 },
    /// Majority of three parities of `width` inputs.
    MajorityOfParities { width: u8 },
}

impl AnfFamily {
    /// Extra identity bytes; empty for `Dense` so old digests are unchanged.
    pub(crate) fn encode(self) -> Vec<u8> {
        let (tag, a, b) = match self {
            Self::Dense => return Vec::new(),
            Self::ProductOfParities { factors, width } => (1u8, factors, width),
            Self::MaskedInnerProduct { pairs, width } => (2, pairs, width),
            Self::MajorityOfParities { width } => (3, width, 0),
        };
        let mut out = b"SML_TUTOR_ANF_FAMILY_V1".to_vec();
        out.extend_from_slice(&[tag, a, b]);
        out
    }

    /// Distinct inputs the family's generator consumes.
    #[must_use]
    pub fn needed_inputs(self) -> usize {
        match self {
            Self::Dense => 0,
            Self::ProductOfParities { factors, width } => usize::from(factors) * usize::from(width),
            Self::MaskedInnerProduct { pairs, width } => {
                2 * usize::from(pairs) + usize::from(width)
            }
            Self::MajorityOfParities { width } => 3 * usize::from(width),
        }
    }

    /// True when the family can be generated over `inputs` variables.
    #[must_use]
    pub fn fits(self, inputs: u8) -> bool {
        self.needed_inputs() <= usize::from(inputs)
    }

    fn oracle(self, inputs: u8, seed: u64) -> Option<tasks::Task> {
        if !self.fits(inputs) {
            return None;
        }
        Some(match self {
            Self::Dense => return None,
            Self::ProductOfParities { factors, width } => {
                tasks::product_of_parities(inputs, factors.into(), width.into(), seed)
            }
            Self::MaskedInnerProduct { pairs, width } => {
                tasks::masked_inner_product(inputs, pairs.into(), width.into(), seed)
            }
            Self::MajorityOfParities { width } => {
                tasks::majority_of_parities(inputs, width.into(), seed)
            }
        })
    }

    /// Exact ANF of the family's function over all `2^inputs` points
    /// (Möbius transform of the oracle's truth table) and its degree.
    #[must_use]
    pub fn anf(self, inputs: u8, seed: u64) -> Option<(u8, Vec<bool>)> {
        let task = self.oracle(inputs, seed)?;
        let size = 1usize << inputs;
        let mut coef: Vec<bool> = (0..size as u64).map(|x| task.label(x)).collect();
        for bit in 0..inputs {
            for c in 0..size {
                if c >> bit & 1 == 1 {
                    coef[c] ^= coef[c ^ (1 << bit)];
                }
            }
        }
        let degree = (0..size)
            .filter(|&c| coef[c])
            .map(|c| c.count_ones() as u8)
            .max()
            .unwrap_or(0);
        Some((degree, coef))
    }
}

/// The task of a lesson: the historical random ANF, or the family's exact
/// ANF re-indexed over `monomials(inputs, degree)` (memoized).
pub(crate) fn family_task(family: AnfFamily, inputs: u8, degree: u8, seed: u64) -> AnfTask {
    if family == AnfFamily::Dense {
        return random_task(inputs, degree, seed);
    }
    type Key = (AnfFamily, u8, u8, u64);
    static CACHE: OnceLock<Mutex<HashMap<Key, AnfTask>>> = OnceLock::new();
    let key = (family, inputs, degree, seed);
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(t) = cache.lock().ok().and_then(|c| c.get(&key).cloned()) {
        return t;
    }
    let monos = monomials(inputs, degree);
    let mut target = vec![0u64; monos.len().div_ceil(64)];
    if let Some((_, coef)) = family.anf(inputs, seed) {
        for (i, &m) in monos.iter().enumerate() {
            if coef[m as usize] {
                target[i / 64] |= 1u64 << (i % 64);
            }
        }
    }
    let task = AnfTask {
        inputs,
        max_degree: degree,
        target,
    };
    if let Ok(mut c) = cache.lock() {
        c.insert(key, task.clone());
    }
    task
}

/// Library of reusable sub-expressions from prerequisite checkpoints with the
/// same input width. Malformed or foreign checkpoints are ignored.
#[must_use]
pub fn prerequisite_library(inputs: u8, checkpoints: &[&[u8]]) -> Library {
    let models: Vec<Model> = checkpoints
        .iter()
        .filter_map(|b| Hypothesis::decode(b).ok())
        .filter(|h| h.inputs() == inputs)
        .map(|h| h.to_model())
        .collect();
    let refs: Vec<&Model> = models.iter().collect();
    Library::from_models(inputs, &refs, 32)
}

// Keep the admitted model/feature cap distinct from the scan budget. Skipped
// non-circuit, foreign, or oversized checkpoints need not consume a model slot.
const WITNESS_FEATURES: usize = 32;
const WITNESS_MAX_CIRCUIT_NODES: usize = 512;
const WITNESS_MAX_CHECKPOINT_BYTES: usize = 64 * 1024;
const WITNESS_MAX_INSPECTED: usize = 4 * WITNESS_FEATURES;
// Preserve the previous worst-case total bytes handed to the decoder.
const WITNESS_MAX_DECODE_BYTES: usize = WITNESS_FEATURES * WITNESS_MAX_CHECKPOINT_BYTES;

fn witness_models(inputs: u8, checkpoints: &[&[u8]]) -> Vec<Model> {
    let mut models = Vec::new();
    let mut decode_bytes = 0usize;
    for b in checkpoints.iter().take(WITNESS_MAX_INSPECTED) {
        if models.len() == WITNESS_FEATURES {
            break;
        }
        // The serialized circuit layout is magic, input width, little-endian
        // node count, root, then nodes. The cheap prefix check is only a
        // rejection filter; the full decoder remains authoritative.
        if b.len() > WITNESS_MAX_CHECKPOINT_BYTES
            || !b.starts_with(CIRCUIT_MAGIC)
            || b.get(8) != Some(&inputs)
        {
            continue;
        }
        let Some(count) = b.get(9..13) else {
            continue;
        };
        let count = u32::from_le_bytes(count.try_into().expect("four-byte count"));
        if count as usize > WITNESS_MAX_CIRCUIT_NODES {
            continue;
        }
        if b.len() > WITNESS_MAX_DECODE_BYTES - decode_bytes {
            // A later smaller admissible candidate may still fit.
            continue;
        }
        decode_bytes += b.len();
        if let Ok(Hypothesis::Circuit { net, root }) = Hypothesis::decode(b) {
            if net.inputs() == inputs && net.len() <= WITNESS_MAX_CIRCUIT_NODES {
                models.push(Model::new("certified-compose", &net, root));
            }
        }
    }
    models
}

/// Learn the selected affine readout through the unified wide ANF solver.
/// Each input column is an already computed raw or certified Compose feature
/// on FIT only. The first column is the intercept; it is a constant monomial,
/// never a fake input. Extract coefficients from the native gate at zero and
/// each unit vector (valid because this declared basis is affine). The caller
/// independently checks the historical GF(2) witness, holdout and full TRAIN.
fn native_joint_affine(
    columns: &[&Col],
    target: &Col,
) -> Option<(Vec<bool>, sml_core::anf_wide_joint_learn::JointReceipt)> {
    use sml_core::{
        anf_local_incremental::{LaneBlock, LaneData},
        anf_wide_joint_learn::{fit_joint_wide_anf, JointLimits},
        anf_wide_sparse::{construction_bound, WideAnfLimits},
    };
    use std::mem::size_of;

    let p = columns.len();
    let k = p.checked_sub(1)?;
    let rows = target.len();
    if k == 0
        || k > usize::from(crate::anf_lesson::MAX_INPUTS) + WITNESS_FEATURES
        || rows == 0
        || rows > 1usize << crate::anf_lesson::MAX_INPUTS
        || rows < p + 6
        || columns.iter().any(|c| c.len() != rows)
        || columns[0].count_ones() != rows
    {
        return None;
    }
    let blocks = rows.div_ceil(64);
    let wiring: Vec<usize> = (0..k).collect();
    let declared: Vec<Vec<usize>> = std::iter::once(vec![])
        .chain((0..k).map(|i| vec![i]))
        .collect();
    let train = LaneData {
        input_bits: k,
        target_bits: 1,
        blocks: (0..blocks)
            .map(|b| {
                let lanes = (rows - 64 * b).min(64);
                LaneBlock {
                    steps: 1,
                    inputs: columns[1..].iter().map(|c| c.words()[b]).collect(),
                    targets: vec![target.words()[b]],
                    valid: if lanes == 64 {
                        u64::MAX
                    } else {
                        (1u64 << lanes) - 1
                    },
                }
            })
            .collect(),
    };
    // These limits are derived from the admitted FIT shape, not independent
    // tunable confidence thresholds. Keep the existing feature and row caps.
    let gate = WideAnfLimits::new(k, p, k, k.div_ceil(64) * p, k);
    let words = (p + 1).div_ceil(64);
    let base = [
        (p * words, 8),
        (words, 8),
        (words, 8),
        (p, 8),
        (p, 1),
        (p, size_of::<usize>()),
        (k, size_of::<usize>()),
        (k, size_of::<usize>()),
        (p, size_of::<Vec<usize>>()),
        (k, size_of::<usize>()),
    ]
    .iter()
    .map(|(count, width)| count * width)
    .sum::<usize>();
    // The constructor may select either dense or sparse storage depending on
    // how many coefficients are active. Bound both before asking it to fit.
    let mut max_workspace = base;
    let mut max_export_steps = 0usize;
    for terms in 0..=p {
        let c = construction_bound(k, terms, k.min(terms), gate).ok()?;
        max_workspace = max_workspace
            .max(base + c.temporary_bytes + size_of::<u64>() * c.evaluation_scratch_words);
        max_export_steps = max_export_steps.max((c.evaluation_scratch_words + terms) * blocks);
    }
    let fitted = fit_joint_wide_anf(
        &train,
        &wiring,
        &declared,
        JointLimits {
            max_rows: rows as u64,
            max_feature_refs: k,
            max_workspace_bytes: max_workspace,
            max_feature_ands: (k * blocks) as u64,
            max_row_scans: (2 * rows * p) as u64,
            max_word_xors: (rows * p * words) as u64,
            max_backsolve_words: (p * words) as u64,
            max_export_steps: max_export_steps as u64,
            gate,
        },
    )
    .ok()?;
    let receipt = fitted.receipt;
    if receipt.rank != p
        || receipt.columns != p
        || receipt.rows != rows as u64
        || fitted.gate.input_positions() != wiring
    {
        return None;
    }
    let mut point = vec![false; k];
    let bias = fitted.gate.evaluate_scalar(&point).ok()?;
    let mut coefficients = vec![bias];
    for i in 0..k {
        point[i] = true;
        coefficients.push(fitted.gate.evaluate_scalar(&point).ok()? ^ bias);
        point[i] = false;
    }
    if coefficients.iter().filter(|&&c| c).count() != receipt.active_terms {
        return None;
    }
    Some((coefficients, receipt))
}

/// Witness learns a new XOR of raw variables and nonlinear features from
/// previously certified circuit checkpoints. Only admitted TRAIN labels are
/// used, never a teacher circuit's predictions as labels. The caller must pass
/// prerequisites from the certified store, and the normal examiner decides
/// whether the new hypothesis can be published.
pub(crate) fn witness_from_compose(
    inputs: u8,
    examples: &[(u32, bool)],
    checkpoints: &[&[u8]],
) -> Option<Hypothesis> {
    witness_from_compose_candidate(inputs, examples, checkpoints, false)
}

// Experimental, default OFF: FIT-only residual lookup for a pair of certified
// primitives. This changes neither the independent examiner nor admission.
fn witness_from_compose_candidate(
    inputs: u8,
    examples: &[(u32, bool)],
    checkpoints: &[&[u8]],
    allow_pairs: bool,
) -> Option<Hypothesis> {
    if !(1..=crate::anf_lesson::MAX_INPUTS).contains(&inputs)
        || examples.len() > (1usize << inputs)
        || examples.len() < 12
        || examples.iter().any(|&(x, _)| x >= (1u32 << inputs))
        || examples
            .iter()
            .map(|&(x, _)| x)
            .collect::<BTreeSet<_>>()
            .len()
            != examples.len()
    {
        return None;
    }
    let models = witness_models(inputs, checkpoints);
    if models.is_empty() {
        return None;
    }
    let refs: Vec<_> = models.iter().collect();
    let mut lib = Library::from_models(inputs, &refs, WITNESS_FEATURES);
    let data = Dataset::new(
        inputs,
        examples.iter().map(|&(x, _)| u64::from(x)).collect(),
        &examples.iter().map(|&(_, y)| y).collect::<Vec<_>>(),
    );
    let (fit, hold) = data.split_every(5);
    // Pick a deterministic independent column basis using FIT inputs only,
    // with an explicit intercept and the raw affine features first. The
    // reduced basis is then frozen before the holdout is scored.
    let mut ids = vec![Net::ONE];
    ids.extend((0..inputs).map(|i| lib.net.var(i)));
    let raw = ids.len();
    ids.extend(lib.features.iter().copied());
    let columns = lib.net.eval_cols(&ids, fit.vars());
    let mut basis: Vec<(usize, Col)> = Vec::new();
    let mut chosen = Vec::new();
    for (i, col) in columns.iter().enumerate() {
        let mut v = col.clone();
        for (pivot, b) in &basis {
            if v.get(*pivot) {
                v = v.xor(b);
            }
        }
        let pivot = v.iter_ones().next();
        if let Some(pivot) = pivot {
            basis.push((pivot, v.clone()));
            chosen.push(i);
        } else if i < raw {
            return None;
        }
    }
    if chosen.len() == raw || fit.len() < raw + 7 || hold.is_empty() {
        return None;
    }
    if fit.len() < chosen.len() + 6 {
        // The entire nonlinear library exceeds the fit margin. Try the
        // smallest possible genuinely nonlinear feature set, in stable
        // library order, using only FIT. At most the existing feature quota
        // of single-feature solves; HOLD is accessible only after selection.
        // If no minimal candidate fits, abstain rather than weaken margins.
        let mut selected = None;
        for i in raw..ids.len() {
            let trial: Vec<usize> = (0..raw).chain(std::iter::once(i)).collect();
            let cols: Vec<&Col> = trial.iter().map(|&j| &columns[j]).collect();
            let solve = sml_compose::gf2::solve(&cols, fit.y(), &Col::ones(fit.len()));
            if solve.consistent && solve.rank == trial.len() && solve.coeffs.last() == Some(&true) {
                selected = Some(trial);
                break;
            }
        }
        if selected.is_none() && allow_pairs && fit.len() >= raw + 8 {
            // Quotient by the full-rank raw affine basis. A pair fits iff
            // their residual XOR is the target residual. Nonzero distinct
            // residuals guarantee independence modulo the raw columns.
            let reduce = |col: &Col| {
                let mut v = col.clone();
                for (pivot, b) in basis.iter().take(raw) {
                    if v.get(*pivot) {
                        v = v.xor(b);
                    }
                }
                v
            };
            let target = reduce(fit.y());
            let mut seen: HashMap<Col, usize> = HashMap::new();
            if target.count_ones() != 0 {
                for (j, column) in columns.iter().enumerate().skip(raw) {
                    let residual = reduce(column);
                    if residual.count_ones() == 0 {
                        continue;
                    }
                    if let Some(&i) = seen.get(&residual.xor(&target)) {
                        selected = Some((0..raw).chain([i, j]).collect());
                        break;
                    }
                    seen.entry(residual).or_insert(j);
                }
            }
        }
        chosen = selected?;
    }
    let features: Vec<&Col> = chosen.iter().map(|&i| &columns[i]).collect();
    let (native_coeffs, _receipt) = native_joint_affine(&features, fit.y())?;
    // The old exact witness remains an independent control of the unique
    // full-rank solution. Never silently substitute its coefficients.
    let solution = sml_compose::gf2::solve(&features, fit.y(), &Col::ones(fit.len()));
    if !solution.consistent || solution.rank != chosen.len() || solution.coeffs != native_coeffs {
        return None;
    }
    if !chosen
        .iter()
        .zip(&native_coeffs)
        .any(|(&i, &c)| i >= raw && c)
    {
        return None;
    }
    let selected: Vec<Id> = chosen
        .iter()
        .zip(&native_coeffs)
        .filter_map(|(&i, &c)| c.then_some(ids[i]))
        .collect();
    let root = lib.net.xor_many(&selected);
    let model = Model::new("witness-transfer", &lib.net, root);
    if model.net.len() > WITNESS_MAX_CIRCUIT_NODES
        || model.accuracy(&hold) != 1.0
        || model.accuracy(&data) != 1.0
    {
        return None;
    }
    Some(Hypothesis::Circuit {
        net: model.net,
        root: model.root,
    })
}

/// Compositional fit of admitted, oracle-verified TRAIN rows. Returns `None`
/// (abstention) unless a model reproduces every TRAIN row and wins the
/// TRAIN-only holdout choice with 100 % accuracy.
#[must_use]
pub fn compose_learn(
    inputs: u8,
    examples: &[(u32, bool)],
    library: Library,
) -> Option<(String, Hypothesis)> {
    let xs: Vec<u64> = examples.iter().map(|&(x, _)| u64::from(x)).collect();
    let ys: Vec<bool> = examples.iter().map(|&(_, y)| y).collect();
    let data = Dataset::new(inputs, xs, &ys);
    let ctx = FitContext {
        library,
        ..FitContext::exact(inputs)
    };
    let model = exact_portfolio_with_factor_fallback(&data, &ctx, &Budget::default(), 5)?;
    Some((
        model.learner.clone(),
        Hypothesis::Circuit {
            net: model.net,
            root: model.root,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn family_anf_matches_direct_oracle_and_dense_identity_is_unchanged() {
        assert!(AnfFamily::Dense.encode().is_empty());
        let fam = AnfFamily::ProductOfParities {
            factors: 3,
            width: 3,
        };
        let (degree, _) = fam.anf(10, 7).unwrap();
        assert_eq!(degree, 3);
        let task = family_task(fam, 10, degree, 7);
        let oracle = fam.oracle(10, 7).unwrap();
        let monos = monomials(10, degree);
        for x in 0..1024u32 {
            assert_eq!(
                evaluate(&monos, &task.target, x),
                oracle.label(u64::from(x))
            );
        }
    }

    #[test]
    fn oversized_families_are_refused_instead_of_hanging() {
        let fam = AnfFamily::ProductOfParities {
            factors: 3,
            width: 3,
        };
        assert!(!fam.fits(8));
        assert!(fam.anf(8, 1).is_none());
    }

    #[test]
    fn hypotheses_roundtrip_and_feed_a_library() {
        let mut net = Net::new(6);
        let a = net.affine(0b11);
        let b = net.affine(0b1100);
        let root = net.and(a, b);
        let h = Hypothesis::Circuit { net, root };
        let bytes = h.encode();
        let back = Hypothesis::decode(&bytes).unwrap();
        let task = family_task(AnfFamily::Dense, 6, 2, 1);
        assert_eq!(h.exam(&task, &[1, 2, 3]), back.exam(&task, &[1, 2, 3]));
        let anf = Hypothesis::Anf {
            inputs: 6,
            degree: 2,
            coeffs: task.target.clone(),
        };
        let all: Vec<u32> = (0..64).collect();
        assert_eq!(anf.exam(&task, &all), (64, 64));
        let m = anf.to_model();
        assert!(all
            .iter()
            .all(|&x| m.eval(u64::from(x)) == evaluate(&monomials(6, 2), &task.target, x)));
        let lib = prerequisite_library(6, &[&bytes, &anf.encode(), b"junk"]);
        assert!(lib.features.len() >= 2);
        assert!(Hypothesis::decode(b"junk").is_err());
    }

    #[test]
    fn witness_relearns_with_certified_composed_feature_without_teacher_labels() {
        let mut net = Net::new(8);
        let a = net.affine(0b0000_0011);
        let b = net.affine(0b0000_1100);
        let c = net.affine(0b0011_0000);
        let root = net.and_many(&[a, b, c]);
        let parent = Hypothesis::Circuit { net, root }.encode();
        let oracle = |x: u32| {
            let odd = |m| (x & m as u32).count_ones() == 1;
            (odd(3) && odd(12) && odd(48)) ^ (x & 128 != 0)
        };
        // 64 distinct TRAIN cases, remaining 192 independent cases, with
        // varying x7 rather than a fixed prefix.
        let train: Vec<_> = (0..64u32)
            .map(|i| (i * 73 + 19) % 256)
            .map(|x| (x, oracle(x)))
            .collect();
        assert!(matches!(
            crate::anf_lesson::learn(8, 3, &train),
            crate::anf_lesson::LearnOutcome::Underdetermined { .. }
        ));
        assert!(witness_from_compose(8, &train, &[]).is_none());
        let h = witness_from_compose(8, &train, &[&parent]).expect("transferred structure");
        let model = h.to_model();
        for x in 0..256u32 {
            assert_eq!(model.eval(u64::from(x)), oracle(x));
        }
        // A mixture of malformed/foreign entries formerly exhausted the
        // first-32 position cap. The exact same certified circuit must now
        // transfer without changing any TRAIN or independent oracle label.
        let foreign = Hypothesis::Circuit {
            net: Net::new(7),
            root: Net::ONE,
        }
        .encode();
        let mut late = Vec::<&[u8]>::new();
        for _ in 0..16 {
            late.extend([b"junk".as_slice(), foreign.as_slice()]);
        }
        late.push(&parent);
        let late_model = witness_from_compose(8, &train, &late)
            .expect("valid circuit after 32 ineligible entries")
            .to_model();
        for x in 0..256u32 {
            assert_eq!(late_model.eval(u64::from(x)), oracle(x));
        }
        let mut bad = train.clone();
        bad[0].1 ^= true;
        assert!(witness_from_compose(8, &bad, &[&parent]).is_none());
        assert!(witness_from_compose(8, &train[..8], &[&parent]).is_none());
        assert!(witness_from_compose(7, &train, &[&parent]).is_none());
    }

    #[test]
    fn witness_model_selection_has_independent_scan_and_decode_budgets() {
        let mut net = Net::new(8);
        let a = net.var(0);
        let b = net.var(1);
        let root = net.and(a, b);
        let valid = Hypothesis::Circuit { net, root }.encode();

        let truncated = &valid[..17];
        assert!(Hypothesis::decode(truncated).is_err());
        let mut after_malformed = vec![truncated; WITNESS_FEATURES];
        after_malformed.push(&valid);
        assert_eq!(witness_models(8, &after_malformed).len(), 1);

        // Malformed circuit passing cheap prefix checks; charged before
        // decoding, even though its trailing bytes will be rejected.
        let mut padded = valid.clone();
        padded.resize(WITNESS_MAX_CHECKPOINT_BYTES, 0);
        assert!(Hypothesis::decode(&padded).is_err());
        let mut before_decode_cap = vec![padded.as_slice(); WITNESS_FEATURES - 1];
        before_decode_cap.push(&valid);
        assert_eq!(witness_models(8, &before_decode_cap).len(), 1);
        let mut at_decode_cap = vec![padded.as_slice(); WITNESS_FEATURES];
        at_decode_cap.push(&valid);
        assert!(witness_models(8, &at_decode_cap).is_empty());

        // These are rejected without decoding and do not consume its byte
        // allowance. They do consume the explicit metadata scan allowance.
        let oversized = vec![0; WITNESS_MAX_CHECKPOINT_BYTES + 1];
        let mut node_overflow = valid.clone();
        node_overflow[9..13]
            .copy_from_slice(&((WITNESS_MAX_CIRCUIT_NODES + 1) as u32).to_le_bytes());
        let mut before_scan_cap = vec![oversized.as_slice(); WITNESS_MAX_INSPECTED - 2];
        before_scan_cap.extend([node_overflow.as_slice(), valid.as_slice()]);
        assert_eq!(witness_models(8, &before_scan_cap).len(), 1);
        let mut past_scan_cap = vec![oversized.as_slice(); WITNESS_MAX_INSPECTED];
        past_scan_cap.push(&valid);
        assert!(witness_models(8, &past_scan_cap).is_empty());

        let repeated = vec![valid.as_slice(); WITNESS_FEATURES + 1];
        assert_eq!(witness_models(8, &repeated).len(), WITNESS_FEATURES);
    }
    /// Diagnose the FIT-margin sensitivity to an unrelated certified feature.
    /// This records admission, not a required pattern of refusal: future
    /// selectors may improve coverage but must keep every admitted circuit
    /// correct on the complete independently evaluated Boolean domain.
    #[test]
    fn witness_margin_nuisance_diagnostic() {
        let circuit = |a, b| {
            let mut net = Net::new(12);
            let x = net.var(a);
            let y = net.var(b);
            let root = net.and(x, y);
            Hypothesis::Circuit { net, root }.encode()
        };
        let relevant = circuit(0, 1);
        let nuisance = circuit(2, 3);
        let oracle = |x: u32| ((x & 3) == 3) ^ (x & 2048 != 0);
        let mut admitted = [0usize; 4];
        let joint_oracle = |x: u32| oracle(x) ^ ((x & 12) == 12);
        let mut joint_admitted = [0usize; 4];
        for seed in 1..=64u32 {
            let mut state = seed.wrapping_mul(87654321).wrapping_add(1);
            let mut seen = BTreeSet::new();
            let mut train = Vec::new();
            while train.len() < 26 {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                let x = state & 4095;
                if seen.insert(x) {
                    train.push((x, oracle(x)));
                }
            }
            let joint_train: Vec<_> = train.iter().map(|&(x, _)| (x, joint_oracle(x))).collect();
            for (i, (n, parents)) in [
                (24, vec![relevant.as_slice()]),
                (24, vec![relevant.as_slice(), nuisance.as_slice()]),
                (26, vec![relevant.as_slice()]),
                (26, vec![relevant.as_slice(), nuisance.as_slice()]),
            ]
            .into_iter()
            .enumerate()
            {
                if let Some(h) = witness_from_compose(12, &train[..n], &parents) {
                    admitted[i] += 1;
                    let model = h.to_model();
                    assert!((0..4096u32).all(|x| model.eval(u64::from(x)) == oracle(x)));
                }
                if let Some(h) = witness_from_compose(12, &joint_train[..n], &parents) {
                    joint_admitted[i] += 1;
                    let model = h.to_model();
                    assert!((0..4096u32).all(|x| model.eval(u64::from(x)) == joint_oracle(x)));
                }
            }
        }
        assert!(admitted[0] > 0 && admitted[2] > 0);
        // An irrelevant certified input must not lower coverage in this
        // counterbalanced diagnostic. Exactness remains checked above.
        assert!(admitted[1] >= admitted[0] && admitted[3] >= admitted[2]);
        // The extra feature is indispensable in the joint variant. One
        // feature and an insufficient-margin two-feature fit are not
        // promoted by the new search; the adequately supported pair works.
        assert_eq!(&joint_admitted[..3], &[0, 0, 0]);
        assert!(joint_admitted[3] > 0);
        println!("WITNESS_JOINT admitted={joint_admitted:?}/64");
        for ((n, k), count) in [(24, 1), (24, 2), (26, 1), (26, 2)]
            .into_iter()
            .zip(admitted)
        {
            println!("WITNESS_NUISANCE train={n} prerequisites={k} admitted={count}/64");
        }
    }

    #[test]
    fn native_joint_affine_keeps_exact_lane_bound_and_rank() {
        let n = 65;
        let intercept = Col::ones(n);
        let x = Col::from_fn(n, |r| r & 1 != 0);
        let y = Col::from_fn(n, |r| r & 2 != 0);
        let z = Col::from_fn(n, |r| r & 4 != 0);
        let target = Col::from_fn(n, |r| true ^ x.get(r) ^ z.get(r));
        let columns = [&intercept, &x, &y, &z];
        let (coefficients, receipt) = native_joint_affine(&columns, &target).unwrap();
        assert_eq!(coefficients, vec![true, true, false, true]);
        assert_eq!(receipt.rows, 65);
        assert_eq!(receipt.columns, 4);
        assert_eq!(receipt.rank, 4);
        assert_eq!(receipt.active_terms, 3);
        assert_eq!(receipt.feature_ands, 6);
        let legacy = sml_compose::gf2::solve(&columns, &target, &Col::ones(n));
        assert_eq!(coefficients, legacy.coeffs);

        // A duplicated column is underdetermined even with many rows.
        assert!(native_joint_affine(&[&intercept, &x, &x], &target).is_none());
        // Row 64 repeats the feature vector at row zero: its contradictory
        // label must be visible (not silently lost after the first lane word).
        let mut bad = target.clone();
        bad.set(64, !target.get(64));
        assert!(native_joint_affine(&columns, &bad).is_none());
        assert!(native_joint_affine(&[&x, &y, &z], &target).is_none());
        let tiny = Col::ones(5);
        assert!(native_joint_affine(&[&tiny, &tiny], &tiny).is_none());
    }

    #[test]
    fn native_joint_affine_uses_all_admitted_certified_dimensions() {
        let k = usize::from(crate::anf_lesson::MAX_INPUTS) + WITNESS_FEATURES;
        let rows = 128;
        let mut basis = vec![Col::ones(rows)];
        basis.extend((0..k).map(|i| Col::from_fn(rows, |r| r == i + 1)));
        let coefficients: Vec<bool> = (0..=k).map(|i| i % 3 == 0).collect();
        let target = Col::from_fn(rows, |r| {
            basis
                .iter()
                .zip(&coefficients)
                .fold(false, |v, (c, a)| v ^ (c.get(r) && *a))
        });
        let columns: Vec<_> = basis.iter().collect();
        let (native, receipt) = native_joint_affine(&columns, &target).unwrap();
        assert_eq!(native, coefficients);
        assert_eq!(receipt.rank, k + 1);
        assert_eq!(receipt.columns, 45);
        assert_eq!(receipt.rows, 128);
        assert_eq!(
            receipt.active_terms,
            coefficients.iter().filter(|&&c| c).count()
        );
    }
}

#[cfg(test)]
mod iris_compose_audit {
    use super::*;
    fn parent(a: u8, b: u8) -> Vec<u8> {
        let mut net = Net::new(5);
        let left = net.var(a);
        let right = net.var(b);
        let root = net.and(left, right);
        Hypothesis::Circuit { net, root }.encode()
    }
    #[test]
    fn added_independent_feature_can_hide_exact_pair_in_reference_path() {
        let a = parent(0, 1);
        let b = parent(2, 3);
        let noise = parent(0, 4);
        let oracle = |x: u32| ((x & 3) == 3) ^ ((x & 12) == 12);
        let xs = [0, 1, 2, 4, 5, 8, 16, 3, 12, 6, 17, 7, 9, 10, 11, 13, 14];
        let train: Vec<_> = xs.into_iter().map(|x| (x, oracle(x))).collect();
        let original = witness_from_compose(5, &train, &[&a, &b])
            .expect("original pair")
            .to_model();
        assert!((0..32).all(|x| original.eval(u64::from(x)) == oracle(x)));
        let enriched = witness_from_compose(5, &train, &[&a, &b, &noise]);
        assert!(
            enriched.is_none(),
            "reference pair loss absent; reassess hypothesis"
        );
        for order in [[&a, &b, &noise], [&noise, &a, &b], [&b, &noise, &a]] {
            let checkpoints: Vec<&[u8]> = order.into_iter().map(Vec::as_slice).collect();
            let recovered = witness_from_compose_candidate(5, &train, &checkpoints, true)
                .expect("residual pair recovery")
                .to_model();
            assert!((0..32).all(|x| recovered.eval(u64::from(x)) == oracle(x)));
        }
    }
}

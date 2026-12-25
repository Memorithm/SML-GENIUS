//! Compositional learner path for ANF lessons (CSL-1), enabled by default.
//!
//! With [`AnfLearnerMode::Witness`] the engine behaves exactly as before:
//! dense GF(2) elimination over every monomial of the declared degree. With
//! [`AnfLearnerMode::Compose`] the same witness runs first and is kept when it
//! determines the function. On abstention, Witness first tries an exact GF(2)
//! fit over previously certified Compose features, then the compositional
//! portfolio discovers new shared circuits using the same admitted TRAIN rows.
//! Teacher, oracle, partitions, examiner and the 100 % rule are unchanged.

use sml_compose::bits::Col;
use std::collections::{BTreeSet, HashMap};
use std::sync::{Mutex, OnceLock};

use sml_compose::data::Dataset;
use sml_compose::learn::compose::Compose;
use sml_compose::learn::flat::SparseAnf;
use sml_compose::learn::{portfolio, Budget, FitContext, Library, Model, StructureLearner};
use sml_compose::net::{Id, Net};
use sml_compose::tasks;

use crate::anf_lesson::{
    decode_checkpoint, encode_checkpoint, evaluate, exam, monomials, random_task, AnfTask,
};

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

/// A learned lesson hypothesis: the witness ANF or a compositional circuit.
#[derive(Debug, Clone)]
pub enum Hypothesis {
    Anf {
        inputs: u8,
        degree: u8,
        coeffs: Vec<u64>,
    },
    Circuit {
        net: Net,
        root: Id,
    },
}

const CIRCUIT_MAGIC: &[u8] = b"SMLCMP01";

impl Hypothesis {
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        match self {
            Self::Anf {
                inputs,
                degree,
                coeffs,
            } => encode_checkpoint(*inputs, *degree, coeffs),
            Self::Circuit { net, root } => net.encode(*root),
        }
    }

    /// Decodes either checkpoint format, dispatching on its magic.
    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        if bytes.starts_with(CIRCUIT_MAGIC) {
            let (net, root) = Net::decode(bytes).map_err(|e| e.to_string())?;
            return Ok(Self::Circuit { net, root });
        }
        let (inputs, degree, coeffs) = decode_checkpoint(bytes).map_err(|e| e.to_string())?;
        Ok(Self::Anf {
            inputs,
            degree,
            coeffs,
        })
    }

    #[must_use]
    pub fn inputs(&self) -> u8 {
        match self {
            Self::Anf { inputs, .. } => *inputs,
            Self::Circuit { net, .. } => net.inputs(),
        }
    }

    /// `(correct, total)` against the task's own ANF oracle. The ANF branch
    /// is exactly the historical `exam`.
    #[must_use]
    pub fn exam(&self, task: &AnfTask, cases: &[u32]) -> (u64, u64) {
        match self {
            Self::Anf {
                inputs,
                degree,
                coeffs,
            } => exam(*inputs, *degree, coeffs, task, cases),
            Self::Circuit { net, root } => {
                let truth = monomials(task.inputs, task.max_degree);
                let correct = cases
                    .iter()
                    .filter(|&&x| {
                        net.eval(*root, u64::from(x)) == evaluate(&truth, &task.target, x)
                    })
                    .count();
                (correct as u64, cases.len() as u64)
            }
        }
    }

    /// The hypothesis as a reusable circuit (ANF monomials share prefixes).
    #[must_use]
    pub fn to_model(&self) -> Model {
        match self {
            Self::Circuit { net, root } => Model::new("prerequisite", net, *root),
            Self::Anf {
                inputs,
                degree,
                coeffs,
            } => {
                let mut net = Net::new(*inputs);
                let terms: Vec<Id> = monomials(*inputs, *degree)
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| coeffs.get(i / 64).is_some_and(|w| w >> (i % 64) & 1 == 1))
                    .map(|(_, &m)| net.monomial(u64::from(m)))
                    .collect();
                let root = net.xor_many(&terms);
                Model::new("prerequisite", &net, root)
            }
        }
    }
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
    const FEATURES: usize = 32;
    const MAX_CIRCUIT_NODES: usize = 512;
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
    let models: Vec<_> = checkpoints
        .iter()
        .take(FEATURES)
        .filter(|b| b.len() <= 64 * 1024)
        .filter_map(|b| Hypothesis::decode(b).ok())
        .filter_map(|h| match h {
            Hypothesis::Circuit { net, root }
                if net.inputs() == inputs && net.len() <= MAX_CIRCUIT_NODES =>
            {
                Some(Model::new("certified-compose", &net, root))
            }
            _ => None,
        })
        .collect();
    if models.is_empty() {
        return None;
    }
    let refs: Vec<_> = models.iter().collect();
    let mut lib = Library::from_models(inputs, &refs, FEATURES);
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
    if chosen.len() == raw || fit.len() < chosen.len() + 6 || hold.is_empty() {
        return None;
    }
    let features: Vec<&Col> = chosen.iter().map(|&i| &columns[i]).collect();
    let solution = sml_compose::gf2::solve(&features, fit.y(), &Col::ones(fit.len()));
    if !solution.consistent || solution.rank != chosen.len() {
        return None;
    }
    if !chosen
        .iter()
        .zip(&solution.coeffs)
        .any(|(&i, &c)| i >= raw && c)
    {
        return None;
    }
    let selected: Vec<Id> = chosen
        .iter()
        .zip(&solution.coeffs)
        .filter_map(|(&i, &c)| c.then_some(ids[i]))
        .collect();
    let root = lib.net.xor_many(&selected);
    let model = Model::new("witness-transfer", &lib.net, root);
    if model.net.len() > MAX_CIRCUIT_NODES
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
    let compose = Compose::default();
    let sparse2 = SparseAnf { degree: 2 };
    let sparse3 = SparseAnf { degree: 3 };
    let learners: [&dyn StructureLearner; 3] = [&compose, &sparse2, &sparse3];
    let sel = portfolio(&learners, &data, &ctx, &Budget::default(), 5, 1.0);
    let model = sel.chosen?;
    if model.accuracy(&data) < 1.0 {
        return None;
    }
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
        let mut bad = train.clone();
        bad[0].1 ^= true;
        assert!(witness_from_compose(8, &bad, &[&parent]).is_none());
        assert!(witness_from_compose(8, &train[..8], &[&parent]).is_none());
        assert!(witness_from_compose(7, &train, &[&parent]).is_none());
    }
}

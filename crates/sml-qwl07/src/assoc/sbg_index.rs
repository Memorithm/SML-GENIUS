//! QWL-07A4 — Semantic Boolean Geometry index for dense LLM representations.
//!
//! A dense vector `x` (e.g. a 2 048-wide Qwen4 `result_norm` embedding,
//! obtained through `llama_get_embeddings`) is projected to a native
//! [`SemanticState`] with the four SBG fields:
//!
//! * **V** (`value`): sign of each projected coordinate;
//! * **M** (`meaning_mask`): coordinates whose magnitude clears an ambiguity
//!   band — the coordinates the state actually asserts;
//! * **A** (`ambiguity`): the complement of M — near-zero coordinates whose
//!   sign is not trusted (`A = !M` here; SBG allows a richer A, unused);
//! * **R** (`routing`): `V & M` restricted to the first `route_bits`
//!   coordinates, used as a bucket address.
//!
//! Retrieval: bucket shortlist on the R prefix, with bounded expansion of
//! ambiguous prefix bits, then exact ranking by the native
//! [`masked_score`] over `M_query & M_entry`, then abstention above a
//! distance threshold. [`SbgIndex::exhaustive`] is the matched control.
//!
//! Three projection families are compared ([`ProjectionKind`]): seeded
//! Gaussian, deterministic structured (sign flips + Walsh-Hadamard through the
//! native `boolean_fourier::fwht_in_place`) and data-fitted (centering and
//! per-coordinate median thresholds learned on a calibration set only).
//! Binarisation is *not* assumed to preserve semantics: the bench measures it
//! against a float cosine control.

use std::collections::BTreeMap;

use sml_core::{
    boolean_fourier::fwht_in_place,
    semantic::{masked_score, SemanticBitField, SemanticBitFieldError, SemanticState},
};

use crate::codec::SplitMix64;

/// Projection family.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectionKind {
    /// Dense i.i.d. N(0,1) rows from a seed.
    RandomGaussian { seed: u64 },
    /// Random sign flips, FWHT, then the first `BITS` coefficients.
    /// Requires a power-of-two input width.
    Hadamard { seed: u64 },
    /// Gaussian rows plus centering and per-coordinate median thresholds
    /// fitted on a calibration set.
    Fitted { seed: u64 },
}

/// Dense -> SBG projector.
#[derive(Debug, Clone)]
pub struct SbgProjector<const BITS: usize> {
    kind: ProjectionKind,
    input_dim: usize,
    rows: Vec<f64>,
    signs: Vec<f64>,
    center: Vec<f64>,
    thresholds: Vec<f64>,
    ambiguity_band: f64,
    route_bits: usize,
}

impl<const BITS: usize> SbgProjector<BITS> {
    /// `ambiguity_band` is a fraction of the per-vector projected scale
    /// (`||x - c|| / sqrt(input_dim)` times row norm); `route_bits <= 16`.
    pub fn new(
        kind: ProjectionKind,
        input_dim: usize,
        ambiguity_band: f64,
        route_bits: usize,
    ) -> Result<Self, SbgIndexError> {
        if input_dim == 0 || BITS == 0 {
            return Err(SbgIndexError::Geometry);
        }
        if !(0.0..1.0).contains(&ambiguity_band)
            || route_bits == 0
            || route_bits > 16
            || route_bits > BITS
        {
            return Err(SbgIndexError::Policy);
        }
        let mut rows = Vec::new();
        let mut signs = Vec::new();
        match kind {
            ProjectionKind::RandomGaussian { seed } | ProjectionKind::Fitted { seed } => {
                let mut rng = SplitMix64::new(seed);
                rows = (0..BITS * input_dim).map(|_| rng.normal()).collect();
            }
            ProjectionKind::Hadamard { seed } => {
                if !input_dim.is_power_of_two() || BITS > input_dim {
                    return Err(SbgIndexError::Geometry);
                }
                let mut rng = SplitMix64::new(seed);
                signs = (0..input_dim)
                    .map(|_| if rng.coin() { 1.0 } else { -1.0 })
                    .collect();
            }
        }
        Ok(Self {
            kind,
            input_dim,
            rows,
            signs,
            center: vec![0.0; input_dim],
            thresholds: vec![0.0; BITS],
            ambiguity_band,
            route_bits,
        })
    }

    #[must_use]
    pub const fn kind(&self) -> ProjectionKind {
        self.kind
    }

    #[must_use]
    pub const fn input_dim(&self) -> usize {
        self.input_dim
    }

    /// Raw projected coordinates (before thresholds), scaled so that each
    /// coordinate has the variance of one input coordinate.
    pub fn raw(&self, x: &[f32]) -> Result<Vec<f64>, SbgIndexError> {
        if x.len() != self.input_dim {
            return Err(SbgIndexError::InputWidth {
                expected: self.input_dim,
                actual: x.len(),
            });
        }
        if x.iter().any(|v| !v.is_finite()) {
            return Err(SbgIndexError::NonFinite);
        }
        let centered: Vec<f64> = x
            .iter()
            .zip(&self.center)
            .map(|(&v, c)| f64::from(v) - c)
            .collect();
        match self.kind {
            ProjectionKind::Hadamard { .. } => {
                let mut buf: Vec<f64> = centered
                    .iter()
                    .zip(&self.signs)
                    .map(|(v, s)| v * s)
                    .collect();
                fwht_in_place(&mut buf).map_err(|_| SbgIndexError::Geometry)?;
                let norm = (self.input_dim as f64).sqrt();
                Ok(buf.into_iter().take(BITS).map(|v| v / norm).collect())
            }
            _ => {
                let norm = (self.input_dim as f64).sqrt();
                Ok(self
                    .rows
                    .chunks(self.input_dim)
                    .map(|row| row.iter().zip(&centered).map(|(r, v)| r * v).sum::<f64>() / norm)
                    .collect())
            }
        }
    }

    /// Fits centering and median thresholds (only for [`ProjectionKind::Fitted`]).
    /// The calibration set must be development data, never qualification data.
    pub fn fit(&mut self, calibration: &[Vec<f32>]) -> Result<(), SbgIndexError> {
        if !matches!(self.kind, ProjectionKind::Fitted { .. }) {
            return Err(SbgIndexError::Policy);
        }
        if calibration.is_empty() {
            return Err(SbgIndexError::EmptyCalibration);
        }
        let mut center = vec![0.0; self.input_dim];
        for x in calibration {
            if x.len() != self.input_dim {
                return Err(SbgIndexError::InputWidth {
                    expected: self.input_dim,
                    actual: x.len(),
                });
            }
            for (c, &v) in center.iter_mut().zip(x) {
                *c += f64::from(v);
            }
        }
        for c in &mut center {
            *c /= calibration.len() as f64;
        }
        self.center = center;
        self.thresholds = vec![0.0; BITS];
        let projected: Vec<Vec<f64>> = calibration
            .iter()
            .map(|x| self.raw(x))
            .collect::<Result<_, _>>()?;
        let mut thresholds = Vec::with_capacity(BITS);
        for bit in 0..BITS {
            let mut column: Vec<f64> = projected.iter().map(|p| p[bit]).collect();
            column.sort_by(f64::total_cmp);
            thresholds.push(column[column.len() / 2]);
        }
        self.thresholds = thresholds;
        Ok(())
    }

    /// Projects one dense vector to an SBG state.
    pub fn project(&self, x: &[f32]) -> Result<SemanticState<BITS>, SbgIndexError> {
        let raw = self.raw(x)?;
        let z: Vec<f64> = raw
            .iter()
            .zip(&self.thresholds)
            .map(|(r, t)| r - t)
            .collect();
        let scale = (z.iter().map(|v| v * v).sum::<f64>() / BITS as f64).sqrt();
        let band = self.ambiguity_band * scale;
        let mut state = SemanticState::<BITS>::zeroed()?;
        for (i, &v) in z.iter().enumerate() {
            let resolved = v.abs() > band;
            state.value.set(i, v > 0.0)?;
            state.meaning_mask.set(i, resolved)?;
            state.ambiguity.set(i, !resolved)?;
            if i < self.route_bits {
                state.routing.set(i, resolved && v > 0.0)?;
            }
        }
        Ok(state)
    }

    #[must_use]
    pub const fn route_bits(&self) -> usize {
        self.route_bits
    }

    /// Sign-flip vector of a Hadamard projector (empty otherwise). With
    /// `BITS == input_dim` the Hadamard projection is orthonormal and can be
    /// inverted exactly (used by QWL-07B2 reconstruction).
    #[must_use]
    pub fn hadamard_signs(&self) -> &[f64] {
        &self.signs
    }

    /// Fitted centre (zero unless [`Self::fit`] was called).
    #[must_use]
    pub fn center(&self) -> &[f64] {
        &self.center
    }
}

/// Retrieval budget and abstention rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SbgQueryPolicy {
    /// Ambiguous route bits expanded at most (2^n probes).
    pub max_probe_bits: u32,
    /// Abstain when the best masked distance exceeds this (ppm).
    pub max_distance_ppm: u32,
    /// Abstain when the joint mask has fewer active bits.
    pub min_joint_bits: u64,
}

/// One answer of the index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SbgHit {
    pub item: u64,
    pub distance_ppm: u32,
    pub joint_bits: u64,
}

/// Retrieval accounting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SbgAccounting {
    pub probes: u64,
    pub shortlisted: u64,
    pub compared_words: u64,
    /// The prefix had too many ambiguous bits: the query fell back to all
    /// buckets (counted, never hidden).
    pub probe_overflow: bool,
}

/// Bucketed SBG index (in memory, no persistence).
#[derive(Debug, Clone)]
pub struct SbgIndex<const BITS: usize> {
    route_bits: usize,
    entries: Vec<(SemanticState<BITS>, u64)>,
    buckets: BTreeMap<u16, Vec<usize>>,
}

impl<const BITS: usize> SbgIndex<BITS> {
    #[must_use]
    pub fn new(route_bits: usize) -> Self {
        Self {
            route_bits: route_bits.clamp(1, 16),
            entries: Vec::new(),
            buckets: BTreeMap::new(),
        }
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Payload bits stored (4 SBG fields per entry + 64-bit item id).
    #[must_use]
    pub fn payload_bits(&self) -> u128 {
        self.entries.len() as u128 * (SemanticState::<BITS>::payload_bits() + 64)
    }

    fn prefix(&self, v: &SemanticBitField<BITS>) -> u16 {
        let mask = if self.route_bits == 16 {
            u16::MAX
        } else {
            (1_u16 << self.route_bits) - 1
        };
        (v.words()[0] as u16) & mask
    }

    pub fn insert(&mut self, state: SemanticState<BITS>, item: u64) {
        let bucket = self.prefix(&state.value);
        self.buckets
            .entry(bucket)
            .or_default()
            .push(self.entries.len());
        self.entries.push((state, item));
    }

    fn score(
        &self,
        query: &SemanticState<BITS>,
        index: usize,
        acc: &mut SbgAccounting,
    ) -> Result<Option<SbgHit>, SbgIndexError> {
        let (entry, item) = &self.entries[index];
        let mut joint = query.meaning_mask.clone();
        joint.and_assign(&entry.meaning_mask);
        acc.compared_words += 3 * query.value.words().len() as u64;
        match masked_score(&query.value, &entry.value, &joint) {
            Ok(score) => Ok(Some(SbgHit {
                item: *item,
                distance_ppm: score.distance_ppm(),
                joint_bits: score.active_bits,
            })),
            Err(_) => Ok(None),
        }
    }

    fn best(
        &self,
        query: &SemanticState<BITS>,
        candidates: impl Iterator<Item = usize>,
        policy: SbgQueryPolicy,
        acc: &mut SbgAccounting,
    ) -> Result<Option<SbgHit>, SbgIndexError> {
        let mut best: Option<SbgHit> = None;
        for index in candidates {
            acc.shortlisted += 1;
            if let Some(hit) = self.score(query, index, acc)? {
                if hit.joint_bits < policy.min_joint_bits {
                    continue;
                }
                // Stable: lower distance, then lower insertion index wins.
                if best.is_none_or(|b| hit.distance_ppm < b.distance_ppm) {
                    best = Some(hit);
                }
            }
        }
        Ok(best.filter(|b| b.distance_ppm <= policy.max_distance_ppm))
    }

    /// Bucketed query with bounded expansion of ambiguous route bits.
    pub fn query(
        &self,
        query: &SemanticState<BITS>,
        policy: SbgQueryPolicy,
    ) -> Result<(Option<SbgHit>, SbgAccounting), SbgIndexError> {
        let mut acc = SbgAccounting::default();
        let base = self.prefix(&query.value);
        let ambiguous: Vec<usize> = (0..self.route_bits)
            .filter(|&i| query.ambiguity.get(i).unwrap_or(true))
            .collect();
        if ambiguous.len() as u32 > policy.max_probe_bits {
            acc.probe_overflow = true;
            acc.probes = self.buckets.len() as u64;
            let hit = self.best(query, 0..self.entries.len(), policy, &mut acc)?;
            return Ok((hit, acc));
        }
        let mut candidates = Vec::new();
        for combo in 0..(1_u32 << ambiguous.len()) {
            let mut bucket = base;
            for (j, &bit) in ambiguous.iter().enumerate() {
                if (combo >> j) & 1 == 1 {
                    bucket ^= 1 << bit;
                }
            }
            acc.probes += 1;
            if let Some(list) = self.buckets.get(&bucket) {
                candidates.extend_from_slice(list);
            }
        }
        candidates.sort_unstable();
        let hit = self.best(query, candidates.into_iter(), policy, &mut acc)?;
        Ok((hit, acc))
    }

    /// Matched control: same ranking and abstention over every entry.
    pub fn exhaustive(
        &self,
        query: &SemanticState<BITS>,
        policy: SbgQueryPolicy,
    ) -> Result<(Option<SbgHit>, SbgAccounting), SbgIndexError> {
        let mut acc = SbgAccounting {
            probes: 1,
            ..SbgAccounting::default()
        };
        let hit = self.best(query, 0..self.entries.len(), policy, &mut acc)?;
        Ok((hit, acc))
    }
}

/// Float cosine control: index of the most similar stored vector.
#[must_use]
pub fn cosine_argmax(stored: &[Vec<f32>], query: &[f32]) -> Option<(usize, f64)> {
    let qn = query
        .iter()
        .map(|v| f64::from(*v).powi(2))
        .sum::<f64>()
        .sqrt();
    stored
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let dot: f64 = s
                .iter()
                .zip(query)
                .map(|(a, b)| f64::from(*a) * f64::from(*b))
                .sum();
            let sn = s.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>().sqrt();
            (i, dot / (sn * qn).max(f64::MIN_POSITIVE))
        })
        .max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0)))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SbgIndexError {
    Geometry,
    Policy,
    EmptyCalibration,
    NonFinite,
    InputWidth { expected: usize, actual: usize },
    BitField(SemanticBitFieldError),
}

impl From<SemanticBitFieldError> for SbgIndexError {
    fn from(value: SemanticBitFieldError) -> Self {
        Self::BitField(value)
    }
}

impl core::fmt::Display for SbgIndexError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for SbgIndexError {}

#[cfg(test)]
mod tests {
    use super::*;

    const BITS: usize = 256;

    fn vectors(n: usize, dim: usize, seed: u64) -> Vec<Vec<f32>> {
        let mut rng = SplitMix64::new(seed);
        (0..n)
            .map(|_| (0..dim).map(|_| rng.normal() as f32).collect())
            .collect()
    }

    fn noisy(x: &[f32], sigma: f64, rng: &mut SplitMix64) -> Vec<f32> {
        x.iter()
            .map(|&v| v + (sigma * rng.normal()) as f32)
            .collect()
    }

    const POLICY: SbgQueryPolicy = SbgQueryPolicy {
        max_probe_bits: 6,
        max_distance_ppm: 250_000,
        min_joint_bits: 32,
    };

    fn run(kind: ProjectionKind) -> (usize, usize) {
        let dim = 256;
        let stored = vectors(64, dim, 1);
        let mut proj = SbgProjector::<BITS>::new(kind, dim, 0.25, 6).unwrap();
        if matches!(kind, ProjectionKind::Fitted { .. }) {
            proj.fit(&vectors(256, dim, 99)).unwrap();
        }
        let mut index = SbgIndex::<BITS>::new(6);
        for (i, x) in stored.iter().enumerate() {
            index.insert(proj.project(x).unwrap(), i as u64);
        }
        let mut rng = SplitMix64::new(7);
        let mut correct = 0;
        let mut false_hits = 0;
        for (i, x) in stored.iter().enumerate() {
            let q = proj.project(&noisy(x, 0.2, &mut rng)).unwrap();
            if index.query(&q, POLICY).unwrap().0.map(|h| h.item) == Some(i as u64) {
                correct += 1;
            }
        }
        for x in vectors(64, dim, 2) {
            if index
                .query(&proj.project(&x).unwrap(), POLICY)
                .unwrap()
                .0
                .is_some()
            {
                false_hits += 1;
            }
        }
        (correct, false_hits)
    }

    #[test]
    fn all_projection_families_retrieve_near_duplicates_and_abstain_on_novel_vectors() {
        for kind in [
            ProjectionKind::RandomGaussian { seed: 3 },
            ProjectionKind::Hadamard { seed: 3 },
            ProjectionKind::Fitted { seed: 3 },
        ] {
            let (correct, false_hits) = run(kind);
            assert!(correct >= 60, "{kind:?}: {correct}/64");
            assert_eq!(false_hits, 0, "{kind:?}");
        }
    }

    #[test]
    fn bucketed_query_never_beats_exhaustive_control_and_matches_on_hits() {
        let dim = 128;
        let stored = vectors(128, dim, 5);
        let proj =
            SbgProjector::<BITS>::new(ProjectionKind::RandomGaussian { seed: 1 }, dim, 0.25, 8)
                .unwrap();
        let mut index = SbgIndex::<BITS>::new(8);
        for (i, x) in stored.iter().enumerate() {
            index.insert(proj.project(x).unwrap(), i as u64);
        }
        let mut rng = SplitMix64::new(11);
        for x in &stored {
            let q = proj.project(&noisy(x, 0.3, &mut rng)).unwrap();
            let (fast, acc) = index.query(&q, POLICY).unwrap();
            let (slow, _) = index.exhaustive(&q, POLICY).unwrap();
            if let Some(f) = fast {
                assert_eq!(Some(f), slow);
            }
            assert!(acc.shortlisted <= index.len() as u64);
        }
    }

    #[test]
    fn sbg_fields_are_consistent_and_inputs_are_validated() {
        let proj =
            SbgProjector::<BITS>::new(ProjectionKind::RandomGaussian { seed: 1 }, 64, 0.3, 4)
                .unwrap();
        let s = proj.project(&vectors(1, 64, 3)[0]).unwrap();
        for i in 0..BITS {
            assert_ne!(s.meaning_mask.get(i).unwrap(), s.ambiguity.get(i).unwrap());
            if i >= 4 {
                assert!(!s.routing.get(i).unwrap());
            }
        }
        assert!(proj.project(&[0.0; 63]).is_err());
        assert!(proj.project(&[f32::NAN; 64]).is_err());
        assert!(
            SbgProjector::<BITS>::new(ProjectionKind::Hadamard { seed: 1 }, 100, 0.3, 4).is_err()
        );
        let mut not_fitted = proj.clone();
        assert!(not_fitted.fit(&vectors(4, 64, 1)).is_err());
    }

    #[test]
    fn cosine_control_finds_identical_vector() {
        let stored = vectors(10, 32, 1);
        assert_eq!(cosine_argmax(&stored, &stored[4]).unwrap().0, 4);
    }
}

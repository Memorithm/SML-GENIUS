//! Learned dense Boolean causal memory, software-only prototype.
//! The dense F32 teacher is used at fit/evaluation time, never by infer().
//! Native SBG fields, ANF evaluation and MOR mechanism selection.
use std::collections::BTreeSet;

pub mod calibrated;
pub mod checkpoint;

use sml_core::{
    anf_wide_sparse::{WideAnfGate, WideAnfLimits},
    semantic::{masked_score, SemanticState},
    PageId,
};

use super::{packed_retrieval::PackedSignature, selector::MechanismSelector};

pub const WIDTH: usize = 2048;
pub const DEFAULT_INTERACTIONS: usize = 256;
pub const MAX_INTERACTIONS: usize = WIDTH;
const MAX_FAN_IN: usize = 64;
const MAX_TOKENS: usize = 64;
const MAX_EPISODES: usize = 16;
const ROUTE_BITS: usize = 4;
const TEMPERATURE: f64 = 8.0;
const MIX: f64 = 1.0 / 16.0;
const MIN_SHARED: u64 = 128;

#[derive(Debug, Clone)]
pub struct Episode {
    pub id: u64,
    pub rows: Vec<Vec<f32>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemoryError {
    Geometry,
    NonFinite,
    DuplicateEpisode,
    Native,
}

type Result<T> = std::result::Result<T, MemoryError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arm {
    Off,
    Sign,
    Sbg,
    AnfSbg,
    Mor,
}

#[derive(Debug, Clone)]
struct Rule {
    kind: u8,
    coords: Vec<usize>,
    gate: WideAnfGate,
}

#[derive(Debug, Clone)]
struct Encoded<const N: usize> {
    raw: PackedSignature,
    sbg: SemanticState<WIDTH>,
    anf: SemanticState<N>,
}

#[derive(Debug, Clone)]
pub struct DenseMemory<const N: usize> {
    thresholds: Vec<f32>,
    bands: Vec<f64>,
    rules: Vec<Rule>,
    interaction_weight: f64,
    router: MechanismSelector<WIDTH>,
    fit_ids: BTreeSet<u64>,
}

/// Default experimental capacity, not an architectural ceiling.
pub type LearnedMemory = DenseMemory<DEFAULT_INTERACTIONS>;

/// Offline diagnostic bounds; not an inference policy.
pub mod oracle;

#[derive(Debug, Clone)]
pub struct Prediction {
    pub selected: Arm,
    /// Only visible prefix positions, including the current position.
    pub weights: Vec<f64>,
    pub output: Vec<f32>,
}

#[derive(Debug, Clone)]
pub struct Metrics {
    pub queries: usize,
    pub distribution_brier: f64,
    pub residual_mse: f64,
    pub routes: [usize; 4],
}

fn validate(e: &Episode) -> Result<()> {
    if e.rows.len() < 2 || e.rows.len() > MAX_TOKENS || e.rows.iter().any(|r| r.len() != WIDTH) {
        return Err(MemoryError::Geometry);
    }
    if e.rows.iter().flatten().any(|x| !x.is_finite()) {
        return Err(MemoryError::NonFinite);
    }
    Ok(())
}

fn identity(n: usize) -> Vec<f64> {
    let mut w = vec![0.0; n];
    w[n - 1] = 1.0;
    w
}

fn softmax(scores: &[Option<f64>]) -> Vec<f64> {
    let Some(max) = scores.iter().flatten().copied().reduce(f64::max) else {
        return identity(scores.len());
    };
    let mut w: Vec<f64> = scores
        .iter()
        .map(|s| s.map_or(0.0, |v| (TEMPERATURE * (v - max)).exp()))
        .collect();
    let sum: f64 = w.iter().sum();
    for x in &mut w {
        *x /= sum;
    }
    w
}

fn teacher_score(a: &[f32], b: &[f32]) -> f64 {
    let (mut dot, mut na, mut nb) = (0.0, 0.0, 0.0);
    for (&x, &y) in a.iter().zip(b) {
        let (x, y) = (f64::from(x), f64::from(y));
        dot += x * y;
        na += x * x;
        nb += y * y;
    }
    let eps = 1e-6 * WIDTH as f64;
    dot / ((na + eps) * (nb + eps)).sqrt()
}

fn teacher(rows: &[Vec<f32>], q: usize) -> Vec<f64> {
    softmax(
        &(0..=q)
            .map(|k| Some(teacher_score(&rows[q], &rows[k])))
            .collect::<Vec<_>>(),
    )
}

fn masked<const N: usize>(a: &SemanticState<N>, b: &SemanticState<N>, minimum: u64) -> Option<f64> {
    let mut mask = a.meaning_mask.clone();
    mask.and_assign(&b.meaning_mask);
    let s = masked_score(&a.value, &b.value, &mask).ok()?;
    (s.active_bits >= minimum).then(|| 1.0 - 2.0 * s.differing_bits as f64 / s.active_bits as f64)
}

fn brier(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| (x - y).powi(2)).sum()
}

fn output(rows: &[Vec<f32>], q: usize, w: &[f64]) -> Vec<f32> {
    // Preserve signed zero and every original bit on the neutral path.
    if w[..q].iter().all(|&x| x == 0.0) {
        return rows[q].clone();
    }
    (0..WIDTH)
        .map(|j| {
            let v: f64 = w.iter().zip(rows).map(|(p, r)| p * f64::from(r[j])).sum();
            let h = f64::from(rows[q][j]);
            ((1.0 - MIX) * h + MIX * v) as f32
        })
        .collect()
}

fn candidate(j: usize, kind: usize) -> Result<Rule> {
    // Broad deterministic support search. This is bounded family selection,
    // not arbitrary high-degree system identification.
    let (fan_in, terms) = match kind {
        0 => (3, vec![vec![0, 1]]),
        1 => (3, vec![vec![0], vec![1, 2]]),
        2 => (3, vec![vec![0, 1], vec![0, 2]]),
        3 => (3, vec![vec![0, 1, 2]]),
        4 => (8, vec![vec![0, 3], vec![1, 6], vec![2, 4, 7]]),
        5 => (16, vec![vec![0, 9], vec![1, 7, 15], vec![4, 10]]),
        6 => (32, vec![vec![0, 9, 17], vec![3, 14, 31], vec![7, 23]]),
        _ => (64, vec![vec![0, 19, 37, 63], vec![3, 23, 44], vec![7, 53]]),
    };
    let coords = (0..fan_in).map(|k| (31 * j + 683 * k) % WIDTH).collect();
    let gate = WideAnfGate::from_monomials(
        (0..fan_in).collect(),
        terms,
        fan_in,
        WideAnfLimits::new(MAX_FAN_IN, 4, 16, 4, 16),
    )
    .map_err(|_| MemoryError::Native)?;
    Ok(Rule {
        kind: kind as u8,
        coords,
        gate,
    })
}

fn base(row: &[f32], thresholds: &[f32], bands: &[f64]) -> Result<SemanticState<WIDTH>> {
    let mut s = SemanticState::zeroed().map_err(|_| MemoryError::Native)?;
    for (i, &v) in row.iter().enumerate() {
        let delta = f64::from(v) - f64::from(thresholds[i]);
        let known = delta.abs() > bands[i];
        let positive = delta > 0.0;
        s.value.set(i, positive).map_err(|_| MemoryError::Native)?;
        s.meaning_mask
            .set(i, known)
            .map_err(|_| MemoryError::Native)?;
        s.ambiguity
            .set(i, !known)
            .map_err(|_| MemoryError::Native)?;
        if i < ROUTE_BITS {
            s.routing
                .set(i, known && positive)
                .map_err(|_| MemoryError::Native)?;
        }
    }
    Ok(s)
}

fn feature(rule: &Rule, s: &SemanticState<WIDTH>) -> Result<Option<bool>> {
    let mut bits = [false; MAX_FAN_IN];
    for (j, &i) in rule.coords.iter().enumerate() {
        if !s.meaning_mask.get(i).map_err(|_| MemoryError::Native)? {
            return Ok(None);
        }
        bits[j] = s.value.get(i).map_err(|_| MemoryError::Native)?;
    }
    rule.gate
        .evaluate_scalar(&bits[..rule.coords.len()])
        .map(Some)
        .map_err(|_| MemoryError::Native)
}

impl<const N: usize> DenseMemory<N> {
    /// Distinct episodes for feature fitting and MOR calibration. The caller
    /// must establish corpus independence; IDs alone are not a provenance proof.
    pub fn fit(train: &[Episode], route_cal: &[Episode]) -> Result<Self> {
        if N < 64
            || N > MAX_INTERACTIONS
            || N % 64 != 0
            || train.is_empty()
            || route_cal.is_empty()
            || train.len() > MAX_EPISODES
            || route_cal.len() > MAX_EPISODES
        {
            return Err(MemoryError::Geometry);
        }
        let mut ids = BTreeSet::new();
        for e in train.iter().chain(route_cal) {
            validate(e)?;
            if !ids.insert(e.id) {
                return Err(MemoryError::DuplicateEpisode);
            }
        }
        let rows: Vec<_> = train.iter().flat_map(|e| e.rows.iter()).collect();
        let mut thresholds = Vec::with_capacity(WIDTH);
        let mut bands = Vec::with_capacity(WIDTH);
        for j in 0..WIDTH {
            let mut col: Vec<_> = rows.iter().map(|r| r[j]).collect();
            col.sort_by(f32::total_cmp);
            let center = col[col.len() / 2];
            let mut deviation: Vec<_> = col
                .iter()
                .map(|&x| (f64::from(x) - f64::from(center)).abs())
                .collect();
            deviation.sort_by(f64::total_cmp);
            thresholds.push(center);
            bands.push(deviation[deviation.len() / 10]);
        }
        let states: Vec<Vec<_>> = train
            .iter()
            .map(|e| {
                e.rows
                    .iter()
                    .map(|r| base(r, &thresholds, &bands))
                    .collect::<Result<Vec<_>>>()
            })
            .collect::<Result<_>>()?;

        // Deterministic bounded calibration pairs: causal pairs at several
        // distances, no DEV or test examples. Match teacher similarity.
        let mut pairs = Vec::new();
        for (i, e) in train.iter().enumerate() {
            for q in 1..e.rows.len() {
                for k in [0, q / 2, q - 1] {
                    if let Some(s) = masked(&states[i][q], &states[i][k], MIN_SHARED) {
                        pairs.push((i, q, k, s, teacher_score(&e.rows[q], &e.rows[k])));
                    }
                }
            }
        }
        let mut rules = Vec::with_capacity(N);
        for j in 0..N {
            let mut best: Option<(f64, Rule)> = None;
            for kind in 0..8 {
                let rule = candidate(j, kind)?;
                let mut loss = 0.0;
                for &(i, q, k, s, target) in &pairs {
                    let x = feature(&rule, &states[i][q])?;
                    let y = feature(&rule, &states[i][k])?;
                    let estimate = match (x, y) {
                        (Some(x), Some(y)) => 0.75 * s + 0.25 * if x == y { 1.0 } else { -1.0 },
                        _ => s,
                    };
                    loss += (estimate - target).powi(2);
                }
                if best.as_ref().is_none_or(|(old, _)| loss < *old) {
                    best = Some((loss, rule));
                }
            }
            rules.push(best.ok_or(MemoryError::Native)?.1);
        }
        let mut model = Self {
            thresholds,
            bands,
            rules,
            interaction_weight: 0.0,
            router: MechanismSelector::new(3, ROUTE_BITS).map_err(|_| MemoryError::Native)?,
            fit_ids: ids,
        };
        // Choose interaction strength on TRAIN by full causal distribution
        // distillation, allowing zero weight if ANF does not help.
        let encoded: Vec<_> = train
            .iter()
            .map(|e| model.encode(e))
            .collect::<Result<_>>()?;
        let mut best = (f64::INFINITY, 0.0);
        for alpha in [0.0, 0.125, 0.25, 0.5] {
            model.interaction_weight = alpha;
            let mut loss = 0.0;
            for (e, keys) in train.iter().zip(&encoded) {
                for q in 1..keys.len() {
                    loss += brier(&model.weights(keys, q, Arm::AnfSbg), &teacher(&e.rows, q));
                }
            }
            if loss < best.0 {
                best = (loss, alpha);
            }
        }
        model.interaction_weight = best.1;
        // A separate calibration split learns which mechanism to invoke.
        // Page 0 is identity, pages 1/2/3 are sign/SBG/ANF+SBG.
        for e in route_cal {
            let keys = model.encode(e)?;
            for q in 1..keys.len() {
                let target = teacher(&e.rows, q);
                let mut best = (f64::INFINITY, 0);
                for (page, arm) in [Arm::Off, Arm::Sign, Arm::Sbg, Arm::AnfSbg]
                    .into_iter()
                    .enumerate()
                {
                    let loss = brier(&model.weights(&keys, q, arm), &target);
                    if loss < best.0 {
                        best = (loss, page);
                    }
                }
                model
                    .router
                    .observe(&keys[q].sbg, PageId(best.1 as u32))
                    .map_err(|_| MemoryError::Native)?;
            }
        }
        Ok(model)
    }

    fn encode(&self, e: &Episode) -> Result<Vec<Encoded<N>>> {
        e.rows
            .iter()
            .map(|row| {
                let raw = PackedSignature::sign(row).map_err(|_| MemoryError::Native)?;
                let sbg = base(row, &self.thresholds, &self.bands)?;
                let mut anf = SemanticState::zeroed().map_err(|_| MemoryError::Native)?;
                for (i, rule) in self.rules.iter().enumerate() {
                    let f = feature(rule, &sbg)?;
                    anf.value
                        .set(i, f.unwrap_or(false))
                        .map_err(|_| MemoryError::Native)?;
                    anf.meaning_mask
                        .set(i, f.is_some())
                        .map_err(|_| MemoryError::Native)?;
                    anf.ambiguity
                        .set(i, f.is_none())
                        .map_err(|_| MemoryError::Native)?;
                }
                Ok(Encoded { raw, sbg, anf })
            })
            .collect()
    }

    fn weights(&self, keys: &[Encoded<N>], q: usize, arm: Arm) -> Vec<f64> {
        if matches!(arm, Arm::Off | Arm::Mor) {
            return identity(q + 1);
        }
        let a = &keys[q];
        softmax(
            &(0..=q)
                .map(|k| {
                    let b = &keys[k];
                    if arm == Arm::Sign {
                        return Some(a.raw.similarity(&b.raw));
                    }
                    let s = masked(&a.sbg, &b.sbg, MIN_SHARED)?;
                    if arm == Arm::AnfSbg {
                        if let Some(t) = masked(&a.anf, &b.anf, (N / 8) as u64) {
                            return Some(
                                (1.0 - self.interaction_weight) * s + self.interaction_weight * t,
                            );
                        }
                    }
                    Some(s)
                })
                .collect::<Vec<_>>(),
        )
    }

    /// Causal inference with floating values; only packed keys are compared.
    /// No teacher scores, new fitting, or persistent mutation.
    pub fn infer(&self, e: &Episode, arm: Arm) -> Result<Vec<Prediction>> {
        validate(e)?;
        if arm == Arm::Off {
            return Ok(e
                .rows
                .iter()
                .enumerate()
                .map(|(q, row)| Prediction {
                    selected: Arm::Off,
                    weights: identity(q + 1),
                    output: row.clone(),
                })
                .collect());
        }
        let keys = self.encode(e)?;
        let mut router = self.router.clone();
        let mut out = Vec::with_capacity(keys.len());
        for q in 0..keys.len() {
            let selected = if arm == Arm::Mor {
                // Reset per query: no accidental cross-sequence hysteresis.
                router.reset_sequence();
                match router
                    .select(&keys[q].sbg)
                    .map_err(|_| MemoryError::Native)?
                    .0
                {
                    1 => Arm::Sign,
                    2 => Arm::Sbg,
                    3 => Arm::AnfSbg,
                    _ => Arm::Off,
                }
            } else {
                arm
            };
            let weights = self.weights(&keys, q, selected);
            let value = output(&e.rows, q, &weights);
            out.push(Prediction {
                selected,
                weights,
                output: value,
            });
        }
        Ok(out)
    }

    /// Diagnostic comparison to the frozen float teacher, not task accuracy.
    /// Reject known fit/calibration IDs; caller must also prevent duplicates.
    pub fn evaluate(&self, episodes: &[Episode], arm: Arm) -> Result<Metrics> {
        if episodes.is_empty() || episodes.len() > MAX_EPISODES {
            return Err(MemoryError::Geometry);
        }
        let mut seen = self.fit_ids.clone();
        let mut m = Metrics {
            queries: 0,
            distribution_brier: 0.0,
            residual_mse: 0.0,
            routes: [0; 4],
        };
        for e in episodes {
            if !seen.insert(e.id) {
                return Err(MemoryError::DuplicateEpisode);
            }
            let predicted = self.infer(e, arm)?;
            for (q, p) in predicted.iter().enumerate().skip(1) {
                let target = teacher(&e.rows, q);
                let value = output(&e.rows, q, &target);
                m.queries += 1;
                m.distribution_brier += brier(&p.weights, &target);
                m.residual_mse += p
                    .output
                    .iter()
                    .zip(value)
                    .map(|(&a, b)| (f64::from(a) - f64::from(b)).powi(2))
                    .sum::<f64>()
                    / WIDTH as f64;
                let page = match p.selected {
                    Arm::Off => 0,
                    Arm::Sign => 1,
                    Arm::Sbg => 2,
                    Arm::AnfSbg => 3,
                    Arm::Mor => return Err(MemoryError::Native),
                };
                m.routes[page] += 1;
            }
        }
        m.distribution_brier /= m.queries as f64;
        m.residual_mse /= m.queries as f64;
        Ok(m)
    }

    #[must_use]
    pub fn interaction_weight(&self) -> f64 {
        self.interaction_weight
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn episode(id: u64, n: usize) -> Episode {
        let rows = (0..n)
            .map(|t| {
                (0..WIDTH)
                    .map(|j| {
                        let v = ((j * (t + 3) + t * 7 + id as usize * 13) % 31) as f32;
                        4.0 + (v - 15.0) / 8.0
                    })
                    .collect()
            })
            .collect();
        Episode { id, rows }
    }

    #[test]
    fn fit_native_and_compare_frozen_arms() {
        let train = [episode(1, 8), episode(2, 8)];
        let calibration = [episode(3, 8)];
        let m = LearnedMemory::fit(&train, &calibration).unwrap();
        assert_eq!(m.rules.len(), DEFAULT_INTERACTIONS);
        assert!(m.thresholds.iter().all(|&x| x > 0.0));
        assert!([0.0, 0.125, 0.25, 0.5].contains(&m.interaction_weight()));
        let test = [episode(5, 8), episode(6, 8)];
        for arm in [Arm::Off, Arm::Sign, Arm::Sbg, Arm::AnfSbg, Arm::Mor] {
            let report = m.evaluate(&test, arm).unwrap();
            assert_eq!(report.queries, 14);
            assert_eq!(report.routes.iter().sum::<usize>(), 14);
            assert!(report.distribution_brier.is_finite() && report.residual_mse.is_finite());
            println!(
                "QWL_DENSE_BOOLEAN_SYNTHETIC arm={arm:?} alpha={} brier={} mse={} routes={:?}",
                m.interaction_weight(),
                report.distribution_brier,
                report.residual_mse,
                report.routes
            );
        }
        assert_eq!(
            m.evaluate(&train, Arm::Mor).unwrap_err(),
            MemoryError::DuplicateEpisode
        );
        assert_eq!(
            LearnedMemory::fit(&train, &train).unwrap_err(),
            MemoryError::DuplicateEpisode
        );
    }

    #[test]
    fn elastic_capacity_and_native_wide_candidates() {
        fn qualify<const N: usize>() {
            let train = [episode(1, 4)];
            let cal = [episode(2, 4)];
            let model = DenseMemory::<N>::fit(&train, &cal).unwrap();
            assert_eq!(model.rules.len(), N);
            let report = model.evaluate(&[episode(3, 4)], Arm::AnfSbg).unwrap();
            assert_eq!(report.queries, 3);
            assert!(report.distribution_brier.is_finite());
            println!(
                "QWL_ELASTIC_ANF_SYNTHETIC capacity={N} brier={}",
                report.distribution_brier
            );
        }
        qualify::<64>();
        qualify::<256>();
        qualify::<1024>();
        qualify::<2048>();
        assert_eq!(
            DenseMemory::<32>::fit(&[episode(1, 4)], &[episode(2, 4)]).unwrap_err(),
            MemoryError::Geometry
        );
        let wide = candidate(0, 7).unwrap();
        assert_eq!(wide.gate.fan_in(), 64);
        assert!(wide.gate.evaluate_scalar(&[true; 64]).unwrap());
        assert!(!wide.gate.evaluate_scalar(&[false; 64]).unwrap());
    }

    #[test]
    fn causal_prefix_and_neutrality() {
        let m = LearnedMemory::fit(&[episode(1, 8)], &[episode(2, 8)]).unwrap();
        let mut full = episode(3, 8);
        full.rows[0][0] = -0.0;
        let mut prefix = full.clone();
        prefix.rows.truncate(4);
        for arm in [Arm::Off, Arm::Sign, Arm::Sbg, Arm::AnfSbg, Arm::Mor] {
            let a = m.infer(&full, arm).unwrap();
            let b = m.infer(&prefix, arm).unwrap();
            for (q, (x, y)) in a.iter().zip(&b).enumerate() {
                assert_eq!(x.selected, y.selected);
                assert_eq!(x.weights, y.weights);
                assert_eq!(x.weights.len(), q + 1);
                assert!((x.weights.iter().sum::<f64>() - 1.0).abs() < 1e-12);
                assert_eq!(
                    x.output.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
                    y.output.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
                );
            }
            assert_eq!(a[0].output[0].to_bits(), (-0.0_f32).to_bits());
        }
        full.rows[0][0] = f32::NAN;
        assert_eq!(
            m.infer(&full, Arm::Mor).unwrap_err(),
            MemoryError::NonFinite
        );
    }
}

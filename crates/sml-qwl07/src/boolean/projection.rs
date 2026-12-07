//! QWL-07B2 — Boolean / ternary projections of 2 048-wide hidden states.
//!
//! Seven encodings are compared on the same vectors. Each produces a
//! *signature* in `{-1, 0, +1}` (used for discrimination) and a dense
//! *reconstruction* (used for reconstruction loss), with an exact payload
//! size in bits:
//!
//! | Kind | Signature | Payload |
//! |---|---|---|
//! | `Sign` | `sign(x)` | d bits + f32 scale |
//! | `AdaptiveThreshold` | `sign(x - median)` (fitted) | d bits |
//! | `LearnedPcaSign` | `sign(Q^T (x - mean))`, Q fitted by subspace iteration | r bits |
//! | `Gf2Mixed` | `L · sign_bits(x)` over GF(2), L invertible (native `Gf2LinearMap`) | d bits |
//! | `SbgHadamard` | SBG V masked by M (native `SemanticState`) | 2 d bits + f32 |
//! | `Ternary` | dead-zone ternary (0.7 mean abs) | 2 d bits + f32 |
//! | `SignPlusOutliers` | `sign(x)` | d bits + k × (u16 index + f32) |
//!
//! Low reconstruction error is not utility: discrimination is measured
//! separately (nearest-neighbour recall against a float cosine control and
//! nearest-centroid classification fitted on development data only).

use sml_core::{
    boolean_fourier::fwht_in_place,
    gf2::{Gf2LinearMap, Gf2Vector},
    ExecutionCounters,
};

use crate::assoc::sbg_index::{ProjectionKind, SbgProjector};
use crate::codec::SplitMix64;

/// Width required by the SBG Hadamard encoding (Qwen4 internal width).
pub const SBG_WIDTH: usize = 2048;

/// Encoding family.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectionFamily {
    Sign,
    AdaptiveThreshold,
    LearnedPcaSign { components: usize },
    Gf2Mixed { row_weight: usize },
    SbgHadamard,
    Ternary,
    SignPlusOutliers { kept: usize },
}

impl ProjectionFamily {
    #[must_use]
    pub fn label(self) -> String {
        match self {
            Self::Sign => "sign".into(),
            Self::AdaptiveThreshold => "adaptive-threshold".into(),
            Self::LearnedPcaSign { components } => format!("learned-pca-sign-r{components}"),
            Self::Gf2Mixed { row_weight } => format!("gf2-mixed-w{row_weight}"),
            Self::SbgHadamard => "sbg-hadamard-vm".into(),
            Self::Ternary => "ternary".into(),
            Self::SignPlusOutliers { kept } => format!("sign+outliers-k{kept}"),
        }
    }

    /// True when the family needs [`Projection::fit`] on development data.
    #[must_use]
    pub const fn needs_fit(self) -> bool {
        matches!(self, Self::AdaptiveThreshold | Self::LearnedPcaSign { .. })
    }
}

/// One encoded vector.
#[derive(Debug, Clone, PartialEq)]
pub struct Encoded {
    pub signature: Vec<i8>,
    pub reconstruction: Vec<f32>,
    pub payload_bits: u64,
}

#[derive(Debug, Clone)]
enum State {
    Sign,
    Adaptive {
        thresholds: Vec<f32>,
        scales: Vec<f32>,
    },
    Pca {
        mean: Vec<f32>,
        basis: Vec<Vec<f32>>,
        scales: Vec<f32>,
    },
    Gf2 {
        map: Gf2LinearMap,
        /// Row i of L as sorted indices `< i` (L = I + strictly lower part).
        lower: Vec<Vec<usize>>,
    },
    Sbg(Box<SbgProjector<SBG_WIDTH>>),
    Ternary,
    Outliers {
        kept: usize,
    },
}

/// A configured projection.
#[derive(Debug, Clone)]
pub struct Projection {
    family: ProjectionFamily,
    dim: usize,
    state: State,
    counters: ExecutionCounters,
}

fn mean_abs(x: &[f32]) -> f32 {
    (x.iter().map(|v| f64::from(v.abs())).sum::<f64>() / x.len().max(1) as f64) as f32
}

fn sign(v: f32) -> i8 {
    if v > 0.0 {
        1
    } else {
        -1
    }
}

impl Projection {
    pub fn new(family: ProjectionFamily, dim: usize, seed: u64) -> Result<Self, ProjectionError> {
        if dim == 0 || dim > u16::MAX as usize + 1 {
            return Err(ProjectionError::Geometry);
        }
        let state = match family {
            ProjectionFamily::Sign => State::Sign,
            ProjectionFamily::AdaptiveThreshold => State::Adaptive {
                thresholds: vec![0.0; dim],
                scales: vec![0.0; dim],
            },
            ProjectionFamily::LearnedPcaSign { components } => {
                if components == 0 || components > dim {
                    return Err(ProjectionError::Geometry);
                }
                State::Pca {
                    mean: Vec::new(),
                    basis: Vec::new(),
                    scales: Vec::new(),
                }
            }
            ProjectionFamily::Gf2Mixed { row_weight } => {
                let mut rng = SplitMix64::new(seed);
                let mut lower = Vec::with_capacity(dim);
                let mut rows = Vec::with_capacity(dim);
                for i in 0..dim {
                    let mut idx: Vec<usize> = Vec::new();
                    for _ in 0..row_weight.min(i) {
                        let j = rng.below(i as u64) as usize;
                        if !idx.contains(&j) {
                            idx.push(j);
                        }
                    }
                    idx.sort_unstable();
                    let mut bits = vec![false; dim];
                    bits[i] = true;
                    for &j in &idx {
                        bits[j] = true;
                    }
                    rows.push(Gf2Vector::from_bits(&bits));
                    lower.push(idx);
                }
                State::Gf2 {
                    map: Gf2LinearMap::new(dim, rows).map_err(|_| ProjectionError::Geometry)?,
                    lower,
                }
            }
            ProjectionFamily::SbgHadamard => {
                if dim != SBG_WIDTH {
                    return Err(ProjectionError::Geometry);
                }
                State::Sbg(Box::new(
                    SbgProjector::new(ProjectionKind::Hadamard { seed }, dim, 0.5, 8)
                        .map_err(|_| ProjectionError::Geometry)?,
                ))
            }
            ProjectionFamily::Ternary => State::Ternary,
            ProjectionFamily::SignPlusOutliers { kept } => {
                if kept >= dim {
                    return Err(ProjectionError::Geometry);
                }
                State::Outliers { kept }
            }
        };
        Ok(Self {
            family,
            dim,
            state,
            counters: ExecutionCounters::default(),
        })
    }

    #[must_use]
    pub const fn family(&self) -> ProjectionFamily {
        self.family
    }

    #[must_use]
    pub const fn counters(&self) -> &ExecutionCounters {
        &self.counters
    }

    /// Fits data-dependent parameters on *development* vectors only.
    pub fn fit(&mut self, dev: &[Vec<f32>], seed: u64) -> Result<(), ProjectionError> {
        if dev.is_empty() || dev.iter().any(|x| x.len() != self.dim) {
            return Err(ProjectionError::Geometry);
        }
        let d = self.dim;
        match &mut self.state {
            State::Adaptive { thresholds, scales } => {
                for i in 0..d {
                    let mut col: Vec<f32> = dev.iter().map(|x| x[i]).collect();
                    col.sort_by(f32::total_cmp);
                    let t = col[col.len() / 2];
                    thresholds[i] = t;
                    scales[i] = (col.iter().map(|v| f64::from((v - t).abs())).sum::<f64>()
                        / col.len() as f64) as f32;
                }
                Ok(())
            }
            State::Pca {
                mean,
                basis,
                scales,
            } => {
                let ProjectionFamily::LearnedPcaSign { components } = self.family else {
                    return Err(ProjectionError::Geometry);
                };
                let (m, q) = subspace_iteration(dev, components, 3, seed);
                let s = q
                    .iter()
                    .map(|qj| {
                        (dev.iter()
                            .map(|x| f64::from(dot_centered(x, &m, qj).abs()))
                            .sum::<f64>()
                            / dev.len() as f64) as f32
                    })
                    .collect();
                *mean = m;
                *basis = q;
                *scales = s;
                Ok(())
            }
            _ => Err(ProjectionError::NotFittable),
        }
    }

    /// Encodes one vector.
    pub fn encode(&mut self, x: &[f32]) -> Result<Encoded, ProjectionError> {
        if x.len() != self.dim {
            return Err(ProjectionError::Geometry);
        }
        if x.iter().any(|v| !v.is_finite()) {
            return Err(ProjectionError::NonFinite);
        }
        let d = self.dim as u64;
        Ok(match &self.state {
            State::Sign => {
                let s = mean_abs(x);
                let sig: Vec<i8> = x.iter().map(|&v| sign(v)).collect();
                Encoded {
                    reconstruction: sig.iter().map(|&b| s * f32::from(b)).collect(),
                    signature: sig,
                    payload_bits: d + 32,
                }
            }
            State::Adaptive { thresholds, scales } => {
                if scales.iter().all(|s| *s == 0.0) {
                    return Err(ProjectionError::NotFitted);
                }
                let sig: Vec<i8> = x.iter().zip(thresholds).map(|(v, t)| sign(v - t)).collect();
                Encoded {
                    reconstruction: sig
                        .iter()
                        .zip(thresholds.iter().zip(scales))
                        .map(|(&b, (t, s))| t + s * f32::from(b))
                        .collect(),
                    signature: sig,
                    payload_bits: d,
                }
            }
            State::Pca {
                mean,
                basis,
                scales,
            } => {
                if basis.is_empty() {
                    return Err(ProjectionError::NotFitted);
                }
                let sig: Vec<i8> = basis
                    .iter()
                    .map(|q| sign(dot_centered(x, mean, q)))
                    .collect();
                let mut rec = mean.clone();
                for ((q, s), &b) in basis.iter().zip(scales).zip(&sig) {
                    let c = s * f32::from(b);
                    for (r, qi) in rec.iter_mut().zip(q) {
                        *r += c * qi;
                    }
                }
                Encoded {
                    signature: sig,
                    reconstruction: rec,
                    payload_bits: basis.len() as u64,
                }
            }
            State::Gf2 { map, lower } => {
                let bits: Vec<bool> = x.iter().map(|&v| v > 0.0).collect();
                let y = map
                    .apply(&Gf2Vector::from_bits(&bits), &mut self.counters)
                    .map_err(|_| ProjectionError::Geometry)?;
                let ybits: Vec<bool> = (0..self.dim).map(|i| y.get(i).unwrap_or(false)).collect();
                // Exact inverse by forward substitution: b_i = y_i XOR sum b_j.
                let mut back = vec![false; self.dim];
                for i in 0..self.dim {
                    back[i] = lower[i].iter().fold(ybits[i], |acc, &j| acc ^ back[j]);
                }
                if back != bits {
                    return Err(ProjectionError::InverseMismatch);
                }
                let s = mean_abs(x);
                Encoded {
                    signature: ybits.iter().map(|&b| if b { 1 } else { -1 }).collect(),
                    reconstruction: back.iter().map(|&b| if b { s } else { -s }).collect(),
                    payload_bits: d + 32,
                }
            }
            State::Sbg(p) => {
                let st = p.project(x).map_err(|_| ProjectionError::Geometry)?;
                let raw = p.raw(x).map_err(|_| ProjectionError::Geometry)?;
                let mut sig = vec![0_i8; self.dim];
                let mut sum = 0.0;
                let mut n = 0_usize;
                for (i, s) in sig.iter_mut().enumerate() {
                    if st.meaning_mask.get(i).unwrap_or(false) {
                        *s = if st.value.get(i).unwrap_or(false) {
                            1
                        } else {
                            -1
                        };
                        sum += raw[i].abs();
                        n += 1;
                    }
                }
                let alpha = if n == 0 { 0.0 } else { sum / n as f64 };
                let mut t: Vec<f64> = sig.iter().map(|&s| alpha * f64::from(s)).collect();
                fwht_in_place(&mut t).map_err(|_| ProjectionError::Geometry)?;
                let norm = (self.dim as f64).sqrt();
                let rec = t
                    .iter()
                    .zip(p.hadamard_signs())
                    .zip(p.center())
                    .map(|((v, s), c)| (v / norm * s + c) as f32)
                    .collect();
                Encoded {
                    signature: sig,
                    reconstruction: rec,
                    payload_bits: 2 * d + 32,
                }
            }
            State::Ternary => {
                let delta = 0.7 * mean_abs(x);
                let sig: Vec<i8> = x
                    .iter()
                    .map(|&v| if v.abs() > delta { sign(v) } else { 0 })
                    .collect();
                let (sum, n) = x
                    .iter()
                    .filter(|v| v.abs() > delta)
                    .fold((0.0_f64, 0_usize), |(s, n), v| {
                        (s + f64::from(v.abs()), n + 1)
                    });
                let alpha = if n == 0 { 0.0 } else { (sum / n as f64) as f32 };
                Encoded {
                    reconstruction: sig.iter().map(|&b| alpha * f32::from(b)).collect(),
                    signature: sig,
                    payload_bits: 2 * d + 32,
                }
            }
            State::Outliers { kept } => {
                let mut order: Vec<usize> = (0..self.dim).collect();
                order.sort_by(|&a, &b| x[b].abs().total_cmp(&x[a].abs()).then(a.cmp(&b)));
                let keep = &order[..*kept];
                let mut is_kept = vec![false; self.dim];
                for &i in keep {
                    is_kept[i] = true;
                }
                let rest: Vec<f32> = (0..self.dim)
                    .filter(|&i| !is_kept[i])
                    .map(|i| x[i])
                    .collect();
                let s = mean_abs(&rest);
                let sig: Vec<i8> = x.iter().map(|&v| sign(v)).collect();
                Encoded {
                    reconstruction: (0..self.dim)
                        .map(|i| {
                            if is_kept[i] {
                                x[i]
                            } else {
                                s * f32::from(sig[i])
                            }
                        })
                        .collect(),
                    signature: sig,
                    payload_bits: d + 32 + *kept as u64 * 48,
                }
            }
        })
    }
}

fn dot_centered(x: &[f32], mean: &[f32], q: &[f32]) -> f32 {
    x.iter()
        .zip(mean)
        .zip(q)
        .map(|((a, m), b)| (a - m) * b)
        .sum()
}

/// Randomized subspace iteration on the centred data: returns the mean and
/// `r` orthonormal directions approximating the top principal subspace.
fn subspace_iteration(
    data: &[Vec<f32>],
    r: usize,
    iterations: usize,
    seed: u64,
) -> (Vec<f32>, Vec<Vec<f32>>) {
    let d = data[0].len();
    let n = data.len() as f32;
    let mut mean = vec![0.0_f32; d];
    for x in data {
        for (m, v) in mean.iter_mut().zip(x) {
            *m += v / n;
        }
    }
    let mut rng = SplitMix64::new(seed);
    let mut q: Vec<Vec<f32>> = (0..r)
        .map(|_| (0..d).map(|_| rng.normal() as f32).collect())
        .collect();
    orthonormalize(&mut q);
    for _ in 0..iterations {
        // q <- C q with C = Xc^T Xc, computed as Xc^T (Xc q).
        let proj: Vec<Vec<f32>> = data
            .iter()
            .map(|x| q.iter().map(|qj| dot_centered(x, &mean, qj)).collect())
            .collect();
        let mut next = vec![vec![0.0_f32; d]; r];
        for (x, p) in data.iter().zip(&proj) {
            for (j, pj) in p.iter().enumerate() {
                let row = &mut next[j];
                for ((o, v), m) in row.iter_mut().zip(x).zip(&mean) {
                    *o += pj * (v - m);
                }
            }
        }
        q = next;
        orthonormalize(&mut q);
    }
    (mean, q)
}

fn orthonormalize(q: &mut [Vec<f32>]) {
    for i in 0..q.len() {
        for j in 0..i {
            let (head, tail) = q.split_at_mut(i);
            let dot: f32 = tail[0].iter().zip(&head[j]).map(|(a, b)| a * b).sum();
            for (a, b) in tail[0].iter_mut().zip(&head[j]) {
                *a -= dot * b;
            }
        }
        let norm = q[i].iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-12);
        for v in &mut q[i] {
            *v /= norm;
        }
    }
}

/// Normalized signature similarity: `sum(a_i b_i) / sqrt(nnz(a) nnz(b))`.
#[must_use]
pub fn signature_similarity(a: &[i8], b: &[i8]) -> f64 {
    let dot: i64 = a
        .iter()
        .zip(b)
        .map(|(x, y)| i64::from(*x) * i64::from(*y))
        .sum();
    let na = a.iter().filter(|v| **v != 0).count() as f64;
    let nb = b.iter().filter(|v| **v != 0).count() as f64;
    if na == 0.0 || nb == 0.0 {
        0.0
    } else {
        dot as f64 / (na * nb).sqrt()
    }
}

/// Reconstruction metrics of one vector: (relative L2 error, cosine).
#[must_use]
pub fn reconstruction_metrics(x: &[f32], rec: &[f32]) -> (f64, f64) {
    let mut err = 0.0;
    let mut nx = 0.0;
    let mut nr = 0.0;
    let mut dot = 0.0;
    for (a, b) in x.iter().zip(rec) {
        let (a, b) = (f64::from(*a), f64::from(*b));
        err += (a - b).powi(2);
        nx += a * a;
        nr += b * b;
        dot += a * b;
    }
    (
        (err / nx.max(f64::MIN_POSITIVE)).sqrt(),
        dot / (nx * nr).sqrt().max(f64::MIN_POSITIVE),
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectionError {
    Geometry,
    NonFinite,
    NotFitted,
    NotFittable,
    InverseMismatch,
}

impl core::fmt::Display for ProjectionError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for ProjectionError {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::boolean::surrogate::{Surrogate, SurrogateSpec};

    fn data(dim: usize, n: usize, seed: u64) -> Vec<Vec<f32>> {
        let s = Surrogate::new(
            SurrogateSpec {
                dim,
                ..SurrogateSpec::qwen4_width()
            },
            7,
        );
        s.batch(n, seed).0
    }

    #[test]
    fn every_family_encodes_with_declared_payload_and_finite_output() {
        let dev = data(SBG_WIDTH, 64, 1);
        let x = &data(SBG_WIDTH, 1, 2)[0];
        for family in [
            ProjectionFamily::Sign,
            ProjectionFamily::AdaptiveThreshold,
            ProjectionFamily::LearnedPcaSign { components: 16 },
            ProjectionFamily::Gf2Mixed { row_weight: 2 },
            ProjectionFamily::SbgHadamard,
            ProjectionFamily::Ternary,
            ProjectionFamily::SignPlusOutliers { kept: 8 },
        ] {
            let mut p = Projection::new(family, SBG_WIDTH, 3).unwrap();
            if family.needs_fit() {
                assert_eq!(p.encode(x).unwrap_err(), ProjectionError::NotFitted);
                p.fit(&dev, 4).unwrap();
            } else {
                assert_eq!(p.fit(&dev, 4).unwrap_err(), ProjectionError::NotFittable);
            }
            let e = p.encode(x).unwrap();
            assert!(e.reconstruction.iter().all(|v| v.is_finite()), "{family:?}");
            assert!(e.payload_bits > 0);
            let (_, cos) = reconstruction_metrics(x, &e.reconstruction);
            assert!(cos > 0.3, "{family:?}: cos {cos}");
        }
    }

    #[test]
    fn gf2_mixing_is_exactly_invertible_but_breaks_hamming_locality() {
        let mut gf2 =
            Projection::new(ProjectionFamily::Gf2Mixed { row_weight: 3 }, 256, 1).unwrap();
        let mut plain = Projection::new(ProjectionFamily::Sign, 256, 1).unwrap();
        let x = &data(256, 1, 5)[0];
        let mut y = x.clone();
        for v in y.iter_mut().take(8) {
            *v = -*v; // flip 8 signs
        }
        let (g1, g2) = (gf2.encode(x).unwrap(), gf2.encode(&y).unwrap());
        let (p1, p2) = (plain.encode(x).unwrap(), plain.encode(&y).unwrap());
        assert_eq!(g1.reconstruction, p1.reconstruction);
        let diff = |a: &[i8], b: &[i8]| a.iter().zip(b).filter(|(u, v)| u != v).count();
        assert!(diff(&p1.signature, &p2.signature) <= 8);
        assert!(diff(&g1.signature, &g2.signature) > diff(&p1.signature, &p2.signature));
        assert!(gf2.counters().gf2_ops > 0);
    }

    #[test]
    fn outlier_preservation_reduces_reconstruction_error_on_massive_activations() {
        let x = &data(512, 1, 9)[0];
        let mut sign = Projection::new(ProjectionFamily::Sign, 512, 1).unwrap();
        let mut keep =
            Projection::new(ProjectionFamily::SignPlusOutliers { kept: 8 }, 512, 1).unwrap();
        let (e_sign, _) = reconstruction_metrics(x, &sign.encode(x).unwrap().reconstruction);
        let (e_keep, _) = reconstruction_metrics(x, &keep.encode(x).unwrap().reconstruction);
        assert!(e_keep < e_sign, "{e_keep} vs {e_sign}");
    }

    #[test]
    fn invalid_inputs_are_rejected() {
        assert!(Projection::new(ProjectionFamily::SbgHadamard, 512, 1).is_err());
        assert!(Projection::new(ProjectionFamily::LearnedPcaSign { components: 0 }, 8, 1).is_err());
        let mut p = Projection::new(ProjectionFamily::Sign, 4, 1).unwrap();
        assert_eq!(
            p.encode(&[1.0, f32::NAN, 0.0, 1.0]).unwrap_err(),
            ProjectionError::NonFinite
        );
        assert_eq!(p.encode(&[1.0]).unwrap_err(), ProjectionError::Geometry);
        assert!(
            (signature_similarity(&[1, -1, 0], &[1, -1, 1]) - 2.0 / 6.0_f64.sqrt()).abs() < 1e-12
        );
    }
}

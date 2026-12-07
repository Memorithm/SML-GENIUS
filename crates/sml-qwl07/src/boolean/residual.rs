//! QWL-07B3 — additive residual modules `h' = h + alpha * Delta(h)`.
//!
//! Safety properties enforced by construction and tested:
//!
//! * **strict neutrality**: `alpha == 0` or a disabled adapter returns a
//!   bit-identical copy of `h` without evaluating `Delta` at all;
//! * **amplitude bound**: `||alpha Delta|| <= max_ratio * ||h||` (scaled
//!   down and flagged when exceeded);
//! * **immediate disable**: an atomic kill switch usable through `&self`;
//! * **fail-closed numerics**: a non-finite correction is discarded and the
//!   input is returned unchanged (flagged).
//!
//! `Delta` families ([`DeltaKind`]):
//!
//! * `Anf` — native `sml_core::anf::AnfPolynomial`s evaluated on sign bits of
//!   selected coordinates; output j adds `(2 f_j(b) - 1) u_j`;
//! * `Gf2` — native `sml_core::gf2::Gf2LinearMap` on the same bits;
//! * `RandomControl` — input-independent random signs on the same directions
//!   (matched direction norm), the random control;
//! * `LinearLowRank` — conventional numeric control `sum_j (d_j . h) u_j`.
//!
//! Nothing here touches a production model: inputs are vectors handed in by
//! the caller (surrogates in this phase).

use std::sync::atomic::{AtomicBool, Ordering};

use sml_core::{
    anf::AnfPolynomial,
    gf2::{Gf2LinearMap, Gf2Vector},
    ExecutionCounters,
};

use crate::codec::{mix64, SplitMix64};

/// Correction family.
#[derive(Debug, Clone)]
pub enum DeltaKind {
    Anf {
        inputs: Vec<usize>,
        polynomials: Vec<AnfPolynomial>,
        directions: Vec<Vec<f32>>,
        /// Caller-declared bits describing the monomial supports (u16 per
        /// variable occurrence); `AnfPolynomial` does not expose them.
        structure_bits: u64,
    },
    Gf2 {
        inputs: Vec<usize>,
        map: Gf2LinearMap,
        directions: Vec<Vec<f32>>,
    },
    RandomControl {
        seed: u64,
        directions: Vec<Vec<f32>>,
    },
    LinearLowRank {
        down: Vec<Vec<f32>>,
        up: Vec<Vec<f32>>,
    },
}

impl DeltaKind {
    #[must_use]
    pub fn label(&self) -> &'static str {
        match self {
            Self::Anf { .. } => "anf",
            Self::Gf2 { .. } => "gf2",
            Self::RandomControl { .. } => "random-control",
            Self::LinearLowRank { .. } => "linear-lowrank",
        }
    }

    /// Parameter payload in bits (directions/weights as f32, ANF monomial
    /// variables as u16, GF(2) rows as bits).
    #[must_use]
    pub fn parameter_bits(&self) -> u64 {
        let dirs = |d: &Vec<Vec<f32>>| d.iter().map(|v| v.len() as u64 * 32).sum::<u64>();
        match self {
            Self::Anf {
                inputs,
                directions,
                structure_bits,
                ..
            } => inputs.len() as u64 * 16 + structure_bits + dirs(directions),
            Self::Gf2 {
                inputs, directions, ..
            } => {
                inputs.len() as u64 * 16
                    + (directions.len() * inputs.len()) as u64
                    + dirs(directions)
            }
            Self::RandomControl { directions, .. } => dirs(directions),
            Self::LinearLowRank { down, up } => dirs(down) + dirs(up),
        }
    }

    fn validate(&self, dim: usize) -> Result<(), ResidualError> {
        let check_dirs = |d: &[Vec<f32>]| {
            if d.iter()
                .any(|v| v.len() != dim || v.iter().any(|x| !x.is_finite()))
            {
                Err(ResidualError::Geometry)
            } else {
                Ok(())
            }
        };
        match self {
            Self::Anf {
                inputs,
                polynomials,
                directions,
                ..
            } => {
                if polynomials.len() != directions.len() || inputs.iter().any(|&i| i >= dim) {
                    return Err(ResidualError::Geometry);
                }
                check_dirs(directions)
            }
            Self::Gf2 {
                inputs, directions, ..
            } => {
                if inputs.iter().any(|&i| i >= dim) {
                    return Err(ResidualError::Geometry);
                }
                check_dirs(directions)
            }
            Self::RandomControl { directions, .. } => check_dirs(directions),
            Self::LinearLowRank { down, up } => {
                if down.len() != up.len() {
                    return Err(ResidualError::Geometry);
                }
                check_dirs(down)?;
                check_dirs(up)
            }
        }
    }

    /// Evaluates `Delta(h)` (no alpha, no bound).
    pub fn evaluate(
        &self,
        h: &[f32],
        counters: &mut ExecutionCounters,
    ) -> Result<Vec<f32>, ResidualError> {
        let mut out = vec![0.0_f32; h.len()];
        let mut add = |dir: &[f32], c: f32| {
            for (o, d) in out.iter_mut().zip(dir) {
                *o += c * d;
            }
        };
        match self {
            Self::Anf {
                inputs,
                polynomials,
                directions,
                ..
            } => {
                let bits: Vec<bool> = inputs.iter().map(|&i| h[i] > 0.0).collect();
                for (p, d) in polynomials.iter().zip(directions) {
                    let bit = p
                        .evaluate(&bits, counters)
                        .map_err(|_| ResidualError::Geometry)?;
                    add(d, if bit { 1.0 } else { -1.0 });
                }
            }
            Self::Gf2 {
                inputs,
                map,
                directions,
            } => {
                let bits: Vec<bool> = inputs.iter().map(|&i| h[i] > 0.0).collect();
                let y = map
                    .apply(&Gf2Vector::from_bits(&bits), counters)
                    .map_err(|_| ResidualError::Geometry)?;
                for (j, d) in directions.iter().enumerate() {
                    add(d, if y.get(j).unwrap_or(false) { 1.0 } else { -1.0 });
                }
            }
            Self::RandomControl { seed, directions } => {
                let mut rng = SplitMix64::new(mix64(*seed));
                for d in directions {
                    add(d, if rng.coin() { 1.0 } else { -1.0 });
                }
            }
            Self::LinearLowRank { down, up } => {
                for (dn, u) in down.iter().zip(up) {
                    let c: f32 = dn.iter().zip(h).map(|(a, b)| a * b).sum();
                    add(u, c);
                }
            }
        }
        Ok(out)
    }
}

/// Outcome of one application.
#[derive(Debug, Clone, PartialEq)]
pub struct Applied {
    pub output: Vec<f32>,
    /// True when the input was returned untouched without evaluating Delta.
    pub neutral: bool,
    pub clipped: bool,
    pub rejected_non_finite: bool,
    /// `||alpha Delta|| / ||h||` actually applied.
    pub applied_ratio: f64,
}

/// Bounded, switchable residual adapter.
#[derive(Debug)]
pub struct ResidualAdapter {
    dim: usize,
    alpha: f32,
    max_ratio: f32,
    enabled: AtomicBool,
    delta: DeltaKind,
    counters: ExecutionCounters,
}

/// Largest accepted alpha.
pub const ALPHA_MAX: f32 = 4.0;

impl ResidualAdapter {
    pub fn new(
        dim: usize,
        alpha: f32,
        max_ratio: f32,
        delta: DeltaKind,
    ) -> Result<Self, ResidualError> {
        if dim == 0 {
            return Err(ResidualError::Geometry);
        }
        if !alpha.is_finite() || !(0.0..=ALPHA_MAX).contains(&alpha) {
            return Err(ResidualError::Alpha);
        }
        if !max_ratio.is_finite() || max_ratio <= 0.0 || max_ratio > 1.0 {
            return Err(ResidualError::Bound);
        }
        delta.validate(dim)?;
        Ok(Self {
            dim,
            alpha,
            max_ratio,
            enabled: AtomicBool::new(true),
            delta,
            counters: ExecutionCounters::default(),
        })
    }

    /// Immediate disable (and re-enable) through a shared reference.
    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::SeqCst);
    }

    #[must_use]
    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::SeqCst)
    }

    #[must_use]
    pub const fn alpha(&self) -> f32 {
        self.alpha
    }

    #[must_use]
    pub const fn delta(&self) -> &DeltaKind {
        &self.delta
    }

    #[must_use]
    pub const fn counters(&self) -> &ExecutionCounters {
        &self.counters
    }

    pub fn apply(&mut self, h: &[f32]) -> Result<Applied, ResidualError> {
        if h.len() != self.dim {
            return Err(ResidualError::Geometry);
        }
        if h.iter().any(|v| !v.is_finite()) {
            return Err(ResidualError::NonFiniteInput);
        }
        let neutral = |rejected: bool| Applied {
            output: h.to_vec(),
            neutral: !rejected,
            clipped: false,
            rejected_non_finite: rejected,
            applied_ratio: 0.0,
        };
        if self.alpha == 0.0 || !self.is_enabled() {
            return Ok(neutral(false));
        }
        let delta = self.delta.evaluate(h, &mut self.counters)?;
        let h_norm = h.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>().sqrt();
        let d_norm = delta
            .iter()
            .map(|v| f64::from(*v).powi(2))
            .sum::<f64>()
            .sqrt()
            * f64::from(self.alpha);
        if !d_norm.is_finite() {
            return Ok(neutral(true));
        }
        let limit = f64::from(self.max_ratio) * h_norm;
        let (scale, clipped) = if d_norm > limit {
            (if d_norm > 0.0 { limit / d_norm } else { 0.0 }, true)
        } else {
            (1.0, false)
        };
        let coef = (f64::from(self.alpha) * scale) as f32;
        let output: Vec<f32> = h.iter().zip(&delta).map(|(a, d)| a + coef * d).collect();
        if output.iter().any(|v| !v.is_finite()) {
            return Ok(neutral(true));
        }
        Ok(Applied {
            output,
            neutral: false,
            clipped,
            rejected_non_finite: false,
            applied_ratio: if h_norm > 0.0 {
                d_norm * scale / h_norm
            } else {
                0.0
            },
        })
    }
}

/// Builds `count` random unit directions of width `dim` (deterministic).
#[must_use]
pub fn random_directions(dim: usize, count: usize, seed: u64) -> Vec<Vec<f32>> {
    let mut rng = SplitMix64::new(seed);
    (0..count)
        .map(|_| {
            let v: Vec<f64> = (0..dim).map(|_| rng.normal()).collect();
            let n = v.iter().map(|x| x * x).sum::<f64>().sqrt().max(1e-12);
            v.into_iter().map(|x| (x / n) as f32).collect()
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResidualError {
    Geometry,
    Alpha,
    Bound,
    NonFiniteInput,
}

impl core::fmt::Display for ResidualError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for ResidualError {}

#[cfg(test)]
mod tests {
    use super::*;
    use sml_core::anf::AnfMonomial;

    const D: usize = 64;

    fn anf_delta() -> DeltaKind {
        // f0 = x0 XOR x1 ; f1 = x2 AND x3
        let p0 = AnfPolynomial::new(
            4,
            false,
            vec![
                AnfMonomial::new(vec![0]).unwrap(),
                AnfMonomial::new(vec![1]).unwrap(),
            ],
        )
        .unwrap();
        let p1 = AnfPolynomial::new(4, false, vec![AnfMonomial::new(vec![2, 3]).unwrap()]).unwrap();
        DeltaKind::Anf {
            inputs: vec![0, 1, 2, 3],
            polynomials: vec![p0, p1],
            directions: random_directions(D, 2, 1),
            structure_bits: 3 * 16,
        }
    }

    fn h(seed: u64) -> Vec<f32> {
        let mut rng = SplitMix64::new(seed);
        (0..D).map(|_| rng.normal() as f32).collect()
    }

    #[test]
    fn alpha_zero_and_disabled_are_bit_identical_and_skip_delta() {
        let mut zero = ResidualAdapter::new(D, 0.0, 0.5, anf_delta()).unwrap();
        let mut x = h(1);
        x[5] = -0.0;
        x[6] = f32::MIN_POSITIVE / 2.0; // subnormal
        let out = zero.apply(&x).unwrap();
        assert!(out.neutral);
        assert_eq!(
            out.output.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            x.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
        );
        assert_eq!(zero.counters().anf_monomials, 0);

        let mut on = ResidualAdapter::new(D, 0.5, 0.5, anf_delta()).unwrap();
        assert!(!on.apply(&x).unwrap().neutral);
        on.set_enabled(false);
        let off = on.apply(&x).unwrap();
        assert!(off.neutral);
        assert_eq!(off.output, x);
        on.set_enabled(true);
        assert!(!on.apply(&x).unwrap().neutral);
    }

    #[test]
    fn amplitude_is_bounded_and_flagged() {
        let mut a = ResidualAdapter::new(D, ALPHA_MAX, 0.01, anf_delta()).unwrap();
        for s in 0..20 {
            let x = h(s);
            let out = a.apply(&x).unwrap();
            assert!(out.applied_ratio <= 0.01 + 1e-6, "{}", out.applied_ratio);
            assert!(out.clipped);
        }
    }

    #[test]
    fn anf_delta_follows_boolean_semantics() {
        let mut c = ExecutionCounters::default();
        let delta = anf_delta();
        let DeltaKind::Anf { directions, .. } = &delta else {
            unreachable!()
        };
        let mut x = vec![0.1_f32; D];
        x[0] = 1.0; // x0=1
        x[1] = -1.0; // x1=0 -> f0 = 1
        x[2] = 1.0;
        x[3] = -1.0; // f1 = 0
        let out = delta.evaluate(&x, &mut c).unwrap();
        for (i, o) in out.iter().enumerate() {
            let expected = directions[0][i] - directions[1][i];
            assert!((o - expected).abs() < 1e-6);
        }
        assert!(c.anf_monomials >= 3);
    }

    #[test]
    fn controls_have_matched_direction_norms_and_validation_holds() {
        let dirs = random_directions(D, 4, 2);
        let mut c = ExecutionCounters::default();
        let rnd = DeltaKind::RandomControl {
            seed: 3,
            directions: dirs.clone(),
        };
        let lin = DeltaKind::LinearLowRank {
            down: random_directions(D, 4, 5),
            up: dirs,
        };
        let x = h(9);
        assert_eq!(
            rnd.evaluate(&x, &mut c).unwrap(),
            rnd.evaluate(&h(10), &mut c).unwrap()
        );
        assert!(lin.evaluate(&x, &mut c).unwrap().iter().any(|v| *v != 0.0));
        assert!(ResidualAdapter::new(D, -1.0, 0.5, anf_delta()).is_err());
        assert!(ResidualAdapter::new(D, f32::NAN, 0.5, anf_delta()).is_err());
        assert!(ResidualAdapter::new(D, 1.0, 0.0, anf_delta()).is_err());
        assert!(ResidualAdapter::new(D + 1, 1.0, 0.5, anf_delta()).is_err());
        assert!(ResidualAdapter::new(2, 1.0, 0.5, anf_delta()).is_err());
        let mut a = ResidualAdapter::new(D, 1.0, 0.5, anf_delta()).unwrap();
        let mut bad = h(1);
        bad[0] = f32::INFINITY;
        assert_eq!(a.apply(&bad).unwrap_err(), ResidualError::NonFiniteInput);
    }
}

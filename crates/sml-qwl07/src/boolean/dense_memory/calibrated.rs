//! Residual-aware calibration of native Boolean attention distributions.
//! Teacher is used only in fit/evaluate, not in the frozen causal policy.
//! This is an experimental learner, not a QWLDBP01 checkpoint extension.
use super::{
    brier, output, teacher, validate, Arm, DenseMemory, Episode, MemoryError, Metrics, Prediction,
    Result, MAX_EPISODES, WIDTH,
};
use std::collections::BTreeSet;

const ARMS: [Arm; 3] = [Arm::Sign, Arm::Sbg, Arm::AnfSbg];
const GAMMAS: [f64; 6] = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0];
const BIASES: [f64; 5] = [-2.0, -1.0, 0.0, 1.0, 2.0];
const GROUPS: usize = 4;
const CANDIDATES: usize = 1 + ARMS.len() * GAMMAS.len() * BIASES.len();

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Policy {
    Mor,
    Fixed {
        arm: Arm,
        gamma: f64,
        self_bias: f64,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CalibrationLoss {
    pub queries: usize,
    pub brier: f64,
    pub mse: f64,
}

impl CalibrationLoss {
    fn observe(&mut self, weights: &[f64], value: &[f32], target: &[f64], reference: &[f32]) {
        self.queries += 1;
        self.brier += brier(weights, target);
        self.mse += value
            .iter()
            .zip(reference)
            .map(|(&a, &b)| (f64::from(a) - f64::from(b)).powi(2))
            .sum::<f64>()
            / WIDTH as f64;
    }

    fn mean(self) -> Self {
        if self.queries == 0 {
            return self;
        }
        Self {
            queries: self.queries,
            brier: self.brier / self.queries as f64,
            mse: self.mse / self.queries as f64,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct GroupReport {
    pub policy: Policy,
    pub baseline: CalibrationLoss,
    pub selected: CalibrationLoss,
}

#[derive(Debug, Clone)]
pub struct CalibratedMemory<const N: usize> {
    base: DenseMemory<N>,
    groups: [GroupReport; GROUPS],
}

fn group(q: usize) -> usize {
    match q {
        0..=4 => 0,
        5..=16 => 1,
        17..=32 => 2,
        _ => 3,
    }
}

fn candidates() -> Vec<Policy> {
    let mut p = Vec::with_capacity(CANDIDATES);
    p.push(Policy::Mor);
    for arm in ARMS {
        for gamma in GAMMAS {
            for self_bias in BIASES {
                p.push(Policy::Fixed {
                    arm,
                    gamma,
                    self_bias,
                });
            }
        }
    }
    p
}

// Scale existing log-probabilities and separately calibrate the self logit.
// Preserve masked zero mass exactly, including identity-only distributions.
// Gamma = 1 and bias = 0 are an exact identity path.
fn reweight(w: &[f64], gamma: f64, self_bias: f64) -> Vec<f64> {
    if gamma == 1.0 && self_bias == 0.0 {
        return w.to_vec();
    }
    let last = w.len() - 1;
    let logits: Vec<_> = w
        .iter()
        .enumerate()
        .map(|(i, &v)| {
            if v == 0.0 {
                f64::NEG_INFINITY
            } else {
                gamma * v.ln() + if i == last { self_bias } else { 0.0 }
            }
        })
        .collect();
    let max = logits.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let mut p: Vec<_> = logits.iter().map(|x| (x - max).exp()).collect();
    let total: f64 = p.iter().sum();
    for x in &mut p {
        *x /= total;
    }
    p
}

fn select(losses: &[CalibrationLoss]) -> usize {
    let baseline = losses[0];
    let mut best = 0;
    for (i, loss) in losses.iter().enumerate().skip(1) {
        if loss.queries == baseline.queries
            && loss.brier <= baseline.brier
            && loss.mse < losses[best].mse
        {
            best = i;
        }
    }
    best
}

fn page(arm: Arm) -> Result<usize> {
    match arm {
        Arm::Off => Ok(0),
        Arm::Sign => Ok(1),
        Arm::Sbg => Ok(2),
        Arm::AnfSbg => Ok(3),
        Arm::Mor => Err(MemoryError::Native),
    }
}

impl<const N: usize> CalibratedMemory<N> {
    /// Fit original native keys on TRAIN and choose a policy on ROUTE-CAL
    /// only. Optimize exact output MSE, constrained by aggregate Brier per
    /// prefix-length group. Unobserved groups retain original MOR.
    pub fn fit(train: &[Episode], route_cal: &[Episode]) -> Result<Self> {
        let base = DenseMemory::<N>::fit(train, route_cal)?;
        let policies = candidates();
        let mut losses = [[CalibrationLoss::default(); CANDIDATES]; GROUPS];
        for e in route_cal {
            let keys = base.encode(e)?;
            let mor = base.infer(e, Arm::Mor)?;
            for (q, pred) in mor.iter().enumerate().skip(1) {
                let target = teacher(&e.rows, q);
                let reference = output(&e.rows, q, &target);
                let group_losses = &mut losses[group(q)];
                group_losses[0].observe(&pred.weights, &pred.output, &target, &reference);
                let weights = ARMS.map(|a| base.weights(&keys, q, a));
                for (i, policy) in policies.iter().enumerate().skip(1) {
                    let Policy::Fixed {
                        arm,
                        gamma,
                        self_bias,
                    } = *policy
                    else {
                        return Err(MemoryError::Native);
                    };
                    let index = page(arm)? - 1;
                    let p = reweight(&weights[index], gamma, self_bias);
                    let value = output(&e.rows, q, &p);
                    group_losses[i].observe(&p, &value, &target, &reference);
                }
            }
        }
        if losses
            .iter()
            .flatten()
            .any(|l| !l.brier.is_finite() || !l.mse.is_finite())
        {
            return Err(MemoryError::NonFinite);
        }
        let groups = std::array::from_fn(|i| {
            let winner = select(&losses[i]);
            GroupReport {
                policy: policies[winner],
                baseline: losses[i][0].mean(),
                selected: losses[i][winner].mean(),
            }
        });
        Ok(Self { base, groups })
    }

    #[must_use]
    pub fn calibration(&self) -> &[GroupReport; GROUPS] {
        &self.groups
    }

    /// The frozen policy uses only packed native similarities, prefix length
    /// and fixed calibration coefficients. Values stay float, teacher absent.
    /// Disabling the policy preserves the original exact OFF path.
    pub fn infer(&self, e: &Episode, enabled: bool) -> Result<Vec<Prediction>> {
        if !enabled {
            return self.base.infer(e, Arm::Off);
        }
        let mut out = self.base.infer(e, Arm::Mor)?;
        let keys = self.base.encode(e)?;
        for (q, p) in out.iter_mut().enumerate().skip(1) {
            if let Policy::Fixed {
                arm,
                gamma,
                self_bias,
            } = self.groups[group(q)].policy
            {
                let w = reweight(&self.base.weights(&keys, q, arm), gamma, self_bias);
                *p = Prediction {
                    selected: arm,
                    output: output(&e.rows, q, &w),
                    weights: w,
                };
            }
        }
        Ok(out)
    }

    /// Frozen diagnostic, with the original teacher and MIX unchanged.
    pub fn evaluate(&self, episodes: &[Episode]) -> Result<Metrics> {
        if episodes.is_empty() || episodes.len() > MAX_EPISODES {
            return Err(MemoryError::Geometry);
        }
        let mut seen: BTreeSet<_> = self.base.fit_ids.clone();
        let mut loss = CalibrationLoss::default();
        let mut routes = [0; 4];
        for e in episodes {
            validate(e)?;
            if !seen.insert(e.id) {
                return Err(MemoryError::DuplicateEpisode);
            }
            for (q, p) in self.infer(e, true)?.iter().enumerate().skip(1) {
                let target = teacher(&e.rows, q);
                let reference = output(&e.rows, q, &target);
                loss.observe(&p.weights, &p.output, &target, &reference);
                routes[page(p.selected)?] += 1;
            }
        }
        let loss = loss.mean();
        if !loss.brier.is_finite() || !loss.mse.is_finite() {
            return Err(MemoryError::NonFinite);
        }
        Ok(Metrics {
            queries: loss.queries,
            distribution_brier: loss.brier,
            residual_mse: loss.mse,
            routes,
        })
    }

    pub fn baseline(&self, episodes: &[Episode]) -> Result<Metrics> {
        self.base.evaluate(episodes, Arm::Mor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn episode(id: u64) -> Episode {
        Episode {
            id,
            rows: (0..8)
                .map(|q| {
                    (0..WIDTH)
                        .map(|j| ((j * 17 + q * 31 + id as usize * 13) % 97) as f32 / 48.0 - 1.0)
                        .collect()
                })
                .collect(),
        }
    }

    #[test]
    fn stable_masked_reweight_and_exact_noop() {
        let w = [0.0, 0.25, 0.75];
        assert_eq!(reweight(&w, 1.0, 0.0), w);
        assert_eq!(reweight(&[0.0, 1.0], 2.0, -2.0), [0.0, 1.0]);
        for gamma in GAMMAS {
            for bias in BIASES {
                let p = reweight(&w, gamma, bias);
                assert_eq!(p[0], 0.0);
                assert!(p.iter().all(|x| x.is_finite() && *x >= 0.0));
                assert!((p.iter().sum::<f64>() - 1.0).abs() < 1e-12);
            }
        }
        assert!(reweight(&w, 1.0, 2.0)[2] > w[2]);
    }

    #[test]
    fn calibration_guard_and_empty_group() {
        let loss = |brier, mse| CalibrationLoss {
            queries: 3,
            brier,
            mse,
        };
        assert_eq!(
            select(&[loss(0.2, 0.3), loss(0.3, 0.1), loss(0.1, 0.2)]),
            2
        );
        assert_eq!(select(&[loss(0.2, 0.3), loss(0.3, 0.1)]), 0);
        assert_eq!(select(&[CalibrationLoss::default(); 2]), 0);
    }

    #[test]
    fn frozen_calibration_causal_and_off_exact() {
        let train = [episode(1)];
        let cal = [episode(2)];
        let model = CalibratedMemory::<64>::fit(&train, &cal).unwrap();
        for r in model.calibration() {
            assert!(r.selected.mse <= r.baseline.mse);
            assert!(r.selected.brier <= r.baseline.brier);
        }
        assert_eq!(model.calibration()[3].policy, Policy::Mor);
        let mut full = episode(3);
        full.rows[0][0] = -0.0;
        let mut prefix = full.clone();
        prefix.rows.truncate(4);
        for enabled in [false, true] {
            let a = model.infer(&full, enabled).unwrap();
            let b = model.infer(&prefix, enabled).unwrap();
            for (q, (x, y)) in a.iter().zip(&b).enumerate() {
                assert_eq!(x.selected, y.selected);
                assert_eq!(x.weights, y.weights);
                assert_eq!(x.weights.len(), q + 1);
                assert!(x
                    .output
                    .iter()
                    .zip(&y.output)
                    .all(|(a, b)| a.to_bits() == b.to_bits()));
                if !enabled {
                    assert!(x
                        .output
                        .iter()
                        .zip(&full.rows[q])
                        .all(|(a, b)| a.to_bits() == b.to_bits()));
                }
            }
        }
        let m = model.evaluate(&[full]).unwrap();
        assert_eq!(m.queries, 7);
        assert_eq!(m.routes.iter().sum::<usize>(), 7);
        assert!(matches!(
            model.evaluate(&train),
            Err(MemoryError::DuplicateEpisode)
        ));
        assert!(matches!(
            model.evaluate(&cal),
            Err(MemoryError::DuplicateEpisode)
        ));
        assert!(matches!(
            model.evaluate(&[episode(3), episode(3)]),
            Err(MemoryError::DuplicateEpisode)
        ));
    }
}

//! Offline per-query residual oracle. Never use teacher-informed choices in inference.
use super::{
    brier, output, teacher, validate, Arm, DenseMemory, Episode, MemoryError, MAX_EPISODES, WIDTH,
};

pub mod mixture;

const ARMS: [Arm; 4] = [Arm::Off, Arm::Sign, Arm::Sbg, Arm::AnfSbg];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Loss {
    pub brier: f64,
    pub mse: f64,
}

impl Loss {
    fn add(&mut self, other: Self) {
        self.brier += other.brier;
        self.mse += other.mse;
    }

    fn mean(self, n: usize) -> Self {
        Self {
            brier: self.brier / n as f64,
            mse: self.mse / n as f64,
        }
    }
}

#[derive(Clone, Debug)]
pub struct OracleReport {
    pub queries: usize,
    /// OFF, SIGN, SBG, ANF+SBG, in that order.
    pub fixed: [Loss; 4],
    pub mor: Loss,
    pub mse_oracle: Loss,
    /// Minimize MSE subject to per-query Brier <= frozen MOR Brier.
    pub constrained_oracle: Loss,
    pub mor_routes: [usize; 4],
    pub mse_routes: [usize; 4],
    pub constrained_routes: [usize; 4],
    pub strictly_improved_queries: usize,
}

fn mse(a: &[f32], b: &[f32]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(&x, &y)| (f64::from(x) - f64::from(y)).powi(2))
        .sum::<f64>()
        / WIDTH as f64
}

fn page(arm: Arm) -> Result<usize, MemoryError> {
    ARMS.iter()
        .position(|&a| a == arm)
        .ok_or(MemoryError::Native)
}

// Start from the deployed route: ties retain it. Strict improvements only.
fn best_route(losses: &[Loss; 4], baseline: usize, constrained: bool) -> usize {
    let mut best = baseline;
    for (i, loss) in losses.iter().enumerate() {
        if (!constrained || loss.brier <= losses[baseline].brier) && loss.mse < losses[best].mse {
            best = i;
        }
    }
    best
}

impl<const N: usize> DenseMemory<N> {
    /// Diagnostic lower bounds over the four frozen arms, not deployable policies.
    /// No fitting, changes to the learner, or per-query outputs escape this API.
    /// The caller must independently verify capture identity and split disjointness.
    pub fn residual_oracle(&self, episodes: &[Episode]) -> Result<OracleReport, MemoryError> {
        if episodes.is_empty() || episodes.len() > MAX_EPISODES {
            return Err(MemoryError::Geometry);
        }
        let mut seen = self.fit_ids.clone();
        for e in episodes {
            validate(e)?;
            if !seen.insert(e.id) {
                return Err(MemoryError::DuplicateEpisode);
            }
        }
        let mut r = OracleReport {
            queries: 0,
            fixed: [Loss::default(); 4],
            mor: Loss::default(),
            mse_oracle: Loss::default(),
            constrained_oracle: Loss::default(),
            mor_routes: [0; 4],
            mse_routes: [0; 4],
            constrained_routes: [0; 4],
            strictly_improved_queries: 0,
        };
        for e in episodes {
            let keys = self.encode(e)?;
            let mor = self.infer(e, Arm::Mor)?;
            for (q, prediction) in mor.iter().enumerate().skip(1) {
                let target = teacher(&e.rows, q);
                let reference = output(&e.rows, q, &target);
                let mut losses = [Loss::default(); 4];
                for (i, arm) in ARMS.into_iter().enumerate() {
                    let weights = self.weights(&keys, q, arm);
                    let value = output(&e.rows, q, &weights);
                    losses[i] = Loss {
                        brier: brier(&weights, &target),
                        mse: mse(&value, &reference),
                    };
                    if !losses[i].brier.is_finite() || !losses[i].mse.is_finite() {
                        return Err(MemoryError::NonFinite);
                    }
                    r.fixed[i].add(losses[i]);
                }
                let base = page(prediction.selected)?;
                let measured = Loss {
                    brier: brier(&prediction.weights, &target),
                    mse: mse(&prediction.output, &reference),
                };
                if measured != losses[base] {
                    return Err(MemoryError::Native);
                }
                let best = best_route(&losses, base, false);
                let safe = best_route(&losses, base, true);
                r.queries += 1;
                r.mor.add(measured);
                r.mse_oracle.add(losses[best]);
                r.constrained_oracle.add(losses[safe]);
                r.mor_routes[base] += 1;
                r.mse_routes[best] += 1;
                r.constrained_routes[safe] += 1;
                if losses[best].mse < measured.mse {
                    r.strictly_improved_queries += 1;
                }
            }
        }
        r.fixed = r.fixed.map(|x| x.mean(r.queries));
        r.mor = r.mor.mean(r.queries);
        r.mse_oracle = r.mse_oracle.mean(r.queries);
        r.constrained_oracle = r.constrained_oracle.mean(r.queries);
        Ok(r)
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
    fn exact_choice_and_brier_constraint() {
        let losses = [
            Loss {
                brier: 0.1,
                mse: 0.5,
            },
            Loss {
                brier: 0.4,
                mse: 0.1,
            },
            Loss {
                brier: 0.1,
                mse: 0.2,
            },
            Loss {
                brier: 0.2,
                mse: 0.3,
            },
        ];
        assert_eq!(best_route(&losses, 3, false), 1);
        assert_eq!(best_route(&losses, 3, true), 2);
        assert_eq!(best_route(&[Loss::default(); 4], 3, false), 3);
    }

    #[test]
    fn frozen_oracle_matches_existing_evaluation() {
        let train = [episode(1)];
        let cal = [episode(2)];
        let dev = [episode(3), episode(4)];
        let model = DenseMemory::<64>::fit(&train, &cal).unwrap();
        let r = model.residual_oracle(&dev).unwrap();
        assert_eq!(r.queries, 14);
        for (i, arm) in ARMS.into_iter().enumerate() {
            let m = model.evaluate(&dev, arm).unwrap();
            assert_eq!(r.fixed[i].brier, m.distribution_brier);
            assert_eq!(r.fixed[i].mse, m.residual_mse);
            assert!(r.mse_oracle.mse <= r.fixed[i].mse);
        }
        let m = model.evaluate(&dev, Arm::Mor).unwrap();
        assert_eq!(r.mor.brier, m.distribution_brier);
        assert_eq!(r.mor.mse, m.residual_mse);
        assert_eq!(r.mor_routes, m.routes);
        assert!(r.mse_oracle.mse <= r.constrained_oracle.mse);
        assert!(r.constrained_oracle.mse <= r.mor.mse);
        assert!(r.constrained_oracle.brier <= r.mor.brier);
        assert_eq!(r.mse_routes.iter().sum::<usize>(), r.queries);
        assert_eq!(r.constrained_routes.iter().sum::<usize>(), r.queries);
        assert!(matches!(
            model.residual_oracle(&train),
            Err(MemoryError::DuplicateEpisode)
        ));
        assert!(matches!(
            model.residual_oracle(&cal),
            Err(MemoryError::DuplicateEpisode)
        ));
        assert!(matches!(
            model.residual_oracle(&[episode(3), episode(3)]),
            Err(MemoryError::DuplicateEpisode)
        ));
        assert!(matches!(
            model.residual_oracle(&[]),
            Err(MemoryError::Geometry)
        ));
        let mut invalid = episode(5);
        invalid.rows[0][0] = f32::NAN;
        assert!(matches!(
            model.residual_oracle(&[invalid]),
            Err(MemoryError::NonFinite)
        ));
    }
}

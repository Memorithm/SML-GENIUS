//! Offline four-arm convex mixture search. No teacher-based inference policy.
//! The simplex grid and analytic pair proposals use rounded arm residuals
//! as a surrogate; all reported candidates are replayed through output().
use super::{
    brier, mse, output, page, teacher, validate, Arm, DenseMemory, Episode, Loss, MemoryError,
    ARMS, MAX_EPISODES,
};
const GRID: usize = 16;
type Mix = [f64; 4];
type Gram = [[f64; 4]; 4];

#[derive(Clone, Debug)]
pub struct MixtureReport {
    pub queries: usize,
    pub mor: Loss,
    pub discrete: Loss,
    pub discrete_safe: Loss,
    pub mixture: Loss,
    pub mixture_safe: Loss,
    pub improved_queries: usize,
    pub safe_improved_queries: usize,
}

fn unit(i: usize) -> Mix {
    let mut x = [0.0; 4];
    x[i] = 1.0;
    x
}

fn gram(v: &[Vec<f64>; 4]) -> Gram {
    std::array::from_fn(|i| {
        std::array::from_fn(|j| v[i].iter().zip(&v[j]).map(|(a, b)| a * b).sum())
    })
}

fn quadratic(g: &Gram, x: &Mix) -> f64 {
    (0..4)
        .map(|i| (0..4).map(|j| x[i] * g[i][j] * x[j]).sum::<f64>())
        .sum()
}

fn pair_min(g: &Gram, i: usize, j: usize) -> f64 {
    let denominator = g[i][i] + g[j][j] - 2.0 * g[i][j];
    if denominator > 0.0 {
        ((g[i][i] - g[i][j]) / denominator).clamp(0.0, 1.0)
    } else if g[j][j] < g[i][i] {
        1.0
    } else {
        0.0
    }
}

fn pair(i: usize, j: usize, t: f64) -> Mix {
    let mut x = [0.0; 4];
    x[i] = 1.0 - t;
    x[j] = t;
    x
}

fn mixed_weights(weights: &[Vec<f64>; 4], x: &Mix) -> Vec<f64> {
    (0..weights[0].len())
        .map(|k| (0..4).map(|i| x[i] * weights[i][k]).sum())
        .collect()
}

fn actual_loss(
    rows: &[Vec<f32>],
    q: usize,
    weights: &[Vec<f64>; 4],
    x: &Mix,
    target: &[f64],
    reference: &[f32],
) -> Result<Loss, MemoryError> {
    let w = mixed_weights(weights, x);
    let loss = Loss {
        brier: brier(&w, target),
        mse: mse(&output(rows, q, &w), reference),
    };
    if !loss.brier.is_finite() || !loss.mse.is_finite() {
        return Err(MemoryError::NonFinite);
    }
    Ok(loss)
}

fn grid_candidates(g: &Gram, b: &Gram, cap: f64, start: Mix) -> (Mix, Mix) {
    let mut best = start;
    let mut safe = start;
    let mut best_score = quadratic(g, &start);
    let mut safe_score = best_score;
    for a in 0..=GRID {
        for c in 0..=GRID - a {
            for d in 0..=GRID - a - c {
                let x = [a, c, d, GRID - a - c - d].map(|v| v as f64 / GRID as f64);
                let score = quadratic(g, &x);
                if score < best_score {
                    best_score = score;
                    best = x;
                }
                if score < safe_score && quadratic(b, &x) <= cap {
                    safe_score = score;
                    safe = x;
                }
            }
        }
    }
    (best, safe)
}

fn consider(best: &mut Loss, safe: &mut Loss, candidate: Loss, cap: f64) {
    if candidate.mse < best.mse {
        *best = candidate;
    }
    if candidate.brier <= cap && candidate.mse < safe.mse {
        *safe = candidate;
    }
}

impl<const N: usize> DenseMemory<N> {
    /// Replays discrete arms, a 1/16 four-arm simplex grid shortlist and
    /// analytic pair proposals. Not a certified global continuous optimum.
    /// MOR is always a feasible fallback; reported Brier guard is exact.
    pub fn residual_mixture(&self, episodes: &[Episode]) -> Result<MixtureReport, MemoryError> {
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
        let mut r = MixtureReport {
            queries: 0,
            mor: Loss::default(),
            discrete: Loss::default(),
            discrete_safe: Loss::default(),
            mixture: Loss::default(),
            mixture_safe: Loss::default(),
            improved_queries: 0,
            safe_improved_queries: 0,
        };
        for e in episodes {
            let keys = self.encode(e)?;
            let mor = self.infer(e, Arm::Mor)?;
            for (q, pred) in mor.iter().enumerate().skip(1) {
                let target = teacher(&e.rows, q);
                let reference = output(&e.rows, q, &target);
                let weights = ARMS.map(|a| self.weights(&keys, q, a));
                let base = page(pred.selected)?;
                let baseline = Loss {
                    brier: brier(&pred.weights, &target),
                    mse: mse(&pred.output, &reference),
                };
                let mut best = baseline;
                let mut safe = baseline;
                for i in 0..4 {
                    let loss = actual_loss(&e.rows, q, &weights, &unit(i), &target, &reference)?;
                    if i == base && loss != baseline {
                        return Err(MemoryError::Native);
                    }
                    consider(&mut best, &mut safe, loss, baseline.brier);
                }
                r.discrete.add(best);
                r.discrete_safe.add(safe);
                // Surrogate Gram matrices in value and probability space.
                let residuals = std::array::from_fn(|i| {
                    output(&e.rows, q, &weights[i])
                        .iter()
                        .zip(&reference)
                        .map(|(&a, &b)| f64::from(a) - f64::from(b))
                        .collect()
                });
                let errors = std::array::from_fn(|i| {
                    weights[i].iter().zip(&target).map(|(a, b)| a - b).collect()
                });
                let g = gram(&residuals);
                let b = gram(&errors);
                let (x, y) = grid_candidates(&g, &b, baseline.brier, unit(base));
                for mix in [x, y] {
                    consider(
                        &mut best,
                        &mut safe,
                        actual_loss(&e.rows, q, &weights, &mix, &target, &reference)?,
                        baseline.brier,
                    );
                }
                for i in 0..4 {
                    for j in i + 1..4 {
                        // Continuous proposal for MSE; also propose the Brier
                        // minimizer and midpoint. Replay guards every candidate.
                        let t = pair_min(&g, i, j);
                        let u = pair_min(&b, i, j);
                        for v in [t, u, (t + u) * 0.5] {
                            let mix = pair(i, j, v);
                            consider(
                                &mut best,
                                &mut safe,
                                actual_loss(&e.rows, q, &weights, &mix, &target, &reference)?,
                                baseline.brier,
                            );
                        }
                    }
                }
                r.queries += 1;
                r.mor.add(baseline);
                r.mixture.add(best);
                r.mixture_safe.add(safe);
                if best.mse < baseline.mse {
                    r.improved_queries += 1;
                }
                if safe.mse < baseline.mse {
                    r.safe_improved_queries += 1;
                }
            }
        }
        r.mor = r.mor.mean(r.queries);
        r.discrete = r.discrete.mean(r.queries);
        r.discrete_safe = r.discrete_safe.mean(r.queries);
        r.mixture = r.mixture.mean(r.queries);
        r.mixture_safe = r.mixture_safe.mean(r.queries);
        Ok(r)
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::WIDTH;
    use super::*;

    #[test]
    fn cancellation_and_simplex() {
        let residuals = [vec![-1.0], vec![1.0], vec![3.0], vec![4.0]];
        let g = gram(&residuals);
        assert_eq!(pair_min(&g, 0, 1), 0.5);
        let (x, y) = grid_candidates(&g, &g, 1.0, unit(0));
        for z in [x, y] {
            assert_eq!(z.iter().sum::<f64>(), 1.0);
            assert!(z.iter().all(|v| *v >= 0.0));
            assert_eq!(quadratic(&g, &z), 0.0);
        }
        let zero = [[0.0; 4]; 4];
        assert_eq!(pair_min(&zero, 0, 1), 0.0);
    }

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
    fn mixture_replay_dominates_discrete_and_respects_brier() {
        let train = [episode(1)];
        let cal = [episode(2)];
        let dev = [episode(3), episode(4)];
        let model = DenseMemory::<64>::fit(&train, &cal).unwrap();
        let d = model.residual_oracle(&dev).unwrap();
        let m = model.residual_mixture(&dev).unwrap();
        assert_eq!(m.queries, d.queries);
        assert_eq!(m.mor, d.mor);
        assert_eq!(m.discrete, d.mse_oracle);
        assert_eq!(m.discrete_safe, d.constrained_oracle);
        assert!(m.mixture.mse <= m.discrete.mse);
        assert!(m.mixture_safe.mse <= m.discrete_safe.mse);
        assert!(m.mixture_safe.brier <= m.mor.brier);
        assert!(matches!(
            model.residual_mixture(&train),
            Err(MemoryError::DuplicateEpisode)
        ));
        assert!(matches!(
            model.residual_mixture(&cal),
            Err(MemoryError::DuplicateEpisode)
        ));
        assert!(matches!(
            model.residual_mixture(&[episode(3), episode(3)]),
            Err(MemoryError::DuplicateEpisode)
        ));
        assert!(matches!(
            model.residual_mixture(&[]),
            Err(MemoryError::Geometry)
        ));
    }
}

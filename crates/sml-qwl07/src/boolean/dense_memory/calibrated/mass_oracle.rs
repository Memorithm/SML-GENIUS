//! DBM-04D. Keep the calibrated conditional weights over earlier keys.
//! Only the frozen correction uses no teacher at inference. Projection and
//! teacher substitutions are diagnostics, never a source of model choices.
use super::super::MIX;
use super::{
    group, output, reweight, select, teacher, validate, CalibratedMemory, CalibrationLoss, Episode,
    MemoryError, Prediction, Result, GROUPS, MAX_EPISODES,
};

const BINS: usize = 4;
const CELLS: usize = GROUPS * BINS;
const OFFSETS: [f64; 9] = [0.0, -1.0, -0.5, -0.25, -0.125, 0.125, 0.25, 0.5, 1.0];
const MIN_OBSERVATIONS: usize = 8;

/// Split by prefix length and current-token probability of the frozen model.
/// Neither future tokens nor episode-wide statistics enter a decision.
fn cell(q: usize, weights: &[f64]) -> usize {
    let bin = (weights[q] * BINS as f64) as usize;
    BINS * group(q) + bin.min(BINS - 1)
}

#[derive(Debug)]
pub struct MassMemory<const N: usize> {
    model: CalibratedMemory<N>,
    biases: [f64; CELLS],
}

#[derive(Clone, Copy, Debug, Default)]
pub struct MassStats {
    pub baseline: CalibrationLoss,
    pub dynamic: CalibrationLoss,
    pub free: CalibrationLoss,
    pub safe: CalibrationLoss,
    pub teacher_history: CalibrationLoss,
    pub teacher_mass: CalibrationLoss,
    pub empty_past: usize,
    pub flat: usize,
    pub improved_free: usize,
    pub improved_safe: usize,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct MassReport {
    pub total: MassStats,
    pub groups: [MassStats; GROUPS],
}

impl MassStats {
    fn accumulate(&mut self, row: &Self) {
        let add = |a: &mut CalibrationLoss, b: CalibrationLoss| {
            a.queries += b.queries;
            a.brier += b.brier;
            a.mse += b.mse;
        };
        add(&mut self.baseline, row.baseline);
        add(&mut self.dynamic, row.dynamic);
        add(&mut self.free, row.free);
        add(&mut self.safe, row.safe);
        add(&mut self.teacher_history, row.teacher_history);
        add(&mut self.teacher_mass, row.teacher_mass);
        self.empty_past += row.empty_past;
        self.flat += row.flat;
        self.improved_free += row.improved_free;
        self.improved_safe += row.improved_safe;
    }

    fn finish(&mut self) -> Result<()> {
        for loss in [
            &mut self.baseline,
            &mut self.dynamic,
            &mut self.free,
            &mut self.safe,
            &mut self.teacher_history,
            &mut self.teacher_mass,
        ] {
            if !loss.brier.is_finite() || !loss.mse.is_finite() {
                return Err(MemoryError::NonFinite);
            }
            *loss = loss.mean();
        }
        Ok(())
    }
}

fn distribute(history: &[f64], mass: f64) -> Vec<f64> {
    let mut w = Vec::with_capacity(history.len() + 1);
    w.extend(history.iter().map(|p| p * mass));
    w.push(1.0 - mass);
    w
}

// For a fixed past distribution r, the pre-cast output is h + t*d.
// Project the actual f32 reference onto that segment in f64.
fn project(rows: &[Vec<f32>], r: &[f64], reference: &[f32]) -> Option<f64> {
    let current = &rows[r.len()];
    let (mut dot, mut norm) = (0.0, 0.0);
    for (j, (&x, &y)) in current.iter().zip(reference).enumerate() {
        let h = f64::from(x);
        let d = MIX
            * r.iter()
                .zip(rows)
                .map(|(p, row)| p * (f64::from(row[j]) - h))
                .sum::<f64>();
        dot += d * (f64::from(y) - h);
        norm += d * d;
    }
    if norm > 0.0 {
        Some((dot / norm).clamp(0.0, 1.0))
    } else {
        None
    }
}

// Brier(t) is a quadratic centered at c. Its sublevel interval at t0
// has endpoints t0 and 2*c-t0, up to floating-point rounding.
fn guarded_mass(r: &[f64], target: &[f64], t0: f64, best: f64) -> f64 {
    let dot = r.iter().zip(target).map(|(a, b)| a * b).sum::<f64>();
    let norm = 1.0 + r.iter().map(|a| a * a).sum::<f64>();
    let center = (1.0 - target[r.len()] + dot) / norm;
    let other = (2.0 * center - t0).clamp(0.0, 1.0);
    best.clamp(t0.min(other), t0.max(other))
}

fn diagnose_query(rows: &[Vec<f32>], q: usize, p: &Prediction, dynamic: &Prediction) -> MassStats {
    let target = teacher(rows, q);
    let reference = output(rows, q, &target);
    let measure = |w: &[f64], v: &[f32]| {
        let mut loss = CalibrationLoss::default();
        loss.observe(w, v, &target, &reference);
        loss
    };
    let score = |w: &[f64]| measure(w, &output(rows, q, w));
    let baseline = measure(&p.weights, &p.output);
    let mut row = MassStats {
        baseline,
        dynamic: measure(&dynamic.weights, &dynamic.output),
        free: baseline,
        safe: baseline,
        teacher_mass: baseline,
        teacher_history: baseline,
        ..MassStats::default()
    };
    let past = &p.weights[..q];
    let sum: f64 = past.iter().sum();
    if sum == 0.0 {
        row.empty_past = 1;
        return row;
    }
    let t0 = sum.min(1.0);
    let r: Vec<_> = past.iter().map(|x| x / sum).collect();
    let teacher_sum: f64 = target[..q].iter().sum();
    let history: Vec<_> = target[..q].iter().map(|x| x / teacher_sum).collect();
    // These two interventions are unconditional. Retain regressions.
    row.teacher_mass = score(&distribute(&r, teacher_sum.min(1.0)));
    row.teacher_history = score(&distribute(&history, t0));
    let Some(best) = project(rows, &r, &reference) else {
        row.flat = 1;
        return row;
    };
    let guarded = guarded_mass(&r, &target, t0, best);
    // Round through the actual f32 output and recheck the actual Brier.
    // Probe just inside the boundary in case equality rounded outwards.
    for t in [best, guarded, guarded + 1e-10 * (t0 - guarded)] {
        let candidate = score(&distribute(&r, t));
        if candidate.mse < row.free.mse {
            row.free = candidate;
        }
        if candidate.brier <= baseline.brier && candidate.mse < row.safe.mse {
            row.safe = candidate;
        }
    }
    row.improved_free = usize::from(row.free.mse < baseline.mse);
    row.improved_safe = usize::from(row.safe.mse < baseline.mse);
    row
}

impl<const N: usize> MassMemory<N> {
    /// Learn one additional self-logit offset per populated cell. Index zero
    /// is the unchanged DBM-04C policy and wins every tie or sparse cell.
    pub fn fit(train: &[Episode], route_cal: &[Episode]) -> Result<Self> {
        let model = CalibratedMemory::fit(train, route_cal)?;
        let mut losses = [[CalibrationLoss::default(); OFFSETS.len()]; CELLS];
        for e in route_cal {
            for (q, p) in model.infer(e, true)?.iter().enumerate().skip(1) {
                let target = teacher(&e.rows, q);
                let reference = output(&e.rows, q, &target);
                let bin = &mut losses[cell(q, &p.weights)];
                for (loss, offset) in bin.iter_mut().zip(OFFSETS) {
                    let w = reweight(&p.weights, 1.0, offset);
                    let value = output(&e.rows, q, &w);
                    loss.observe(&w, &value, &target, &reference);
                }
            }
        }
        let mut biases = [0.0; CELLS];
        for (bias, bin) in biases.iter_mut().zip(losses) {
            if bin
                .iter()
                .any(|x| !x.brier.is_finite() || !x.mse.is_finite())
            {
                return Err(MemoryError::NonFinite);
            }
            if bin[0].queries >= MIN_OBSERVATIONS {
                *bias = OFFSETS[select(&bin)];
            }
        }
        Ok(Self { model, biases })
    }

    pub fn base(&self) -> &CalibratedMemory<N> {
        &self.model
    }

    pub fn biases(&self) -> &[f64; CELLS] {
        &self.biases
    }

    /// Frozen prefix-only gate, with the same masks and conditional past
    /// proportions as the base policy. No teacher or oracle access.
    pub fn infer(&self, e: &Episode) -> Result<Vec<Prediction>> {
        let mut predictions = self.model.infer(e, true)?;
        for (q, p) in predictions.iter_mut().enumerate().skip(1) {
            let bias = self.biases[cell(q, &p.weights)];
            if bias != 0.0 {
                p.weights = reweight(&p.weights, 1.0, bias);
                p.output = output(&e.rows, q, &p.weights);
            }
        }
        Ok(predictions)
    }

    /// Aggregate offline diagnostics. No claim of an exact f32 optimum.
    /// Caller must also check disjoint capture identities and digests.
    pub fn diagnose(&self, episodes: &[Episode]) -> Result<MassReport> {
        if episodes.is_empty() || episodes.len() > MAX_EPISODES {
            return Err(MemoryError::Geometry);
        }
        let mut seen = self.model.base.fit_ids.clone();
        let mut report = MassReport::default();
        for e in episodes {
            validate(e)?;
            if !seen.insert(e.id) {
                return Err(MemoryError::DuplicateEpisode);
            }
            let base = self.model.infer(e, true)?;
            let dynamic = self.infer(e)?;
            for (q, (p, d)) in base.iter().zip(&dynamic).enumerate().skip(1) {
                let row = diagnose_query(&e.rows, q, p, d);
                report.total.accumulate(&row);
                report.groups[group(q)].accumulate(&row);
            }
        }
        report.total.finish()?;
        for stats in &mut report.groups {
            stats.finish()?;
        }
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Arm, WIDTH};
    use super::*;

    fn episode(id: u64) -> Episode {
        Episode {
            id,
            rows: (0..9)
                .map(|q| {
                    (0..WIDTH)
                        .map(|k| ((k * (q + 7) + id as usize) % 37) as f32 / 18.0 - 1.0)
                        .collect()
                })
                .collect(),
        }
    }

    #[test]
    fn analytic_projection_endpoints_and_guard() {
        let rows = vec![vec![1.0; WIDTH], vec![0.0; WIDTH]];
        let r = [1.0];
        for (value, mass) in [(-0.5, 0.0), (0.03125, 0.5), (2.0, 1.0)] {
            assert_eq!(project(&rows, &r, &[value; WIDTH]), Some(mass));
        }
        let target = [0.25, 0.75];
        assert_eq!(guarded_mass(&r, &target, 0.375, 0.0), 0.125);
        assert_eq!(guarded_mass(&r, &target, 0.375, 1.0), 0.375);
        assert_eq!(guarded_mass(&r, &target, 0.375, 0.25), 0.25);
        assert_eq!(distribute(&[0.5, 0.0, 0.5], 0.5), [0.25, 0.0, 0.25, 0.5]);
    }

    #[test]
    fn degenerate_paths_and_rounded_guard() {
        let mut e = episode(10);
        let predict = |rows: &[Vec<f32>], t| Prediction {
            selected: Arm::Sign,
            weights: vec![t, 1.0 - t],
            output: output(rows, 1, &[t, 1.0 - t]),
        };
        let p = predict(&e.rows, 0.0);
        let empty = diagnose_query(&e.rows, 1, &p, &p);
        assert_eq!(empty.empty_past, 1);
        assert_eq!(empty.free, empty.baseline);
        let p = predict(&e.rows, 1.0);
        let row = diagnose_query(&e.rows, 1, &p, &p);
        assert_eq!(row.improved_safe, 1);
        assert!(row.safe.brier <= row.baseline.brier);
        assert!(row.free.mse <= row.safe.mse);
        e.rows[1] = e.rows[0].clone();
        let p = predict(&e.rows, 0.5);
        let flat = diagnose_query(&e.rows, 1, &p, &p);
        assert_eq!(flat.flat, 1);
        assert_eq!(flat.safe, flat.baseline);
    }

    #[test]
    fn frozen_cells_preserve_prefix_and_reject_split_reuse() {
        let model = MassMemory::<64>::fit(&[episode(1)], &[episode(2)]).unwrap();
        assert_eq!(model.biases(), &[0.0; CELLS]);
        let full = episode(3);
        let report = model.diagnose(std::slice::from_ref(&full)).unwrap();
        assert_eq!(report.total.baseline.queries, 8);
        assert_eq!(report.total.baseline, report.total.dynamic);
        assert_eq!(report.groups[2].baseline.queries, 0);
        assert!(report.total.free.mse <= report.total.safe.mse);
        assert!(report.total.safe.mse <= report.total.baseline.mse);
        assert!(report.total.safe.brier <= report.total.baseline.brier);
        for invalid in [
            vec![episode(1)],
            vec![episode(2)],
            vec![episode(3), episode(3)],
        ] {
            assert_eq!(
                model.diagnose(&invalid).unwrap_err(),
                MemoryError::DuplicateEpisode
            );
        }
        let mut active = model;
        active.biases.fill(-0.25);
        let predictions = active.infer(&full).unwrap();
        let mut prefix = full.clone();
        prefix.rows.truncate(5);
        for (a, b) in active.infer(&prefix).unwrap().iter().zip(predictions) {
            assert_eq!(a.selected, b.selected);
            assert_eq!(a.weights, b.weights);
            assert_eq!(a.output, b.output);
        }
    }
}

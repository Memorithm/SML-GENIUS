//! QWL-DBM-04E: causal signed bit-plane keys, unmodified floating values.
//! Each block stores 64 symmetric quantized codes in two's complement.
//! Encoding, scaling, normalization and downstream mixing use floats.
//! No fitting or access to teacher scores in the inference path.
use super::super::{identity, softmax};
use super::{
    group, output, teacher, validate, CalibrationLoss, Episode, MemoryError, Result, GROUPS,
    MAX_EPISODES, WIDTH,
};
use std::collections::BTreeSet;

pub mod stream;

const LANES: usize = 64;
const _: () = assert!(WIDTH % LANES == 0);

#[derive(Debug)]
struct Block<const B: usize> {
    planes: [u64; B],
    scale: f64,
}

impl<const B: usize> Block<B> {
    fn pack(row: &[f32]) -> Self {
        debug_assert_eq!(row.len(), LANES);
        let limit = (1_i32 << (B - 1)) - 1;
        let peak = row.iter().map(|x| x.abs()).fold(0.0, f32::max);
        let scale = f64::from(peak) / f64::from(limit);
        let mut planes = [0; B];
        if scale > 0.0 {
            for (lane, &x) in row.iter().enumerate() {
                let code = (f64::from(x) / scale).round() as i32;
                for (i, plane) in planes.iter_mut().enumerate() {
                    *plane |= (((code >> i) & 1) as u64) << lane;
                }
            }
        }
        Self { planes, scale }
    }

    fn dot(&self, rhs: &Self) -> i32 {
        // Bound on sum of absolute contributions: 64 * (2^8 - 1)^2 < 2^23.
        let mut acc = 0;
        for (i, &a) in self.planes.iter().enumerate() {
            for (j, &b) in rhs.planes.iter().enumerate() {
                let term = ((a & b).count_ones() as i32) << (i + j);
                acc += if (i == B - 1) ^ (j == B - 1) {
                    -term
                } else {
                    term
                };
            }
        }
        acc
    }
}

struct Key<const B: usize> {
    blocks: Vec<Block<B>>,
    norm2: f64,
}

impl<const B: usize> Key<B> {
    fn encode(row: &[f32]) -> Self {
        let blocks: Vec<_> = row.chunks_exact(LANES).map(Block::pack).collect();
        let norm2 = blocks
            .iter()
            .map(|x| f64::from(x.dot(x)) * (x.scale * x.scale))
            .sum();
        Self { blocks, norm2 }
    }

    fn score(&self, other: &Self) -> f64 {
        let dot = self
            .blocks
            .iter()
            .zip(&other.blocks)
            .map(|(x, y)| f64::from(x.dot(y)) * (x.scale * y.scale))
            .sum::<f64>();
        self.normalize(other, dot)
    }

    fn normalize(&self, other: &Self, dot: f64) -> f64 {
        let eps = 1e-6 * WIDTH as f64;
        dot / ((self.norm2 + eps) * (other.norm2 + eps)).sqrt()
    }
}

#[derive(Debug)]
pub struct PlanePrediction {
    pub weights: Vec<f64>,
    pub output: Vec<f32>,
}

fn validate_precision<const B: usize>() -> Result<()> {
    if !matches!(B, 2 | 4 | 6 | 8) {
        return Err(MemoryError::Geometry);
    }
    Ok(())
}

/// B counts the sign plane. Disabled mode preserves the original f32 bits.
pub fn infer<const B: usize>(episode: &Episode, enabled: bool) -> Result<Vec<PlanePrediction>> {
    validate_precision::<B>()?;
    validate(episode)?;
    let mut keys = Vec::with_capacity(episode.rows.len());
    let mut predictions = Vec::with_capacity(episode.rows.len());
    for (q, row) in episode.rows.iter().enumerate() {
        let weights = if enabled {
            keys.push(Key::<B>::encode(row));
            let scores: Vec<_> = keys.iter().map(|k| Some(keys[q].score(k))).collect();
            softmax(&scores)
        } else {
            identity(q + 1)
        };
        predictions.push(PlanePrediction {
            output: output(&episode.rows, q, &weights),
            weights,
        });
    }
    Ok(predictions)
}

#[derive(Debug, Default)]
pub struct PlaneReport {
    pub total: CalibrationLoss,
    pub groups: [CalibrationLoss; GROUPS],
}

/// Offline only. Callers must verify split provenance before evaluation.
/// The policy itself is fixed, without a TRAIN or calibration split.
pub fn evaluate<const B: usize>(episodes: &[Episode]) -> Result<PlaneReport> {
    if episodes.is_empty() || episodes.len() > MAX_EPISODES {
        return Err(MemoryError::Geometry);
    }
    let mut report = PlaneReport::default();
    let mut seen = BTreeSet::new();
    for e in episodes {
        if !seen.insert(e.id) {
            return Err(MemoryError::DuplicateEpisode);
        }
        for (q, p) in infer::<B>(e, true)?.iter().enumerate().skip(1) {
            let target = teacher(&e.rows, q);
            let reference = output(&e.rows, q, &target);
            for loss in [&mut report.total, &mut report.groups[group(q)]] {
                loss.observe(&p.weights, &p.output, &target, &reference);
            }
        }
    }
    for loss in std::iter::once(&mut report.total).chain(&mut report.groups) {
        if !loss.mse.is_finite() || !loss.brier.is_finite() {
            return Err(MemoryError::NonFinite);
        }
        *loss = loss.mean();
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check_codes<const B: usize>() {
        let m = (1_i32 << (B - 1)) - 1;
        // Visit every representable symmetric pair in lane 63. Keep peak
        // fixed at m and cancel the two anchor products.
        for x in -m..=m {
            for y in -m..=m {
                let mut a = [0.0; LANES];
                let mut b = a;
                a[0] = m as f32;
                a[1] = m as f32;
                b[0] = m as f32;
                b[1] = -b[0];
                a[63] = x as f32;
                b[63] = y as f32;
                assert_eq!(Block::<B>::pack(&a).dot(&Block::pack(&b)), x * y);
            }
        }
        let a = Block::<B>::pack(&[-(m as f32); LANES]);
        assert_eq!(a.dot(&a), 64 * m * m);
    }

    #[test]
    fn exact_signed_products() {
        check_codes::<2>();
        check_codes::<4>();
        check_codes::<6>();
        check_codes::<8>();
    }

    fn episode() -> Episode {
        let mut rows: Vec<Vec<f32>> = (0..35)
            .map(|q| {
                (0..WIDTH)
                    .map(|k| (((q + 3) * k + q * 5) % 97) as f32 / 51.0 - 0.75)
                    .collect()
            })
            .collect();
        rows[0].fill(-0.0);
        rows[1][0] = f32::from_bits(1);
        rows[2][63] = -7.0;
        Episode { id: 1, rows }
    }

    fn check_inference<const B: usize>() {
        let mut e = episode();
        // Independent scalar reconstruction across blocks with distinct
        // peaks. This also checks the regularizer against the dense reference.
        let decode = |row: &[f32]| {
            let mut values = Vec::new();
            for block in row.chunks_exact(64) {
                let peak = block.iter().map(|x| x.abs()).fold(0.0, f32::max);
                let unit = f64::from(peak) / f64::from((1 << (B - 1)) - 1);
                for &x in block {
                    let v = if unit == 0.0 {
                        0.0
                    } else {
                        (f64::from(x) / unit).round() * unit
                    };
                    values.push(v as f32);
                }
            }
            values
        };
        let a = Key::<B>::encode(&e.rows[2]);
        for r in &e.rows[..5] {
            let expected = super::super::super::teacher_score(&decode(&e.rows[2]), &decode(r));
            assert!((a.score(&Key::encode(r)) - expected).abs() < 1e-7);
        }
        let full = infer::<B>(&e, true).unwrap();
        let off = infer::<B>(&e, false).unwrap();
        for (q, p) in full.iter().enumerate() {
            assert_eq!(p.weights.len(), q + 1);
            assert!((p.weights.iter().sum::<f64>() - 1.0).abs() < 1e-12);
            assert!(p.weights.iter().all(|w| w.is_finite() && *w >= 0.0));
            assert!(off[q]
                .output
                .iter()
                .zip(&e.rows[q])
                .all(|(x, y)| x.to_bits() == y.to_bits()));
        }
        assert_eq!(full[0].output[0].to_bits(), (-0.0_f32).to_bits());
        let report = evaluate::<B>(std::slice::from_ref(&e)).unwrap();
        assert_eq!(report.groups.map(|s| s.queries), [4, 12, 16, 2]);
        e.rows.truncate(18);
        for (a, b) in infer::<B>(&e, true).unwrap().iter().zip(full) {
            assert_eq!(a.weights, b.weights);
            assert!(a
                .output
                .iter()
                .zip(b.output)
                .all(|(x, y)| x.to_bits() == y.to_bits()));
        }
    }

    #[test]
    fn causal_with_exact_off_and_finite_zero_norm() {
        check_inference::<2>();
        check_inference::<4>();
        check_inference::<6>();
        check_inference::<8>();
    }

    #[test]
    fn reject_invalid_inputs() {
        let mut e = episode();
        assert_eq!(infer::<9>(&e, true).unwrap_err(), MemoryError::Geometry);
        assert_eq!(
            evaluate::<4>(&[e.clone(), e.clone()]).unwrap_err(),
            MemoryError::DuplicateEpisode
        );
        e.rows[0][2] = f32::INFINITY;
        assert_eq!(infer::<4>(&e, false).unwrap_err(), MemoryError::NonFinite);
        e.rows[0].pop();
        assert_eq!(infer::<4>(&e, true).unwrap_err(), MemoryError::Geometry);
    }
}

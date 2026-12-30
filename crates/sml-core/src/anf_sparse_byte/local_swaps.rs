//! Training-only, reversible two-wire gates on a byte readout.
//! See docs/LANGLANDS-ANF-01.md. Prefix bit 0 is the least significant bit.
use super::{CharAnfModel, ReadoutInput, SparseByteError, BYTE_BITS};
use crate::anf_local_incremental::{LOSS_SCALE, MAX_READOUT_FAN_IN};

type Bin = [u32; 2];

/// Reorder a TRAIN-fitted snapshot for sparse backoff at alpha 4, returning
/// the number of accepted swaps. Fit fresh [super::SparseByteReadouts] on
/// the same training data **after** this step. Old sparse tables use the old
/// address order. Keep the original snapshot when a paired control is needed.
///
/// Only the order changes. Full-address KT scores, recurrent state, active
/// input set and inference code are unchanged. No validation labels are read.
pub fn reorder_for_sparse_backoff(model: &mut CharAnfModel) -> Result<usize, SparseByteError> {
    validate(model)?;
    let mut accepted = 0;
    for (spec, counts) in model.readouts.iter_mut().zip(&mut model.counts) {
        let width = spec.inputs.len();
        if width < 2 {
            continue;
        }
        let mut levels = prefixes(counts, width);
        let mut best = loo(&levels, 0, 0, [0.0; 2]);
        for _ in 0..4 {
            let before = accepted;
            for low in (0..width - 1).rev() {
                let previous = occupied(&levels[low + 1]);
                swap(&mut levels, low);
                if occupied(&levels[low + 1]) <= previous {
                    let loss = loo(&levels, 0, 0, [0.0; 2]);
                    if loss < best {
                        spec.inputs.swap(low, low + 1);
                        best = loss;
                        accepted += 1;
                        continue;
                    }
                }
                swap(&mut levels, low); // involution, including the projected counts
            }
            if before == accepted {
                break;
            }
        }
        *counts = levels.pop().expect("full histogram");
    }
    Ok(accepted)
}

// Validate all eight heads before changing any. A common positive u32 total
// also bounds every projected count and the fixed-point loss per head.
fn validate(model: &CharAnfModel) -> Result<(), SparseByteError> {
    if model.readouts.len() != BYTE_BITS
        || model.counts.len() != BYTE_BITS
        || model.network.input_bits() != BYTE_BITS
    {
        return Err(SparseByteError::Shape);
    }
    let width = model.network.state_bits() + BYTE_BITS;
    let mut samples = None;
    for (b, (spec, bins)) in model.readouts.iter().zip(&model.counts).enumerate() {
        let k = spec.inputs.len();
        if spec.target != b || k > MAX_READOUT_FAN_IN || bins.len() != 1 << k {
            return Err(SparseByteError::Shape);
        }
        for (i, input) in spec.inputs.iter().enumerate() {
            let valid = match *input {
                ReadoutInput::Source(p) => p < width,
                ReadoutInput::Target(t) => t < b,
            };
            if !valid || spec.inputs[..i].contains(input) {
                return Err(SparseByteError::Shape);
            }
        }
        let n = bins
            .iter()
            .flatten()
            .copied()
            .try_fold(0u32, u32::checked_add);
        if !matches!(n, Some(1..)) || samples.is_some() && samples != n {
            return Err(SparseByteError::Shape);
        }
        samples = n;
    }
    Ok(())
}

fn occupied(bins: &[Bin]) -> usize {
    bins.iter().filter(|&&c| c != [0, 0]).count()
}

fn project(levels: &mut [Vec<Bin>], depth: usize) {
    let (parents, children) = levels.split_at_mut(depth + 1);
    let (zero, one) = children[0].split_at(1 << depth);
    for ((p, a), b) in parents[depth].iter_mut().zip(zero).zip(one) {
        *p = [a[0] + b[0], a[1] + b[1]];
    }
}

fn prefixes(counts: &[Bin], width: usize) -> Vec<Vec<Bin>> {
    let mut levels: Vec<_> = (0..width).map(|d| vec![[0, 0]; 1 << d]).collect();
    levels.push(counts.to_vec());
    for depth in (0..width).rev() {
        project(&mut levels, depth);
    }
    levels
}

// A pair at i,i+1 changes only the grouping at depth i+1. Deeper levels
// just rename 01 <-> 10; shallower levels see neither bit.
fn swap(levels: &mut [Vec<Bin>], low: usize) {
    let stride = 1 << low;
    for level in &mut levels[low + 2..] {
        for chunk in level.chunks_exact_mut(4 * stride) {
            let (left, right) = chunk.split_at_mut(2 * stride);
            left[stride..].swap_with_slice(&mut right[..stride]);
        }
    }
    project(levels, low + 1);
}

// Two simultaneous leave-one-out traversals, one per possible held-out
// label. Every sample in the same leaf with that label has the same score.
// For total n before removal, KT = (count[label] - 1/2) / n afterwards.
// Round per leaf and label to make tie-breaking invariant to traversal order.
fn loo(levels: &[Vec<Bin>], depth: usize, address: usize, mut p: [f64; 2]) -> i64 {
    let counts = levels[depth][address];
    let n = f64::from(counts[0] + counts[1]);
    if n == 0.0 {
        return 0;
    }
    let weight = if depth == 0 {
        1.0
    } else {
        (n - 1.0) / (n + 3.0)
    };
    for v in 0..2 {
        if counts[v] > 0 {
            let kt = (f64::from(counts[v]) - 0.5) / n;
            p[v] = weight * kt + (1.0 - weight) * p[v];
        }
    }
    if depth + 1 == levels.len() {
        return (0..2)
            .filter(|&v| counts[v] > 0)
            .map(|v| (-f64::from(counts[v]) * p[v].log2() * LOSS_SCALE).round() as i64)
            .sum();
    }
    loo(levels, depth + 1, address, p) + loo(levels, depth + 1, address | (1 << depth), p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anf_char::{evaluate, initial_network, pack_bytes, CharAnfConfig};
    use crate::anf_local_incremental::{count_readout, LaneData, ReadoutSpec, Trajectory};
    use crate::anf_sparse_byte::SparseByteReadouts;
    use crate::anf_sparse_readout::SparseBinaryReadout;

    #[test]
    fn projections_match_enumeration_and_swaps_are_involutions() {
        for width in 2..=8 {
            let counts: Vec<Bin> = (0..1 << width).map(|a| [a % 3, a / 3]).collect();
            let original = prefixes(&counts, width);
            for low in 0..width - 1 {
                let mut permuted = original.clone();
                swap(&mut permuted, low);
                for (d, level) in permuted.iter().enumerate() {
                    let mut expected = vec![[0, 0]; 1 << d];
                    for (a, c) in counts.iter().enumerate() {
                        let j = if (a >> low) & 3 == 1 || (a >> low) & 3 == 2 {
                            a ^ (3 << low)
                        } else {
                            a
                        };
                        let bin = &mut expected[j & ((1 << d) - 1)];
                        bin[0] += c[0];
                        bin[1] += c[1];
                    }
                    assert_eq!(*level, expected);
                }
                swap(&mut permuted, low);
                assert_eq!(permuted, original);
            }
        }
    }

    #[test]
    fn grouped_loss_matches_literal_leave_one_out_refits() {
        let rows = [0, 1, 0, 4, 2, 4, 5, 6, 1, 1, 3, 5, 7];
        let labels = [
            false, true, true, true, true, false, false, true, true, false, true, false, true,
        ];
        let mut counts = [[0u32; 2]; 8];
        let mut oracle = 0.0;
        for i in 0..rows.len() {
            let mut x = rows.to_vec();
            let mut y = labels.to_vec();
            let a = x.remove(i);
            let held = y.remove(i);
            counts[a as usize][usize::from(held)] += 1;
            let fit = SparseBinaryReadout::fit(&x, &y, 3).unwrap();
            let p = fit.predict_one(a).unwrap();
            oracle -= if held { p } else { 1.0 - p }.log2();
        }
        let score = loo(&prefixes(&counts, 3), 0, 0, [0.0; 2]);
        assert!((score as f64 - oracle * LOSS_SCALE).abs() <= rows.len() as f64 * 0.5);
        assert_eq!(
            loo(&prefixes(&[[0, 1], [0, 0]], 1), 0, 0, [0.0; 2]),
            LOSS_SCALE as i64
        );
    }

    fn fixture() -> (CharAnfModel, LaneData) {
        // Current source bit 1 determines the next MSB. Bit 0 is noise.
        let train = pack_bytes(&[0, 1, 2, 131, 128].repeat(64)).unwrap();
        let network = initial_network(&CharAnfConfig {
            lags: 1,
            free_gates: 0,
            ..Default::default()
        })
        .unwrap();
        let traj = Trajectory::simulate(&network, &train).unwrap();
        let n = network.state_bits();
        let readouts: Vec<_> = (0..BYTE_BITS)
            .map(|target| ReadoutSpec {
                target,
                inputs: if target == 0 {
                    vec![ReadoutInput::Source(n), ReadoutInput::Source(n + 1)]
                } else {
                    vec![ReadoutInput::Target(0)]
                },
            })
            .collect();
        let counts = readouts
            .iter()
            .map(|r| count_readout(r, &traj, &train))
            .collect();
        (
            CharAnfModel {
                network,
                readouts,
                counts,
            },
            train,
        )
    }

    #[test]
    fn optional_order_changes_sparse_predictions_but_preserves_full_addresses() {
        let (control, train) = fixture();
        let held = pack_bytes(&[4, 5, 6, 135, 132].repeat(64)).unwrap();
        let mut candidate = control.clone();
        assert_eq!(reorder_for_sparse_backoff(&mut candidate).unwrap(), 1);
        assert_eq!(candidate.network, control.network);
        assert_eq!(
            candidate.bits_read_per_token(),
            control.bits_read_per_token()
        );
        let mut replay = control.clone();
        reorder_for_sparse_backoff(&mut replay).unwrap();
        assert_eq!(candidate, replay);
        let traj = Trajectory::simulate(&candidate.network, &train).unwrap();
        for (r, table) in candidate.readouts.iter().zip(&candidate.counts) {
            assert_eq!(count_readout(r, &traj, &train), *table);
        }
        assert_eq!(
            evaluate(&control, &held, true).unwrap(),
            evaluate(&candidate, &held, true).unwrap()
        );
        let a = SparseByteReadouts::fit(&control, &train).unwrap();
        let b = SparseByteReadouts::fit(&candidate, &train).unwrap();
        assert_eq!(a.stored_contexts(), b.stored_contexts());
        let base = a.evaluate(&control, &held, true).unwrap();
        let changed = b.evaluate(&candidate, &held, true).unwrap();
        assert!(changed.bits_per_byte < base.bits_per_byte);
        assert!(changed.accuracy.is_finite());
    }

    #[test]
    fn refuses_growth_ties_and_malformed_heads_without_partial_mutation() {
        let (mut model, _) = fixture();
        for counts in [
            vec![[64, 0], [64, 0], [64, 0], [64, 0]], // equal score
            vec![[128, 0], [0, 0], [0, 128], [0, 0]], // better but one more context
        ] {
            model.counts[0] = counts;
            let before = model.clone();
            assert_eq!(reorder_for_sparse_backoff(&mut model).unwrap(), 0);
            assert_eq!(model, before);
        }
        for case in 0..7 {
            let (mut invalid, _) = fixture();
            match case {
                0 => invalid.readouts[7].inputs[0] = ReadoutInput::Target(7),
                1 => invalid.readouts[7].inputs[0] = ReadoutInput::Source(16),
                2 => invalid.counts[7][0] = [u32::MAX, 1],
                3 => invalid.counts[7].clear(),
                4 => invalid.readouts[7].target = 0,
                5 => invalid.readouts[0].inputs[0] = invalid.readouts[0].inputs[1],
                _ => invalid.counts[7][0] = [0, 0],
            }
            let before = invalid.clone();
            assert_eq!(
                reorder_for_sparse_backoff(&mut invalid),
                Err(SparseByteError::Shape)
            );
            assert_eq!(invalid, before);
        }
    }
}

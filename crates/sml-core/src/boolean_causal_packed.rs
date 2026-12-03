//! SML-BCD/11: packed recurrent intervention engine.
//! Lane zero is the reference; up to 63 remaining lanes are perturbations.
//! Preserve the scalar report exactly and count physical word-level gate calls
//! separately from logical evaluations. No wall-clock speed claim.

use crate::anf_local::LocalAnfNetwork;
use crate::boolean_causal_intervention::{
    validate, InterventionError, InterventionReport, SourceEffect, StepEffect,
};

pub const SOURCES_PER_BATCH: usize = 63;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackedReport {
    pub logical: InterventionReport,
    pub batches: usize,
    /// Number of invocations of native bit-sliced gates, not CPU instructions.
    pub word_gate_evaluations: u64,
}

pub fn intervene_packed(
    network: &LocalAnfNetwork,
    initial: &[bool],
    inputs: &[bool],
    sources: &[usize],
    logical_budget: u64,
) -> Result<PackedReport, InterventionError> {
    let gate_evaluations = validate(network, initial, inputs, sources, logical_budget)?;
    let width = network.state_bits();
    let batches = sources.len().div_ceil(SOURCES_PER_BATCH);
    let mut effects = Vec::with_capacity(sources.len());
    let mut next = vec![0_u64; width];
    let mut products = vec![0_u64; network.scratch_len()];
    let mut words = vec![0_u64; width + 1];

    for batch in sources.chunks(SOURCES_PER_BATCH) {
        for (word, &bit) in words.iter_mut().zip(initial) {
            *word = if bit { u64::MAX } else { 0 };
        }
        let mut batch_effects: Vec<_> = batch
            .iter()
            .enumerate()
            .map(|(lane, &source)| {
                words[source] ^= 1_u64 << (lane + 1);
                SourceEffect {
                    source,
                    steps: Vec::with_capacity(inputs.len()),
                }
            })
            .collect();
        for (index, &input) in inputs.iter().enumerate() {
            words[width] = if input { u64::MAX } else { 0 };
            network.step_lanes(&mut words, &mut next, &mut products);
            let output = network.readout().evaluate_lanes(&words, &mut products);
            let difference = |word: u64| word ^ 0_u64.wrapping_sub(word & 1);
            let readout_difference = difference(output);
            for (lane, effect) in batch_effects.iter_mut().enumerate() {
                let mask = 1_u64 << (lane + 1);
                let changed = words[..width]
                    .iter()
                    .enumerate()
                    .filter_map(|(i, &word)| (difference(word) & mask != 0).then_some(i))
                    .collect();
                effect.steps.push(StepEffect {
                    depth: index + 1,
                    changed,
                    readout_changed: readout_difference & mask != 0,
                });
            }
        }
        effects.extend(batch_effects);
    }
    Ok(PackedReport {
        logical: InterventionReport {
            width,
            horizon: inputs.len(),
            gate_evaluations,
            effects,
        },
        batches,
        word_gate_evaluations: batches as u64 * inputs.len() as u64 * (width as u64 + 1),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anf_local::LocalAnfGate;
    use crate::boolean_causal_intervention::{intervene, MAX_GATE_EVALUATIONS};

    fn fixture(width: usize) -> LocalAnfNetwork {
        // A nonlinear recurrent ring: next_i = previous_(i-1) XOR
        // (previous_i AND input), with a special single-bit case.
        let gates = (0..width)
            .map(|i| {
                if width == 1 {
                    LocalAnfGate::from_truth_table(
                        vec![i, width],
                        &[false, true, true, false],
                        width + 1,
                    )
                    .unwrap()
                } else {
                    let table: Vec<_> =
                        (0..8).map(|a| (a & 1 != 0) ^ (a & 6 == 6)).collect();
                    LocalAnfGate::from_truth_table(
                        vec![(i + width - 1) % width, i, width],
                        &table,
                        width + 1,
                    )
                    .unwrap()
                }
            })
            .collect();
        let readout =
            LocalAnfGate::from_truth_table(vec![0], &[false, true], width + 1).unwrap();
        LocalAnfNetwork::new(width, gates, readout).unwrap()
    }

    #[test]
    fn exact_scalar_parity_across_batch_boundaries() {
        for width in [1, 2, 63, 64, 65, 126, 127, 128, 256] {
            let network = fixture(width);
            let initial: Vec<_> = (0..width).map(|i| i % 3 == 0).collect();
            let sources: Vec<_> = (0..width).rev().collect();
            let inputs = [true, false, true, true, false];
            let scalar =
                intervene(&network, &initial, &inputs, &sources, MAX_GATE_EVALUATIONS).unwrap();
            let packed =
                intervene_packed(&network, &initial, &inputs, &sources, MAX_GATE_EVALUATIONS)
                    .unwrap();
            assert_eq!(packed.logical, scalar);
            assert_eq!(packed.batches, width.div_ceil(63));
            assert_eq!(
                packed.word_gate_evaluations,
                packed.batches as u64 * 5 * (width as u64 + 1)
            );
            assert!(packed.word_gate_evaluations <= scalar.gate_evaluations);
        }
    }

    #[test]
    fn identical_errors_and_budget_semantics() {
        let network = fixture(2);
        let initial = [false; 2];
        let inputs = [true, false];
        for (sources, budget) in [(&[0, 0][..], 100), (&[2][..], 100), (&[0][..], 11)] {
            let scalar = intervene(&network, &initial, &inputs, sources, budget);
            let packed = intervene_packed(&network, &initial, &inputs, sources, budget);
            assert_eq!(packed.map(|r| r.logical), scalar);
        }
    }
}

//! SML-BCD/15: exact sparse intervention propagation on frozen ANF circuits.
//! Unaffected gates reuse the shared baseline; only actual differences seed
//! the next cycle. An extinct perturbation cannot recur under identical inputs.

use crate::boolean_causal_intervention::{
    validate, InterventionError, InterventionReport, SourceEffect, StepEffect,
};
use crate::boolean_causal_topology::topology;
use sml_core::anf_local::LocalAnfNetwork;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SparseWork {
    pub baseline_gate_calls: u64,
    pub perturbed_state_gate_calls: u64,
    pub perturbed_readout_calls: u64,
    /// Reverse functional edges inspected, including duplicate targets.
    pub edge_visits: u64,
    /// State coordinates copied into the perturbed evaluation buffer.
    pub copied_coordinates: u64,
    /// Perturbed steps requiring no evaluation after exact extinction.
    pub extinct_steps: u64,
}

impl SparseWork {
    pub fn gate_calls(self) -> u64 {
        self.baseline_gate_calls + self.perturbed_state_gate_calls + self.perturbed_readout_calls
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SparseReport {
    pub logical: InterventionReport,
    pub work: SparseWork,
}

/// Same admission, ordering and complete logical report as the scalar oracle.
/// The logical budget is unchanged; sparse work counts are diagnostic, not
/// wall-clock estimates. Reverse adjacency is constructed once per call.
pub fn intervene_sparse(
    network: &LocalAnfNetwork,
    initial: &[bool],
    inputs: &[bool],
    sources: &[usize],
    logical_budget: u64,
) -> Result<SparseReport, InterventionError> {
    let gate_evaluations = validate(network, initial, inputs, sources, logical_budget)?;
    let width = network.state_bits();
    // Common validation already enforces the topology domain.
    let graph = topology(network).map_err(|_| InterventionError::StateWidth)?;
    let mut reverse = vec![Vec::new(); width];
    for (target, gate) in graph.state.iter().enumerate() {
        for &source in &gate.functional {
            if source < width {
                reverse[source].push(target);
            }
        }
    }
    let mut readout_support = vec![false; width];
    for &source in &graph.readout.functional {
        if source < width {
            readout_support[source] = true;
        }
    }

    let mut baseline = Vec::with_capacity(inputs.len() + 1);
    let mut outputs = Vec::with_capacity(inputs.len());
    baseline.push(initial.to_vec());
    for (t, &input) in inputs.iter().enumerate() {
        let (next, output) = network.step(&baseline[t], input);
        baseline.push(next);
        outputs.push(output);
    }
    let mut work = SparseWork {
        baseline_gate_calls: inputs.len() as u64 * (width as u64 + 1),
        ..SparseWork::default()
    };
    let mut buffer = vec![false; width + 1];
    let mut marked = vec![false; width];
    let mut affected = Vec::with_capacity(width);
    let mut effects = Vec::with_capacity(sources.len());
    for &source in sources {
        let mut changed = vec![source];
        let mut steps = Vec::with_capacity(inputs.len());
        for (t, &input) in inputs.iter().enumerate() {
            if changed.is_empty() {
                work.extinct_steps += (inputs.len() - t) as u64;
                steps.extend((t..inputs.len()).map(|i| StepEffect {
                    depth: i + 1,
                    changed: Vec::new(),
                    readout_changed: false,
                }));
                break;
            }
            // Deduplicate affected gates, without scanning all gate indices.
            affected.clear();
            for &coordinate in &changed {
                for &target in &reverse[coordinate] {
                    work.edge_visits += 1;
                    if !marked[target] {
                        marked[target] = true;
                        affected.push(target);
                    }
                }
            }
            affected.sort_unstable();
            let mut next_changed = Vec::new();
            if !affected.is_empty() {
                buffer[..width].copy_from_slice(&baseline[t]);
                buffer[width] = input;
                work.copied_coordinates += width as u64;
                for &coordinate in &changed {
                    buffer[coordinate] ^= true;
                }
                for &target in &affected {
                    marked[target] = false;
                    work.perturbed_state_gate_calls += 1;
                    if network.gates()[target].evaluate(&buffer) != baseline[t + 1][target] {
                        next_changed.push(target);
                    }
                }
            }
            // Readout consumes the NEXT state, not the previous state.
            let readout_changed = if next_changed.iter().any(|&i| readout_support[i]) {
                buffer[..width].copy_from_slice(&baseline[t + 1]);
                buffer[width] = input;
                work.copied_coordinates += width as u64;
                for &coordinate in &next_changed {
                    buffer[coordinate] ^= true;
                }
                work.perturbed_readout_calls += 1;
                network.readout().evaluate(&buffer) != outputs[t]
            } else {
                false
            };
            steps.push(StepEffect {
                depth: t + 1,
                changed: next_changed.clone(),
                readout_changed,
            });
            changed = next_changed;
        }
        effects.push(SourceEffect { source, steps });
    }
    Ok(SparseReport {
        logical: InterventionReport {
            width,
            horizon: inputs.len(),
            gate_evaluations,
            effects,
        },
        work,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::boolean_causal_intervention::{intervene, MAX_GATE_EVALUATIONS};
    use crate::boolean_causal_packed::intervene_packed;
    use sml_core::anf_local::LocalAnfGate;

    fn gate(inputs: Vec<usize>, table: &[bool], width: usize) -> LocalAnfGate {
        LocalAnfGate::from_truth_table(inputs, table, width).unwrap()
    }

    #[test]
    fn exact_cancellation_and_extinction_skip_future_calls() {
        // a'=0, b'=a, c'=a, d'=b XOR c; e'=0 but wired to a.
        let network = LocalAnfNetwork::new(
            5,
            vec![
                gate(vec![0], &[false, false], 6),
                gate(vec![0], &[false, true], 6),
                gate(vec![0], &[false, true], 6),
                gate(vec![1, 2], &[false, true, true, false], 6),
                gate(vec![0], &[false, false], 6),
            ],
            gate(vec![3], &[false, true], 6),
        )
        .unwrap();
        let initial = [false; 5];
        let inputs = [true, false, true, false];
        let report = intervene_sparse(&network, &initial, &inputs, &[0], 48).unwrap();
        assert_eq!(
            report.logical,
            intervene(&network, &initial, &inputs, &[0], 48).unwrap()
        );
        assert_eq!(report.work.baseline_gate_calls, 24);
        assert_eq!(report.work.perturbed_state_gate_calls, 3);
        assert_eq!(report.work.perturbed_readout_calls, 0);
        assert_eq!(report.work.edge_visits, 4);
        assert_eq!(report.work.copied_coordinates, 10);
        assert_eq!(report.work.extinct_steps, 2);
        assert_eq!(report.work.gate_calls(), 27);
    }

    #[test]
    fn topology_family_parity_with_scalar_and_packed() {
        for width in [8, 64, 128] {
            for family in 0..4 {
                let gates = (0..width)
                    .map(|i| {
                        let j = match family {
                            0 => (i + 1) % width,
                            1 => (i + width / 2) % width,
                            2 => (i / 4) * 4 + (i + 1) % 4,
                            _ => {
                                if i == 0 {
                                    1
                                } else {
                                    0
                                }
                            }
                        };
                        // Nonlinear dependency on j, i and current input.
                        let table: Vec<_> = (0..8).map(|a| (a & 1 != 0) ^ (a & 6 == 6)).collect();
                        gate(vec![j, i, width], &table, width + 1)
                    })
                    .collect();
                let network = LocalAnfNetwork::new(
                    width,
                    gates,
                    gate(vec![0, width - 1], &[false, true, true, false], width + 1),
                )
                .unwrap();
                let initial: Vec<_> = (0..width).map(|i| i % 3 == 0).collect();
                let inputs = [true, false, true, true, false, false, true];
                let sources: Vec<_> = (0..width).rev().collect();
                let sparse =
                    intervene_sparse(&network, &initial, &inputs, &sources, MAX_GATE_EVALUATIONS)
                        .unwrap();
                let scalar =
                    intervene(&network, &initial, &inputs, &sources, MAX_GATE_EVALUATIONS).unwrap();
                let packed =
                    intervene_packed(&network, &initial, &inputs, &sources, MAX_GATE_EVALUATIONS)
                        .unwrap();
                assert_eq!(sparse.logical, scalar);
                assert_eq!(sparse.logical, packed.logical);
                assert!(sparse.work.gate_calls() <= scalar.gate_evaluations);
            }
        }
    }

    #[test]
    fn validation_is_not_relaxed_by_sparse_work() {
        let network = LocalAnfNetwork::new(
            1,
            vec![gate(vec![0], &[false, false], 2)],
            gate(vec![0], &[false, true], 2),
        )
        .unwrap();
        assert_eq!(
            intervene_sparse(&network, &[false], &[true], &[0], 3),
            Err(InterventionError::Budget)
        );
        assert_eq!(
            intervene_sparse(&network, &[false], &[true], &[1], 4),
            Err(InterventionError::Source { index: 0 })
        );
    }
}

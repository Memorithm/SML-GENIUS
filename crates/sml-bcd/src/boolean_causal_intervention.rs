//! SML-BCD/3: paired interventions on a frozen native recurrent network.
//! Both trajectories start from identical state except for one flipped
//! coordinate and receive identical future inputs. No runtime mutation.
//! Results are context-specific total effects, not direct edge certificates.

use sml_core::anf_local::LocalAnfNetwork;

pub const MAX_STATE_BITS: usize = 256;
pub const MAX_HORIZON: usize = 1024;
pub const MAX_GATE_EVALUATIONS: u64 = 10_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InterventionError {
    StateWidth,
    InputWidth,
    Horizon,
    Source { index: usize },
    DuplicateSource { index: usize },
    Budget,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepEffect {
    /// One-based transition depth, not a token index.
    pub depth: usize,
    /// State coordinates whose values differ from the unmodified trajectory.
    pub changed: Vec<usize>,
    pub readout_changed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceEffect {
    pub source: usize,
    pub steps: Vec<StepEffect>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InterventionReport {
    pub width: usize,
    pub horizon: usize,
    /// Exact number of state and readout gate evaluations, not FLOPs.
    pub gate_evaluations: u64,
    pub effects: Vec<SourceEffect>,
}

/// Validate common scalar and packed intervention semantics and logical work.
pub(super) fn validate(
    network: &LocalAnfNetwork,
    initial: &[bool],
    inputs: &[bool],
    sources: &[usize],
    budget: u64,
) -> Result<u64, InterventionError> {
    let width = network.state_bits();
    if width == 0 || width > MAX_STATE_BITS || initial.len() != width {
        return Err(InterventionError::StateWidth);
    }
    if network.input_bits() != 1 {
        return Err(InterventionError::InputWidth);
    }
    if inputs.is_empty() || inputs.len() > MAX_HORIZON {
        return Err(InterventionError::Horizon);
    }
    if sources.is_empty() || sources.len() > width {
        return Err(InterventionError::Budget);
    }
    for (index, &source) in sources.iter().enumerate() {
        if source >= width {
            return Err(InterventionError::Source { index });
        }
        if sources[..index].contains(&source) {
            return Err(InterventionError::DuplicateSource { index });
        }
    }
    let gate_evaluations = (sources.len() as u64 + 1) * inputs.len() as u64 * (width as u64 + 1);
    if budget > MAX_GATE_EVALUATIONS || gate_evaluations > budget {
        return Err(InterventionError::Budget);
    }

    Ok(gate_evaluations)
}

/// Evaluate a shared reference trajectory and one trajectory per source.
/// Refuse the whole panel if the requested work exceeds its budget.
/// Only the single-input scalar semantics are currently supported.
pub fn intervene(
    network: &LocalAnfNetwork,
    initial: &[bool],
    inputs: &[bool],
    sources: &[usize],
    budget: u64,
) -> Result<InterventionReport, InterventionError> {
    let gate_evaluations = validate(network, initial, inputs, sources, budget)?;
    let width = network.state_bits();

    let mut baseline = Vec::with_capacity(inputs.len());
    let mut state = initial.to_vec();
    for &input in inputs {
        let (next, output) = network.step(&state, input);
        baseline.push((next.clone(), output));
        state = next;
    }

    let mut effects = Vec::with_capacity(sources.len());
    for &source in sources {
        let mut state = initial.to_vec();
        state[source] ^= true;
        let mut steps = Vec::with_capacity(inputs.len());
        for (index, (&input, (reference, readout))) in inputs.iter().zip(&baseline).enumerate() {
            let (next, output) = network.step(&state, input);
            let changed = next
                .iter()
                .zip(reference)
                .enumerate()
                .filter_map(|(i, (a, b))| (a != b).then_some(i))
                .collect();
            steps.push(StepEffect {
                depth: index + 1,
                changed,
                readout_changed: output != *readout,
            });
            state = next;
        }
        effects.push(SourceEffect { source, steps });
    }
    Ok(InterventionReport {
        width,
        horizon: inputs.len(),
        gate_evaluations,
        effects,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sml_core::anf_local::LocalAnfGate;

    fn gate(inputs: Vec<usize>, table: &[bool], width: usize) -> LocalAnfGate {
        LocalAnfGate::from_truth_table(inputs, table, width).unwrap()
    }

    #[test]
    fn branching_paths_cancel_at_second_depth() {
        // a'=0, b'=a, c'=a, d'=b XOR c.
        let gates = vec![
            gate(vec![0], &[false, false], 5),
            gate(vec![0], &[false, true], 5),
            gate(vec![0], &[false, true], 5),
            gate(vec![1, 2], &[false, true, true, false], 5),
        ];
        let readout = gate(vec![3], &[false, true], 5);
        let network = LocalAnfNetwork::new(4, gates, readout).unwrap();
        let original = network.clone();
        let initial = [false; 4];
        let report = intervene(&network, &initial, &[false; 3], &[0, 1], 45).unwrap();
        assert_eq!(report.gate_evaluations, 45);
        assert_eq!(report.effects[0].steps[0].changed, vec![1, 2]);
        assert!(report.effects[0].steps[1].changed.is_empty());
        assert!(!report.effects[0].steps[1].readout_changed);
        assert_eq!(report.effects[1].steps[0].changed, vec![3]);
        assert!(report.effects[1].steps[0].readout_changed);
        assert_eq!(network, original);
        assert_eq!(initial, [false; 4]);
    }

    #[test]
    fn conditional_feedback_depends_on_shared_input() {
        // s'=s AND x, readout=s'.
        let network = LocalAnfNetwork::new(
            1,
            vec![gate(vec![0, 1], &[false, false, false, true], 2)],
            gate(vec![0], &[false, true], 2),
        )
        .unwrap();
        let report = intervene(&network, &[false], &[true, true, false, true], &[0], 16).unwrap();
        let steps = &report.effects[0].steps;
        assert_eq!(steps[0].changed, vec![0]);
        assert_eq!(steps[1].changed, vec![0]);
        assert!(steps[2].changed.is_empty());
        assert!(steps[3].changed.is_empty());
        assert!(steps[1].readout_changed);
        assert!(!steps[3].readout_changed);
    }

    #[test]
    fn invalid_shape_and_budget_fail_closed() {
        let network = LocalAnfNetwork::new(
            1,
            vec![gate(vec![0], &[false, true], 2)],
            gate(vec![0], &[false, true], 2),
        )
        .unwrap();
        assert_eq!(
            intervene(&network, &[false], &[true], &[0], 3),
            Err(InterventionError::Budget)
        );
        assert_eq!(
            intervene(&network, &[false], &[true], &[1], 4),
            Err(InterventionError::Source { index: 0 })
        );
        assert_eq!(
            intervene(&network, &[], &[true], &[0], 4),
            Err(InterventionError::StateWidth)
        );
        assert_eq!(
            intervene(&network, &[false], &[], &[0], 4),
            Err(InterventionError::Horizon)
        );
    }
}

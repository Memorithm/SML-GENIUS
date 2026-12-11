//! SML-BCD/4: exact local functional graph and finite-horizon comparison.
//! Reachability is an upper bound on paired intervention effects, not their
//! prediction: nonlinear context and XOR cancellation can suppress paths.

use crate::boolean_causal_intervention::{
    intervene, InterventionError, InterventionReport, MAX_HORIZON, MAX_STATE_BITS,
};
use sml_core::anf_local::{LocalAnfGate, LocalAnfNetwork};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GateSupport {
    /// Source coordinates in [previous state, input] for state gates;
    /// [next state, input] for the readout gate.
    pub wired: Vec<usize>,
    pub functional: Vec<usize>,
}

fn support(gate: &LocalAnfGate) -> GateSupport {
    let mut mask = 0;
    for m in 1..gate.monomial_count() {
        if gate.coefficient(m) {
            mask |= m;
        }
    }
    GateSupport {
        wired: gate.inputs().to_vec(),
        functional: gate
            .inputs()
            .iter()
            .enumerate()
            .filter_map(|(i, &source)| (mask & (1 << i) != 0).then_some(source))
            .collect(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Topology {
    pub state: Vec<GateSupport>,
    pub readout: GateSupport,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TopologyError {
    Width,
    Intervention(InterventionError),
    ReachabilityViolation { source: usize, depth: usize },
}

impl From<InterventionError> for TopologyError {
    fn from(error: InterventionError) -> Self {
        Self::Intervention(error)
    }
}

/// A variable is essential iff it occurs in a nonzero canonical ANF term.
/// This exact local statement does not require sampled trajectories.
pub fn topology(network: &LocalAnfNetwork) -> Result<Topology, TopologyError> {
    if network.state_bits() > MAX_STATE_BITS || network.input_bits() != 1 {
        return Err(TopologyError::Width);
    }
    Ok(Topology {
        state: network.gates().iter().map(support).collect(),
        readout: support(network.readout()),
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DepthComparison {
    pub source: usize,
    pub depth: usize,
    pub structural_reachable: usize,
    pub functional_reachable: usize,
    pub observed_changed: usize,
    pub structural_readout_reachable: bool,
    pub functional_readout_reachable: bool,
    pub observed_readout_changed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopologyComparison {
    pub graph: Topology,
    pub interventions: InterventionReport,
    pub depths: Vec<DepthComparison>,
}

fn reaches(sources: &[usize], previous: &[bool]) -> bool {
    sources
        .iter()
        .any(|&source| previous.get(source).copied().unwrap_or(false))
}

fn advance(graph: &Topology, previous: &[bool], functional: bool) -> Vec<bool> {
    graph
        .state
        .iter()
        .map(|gate| {
            let sources = if functional {
                &gate.functional
            } else {
                &gate.wired
            };
            reaches(sources, previous)
        })
        .collect()
}

/// Compare structural and exact local-functional reachability against native
/// paired intervention results. Inputs are shared, so input coordinates never
/// seed reachability. Readout reads the new state at the same depth.
pub fn compare(
    network: &LocalAnfNetwork,
    initial: &[bool],
    inputs: &[bool],
    sources: &[usize],
    gate_budget: u64,
) -> Result<TopologyComparison, TopologyError> {
    let graph = topology(network)?;
    let interventions = intervene(network, initial, inputs, sources, gate_budget)?;
    let width = interventions.width;
    let mut depths = Vec::new();
    debug_assert!(interventions.horizon <= MAX_HORIZON);
    for effect in &interventions.effects {
        let mut wired = vec![false; width];
        wired[effect.source] = true;
        let mut functional = wired.clone();
        for step in &effect.steps {
            wired = advance(&graph, &wired, false);
            functional = advance(&graph, &functional, true);
            let wired_readout = reaches(&graph.readout.wired, &wired);
            let functional_readout = reaches(&graph.readout.functional, &functional);
            if functional.iter().zip(&wired).any(|(f, w)| *f && !*w)
                || step.changed.iter().any(|&i| !functional[i])
                || (functional_readout && !wired_readout)
                || (step.readout_changed && !functional_readout)
            {
                return Err(TopologyError::ReachabilityViolation {
                    source: effect.source,
                    depth: step.depth,
                });
            }
            depths.push(DepthComparison {
                source: effect.source,
                depth: step.depth,
                structural_reachable: wired.iter().filter(|&&b| b).count(),
                functional_reachable: functional.iter().filter(|&&b| b).count(),
                observed_changed: step.changed.len(),
                structural_readout_reachable: wired_readout,
                functional_readout_reachable: functional_readout,
                observed_readout_changed: step.readout_changed,
            });
        }
    }
    Ok(TopologyComparison {
        graph,
        interventions,
        depths,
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
    fn wired_functional_and_observed_are_distinct() {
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
        let report = compare(&network, &[false; 5], &[false; 2], &[0], 24).unwrap();
        assert_eq!(report.graph.state[4].wired, vec![0]);
        assert!(report.graph.state[4].functional.is_empty());
        assert_eq!(report.depths[0].structural_reachable, 4);
        assert_eq!(report.depths[0].functional_reachable, 2);
        assert_eq!(report.depths[0].observed_changed, 2);
        assert_eq!(report.depths[1].functional_reachable, 1);
        assert_eq!(report.depths[1].observed_changed, 0);
        assert!(report.depths[1].functional_readout_reachable);
        assert!(!report.depths[1].observed_readout_changed);
    }

    #[test]
    fn exhaustive_three_input_gate_support_matches_flip_oracle() {
        for truth in 0_u16..256 {
            let table: Vec<_> = (0..8).map(|i| truth & (1 << i) != 0).collect();
            let gate = gate(vec![0, 1, 2], &table, 3);
            let actual = support(&gate);
            for i in 0..3 {
                let expected = (0..8).any(|a| table[a] != table[a ^ (1 << i)]);
                assert_eq!(actual.functional.contains(&i), expected);
            }
        }
    }

    #[test]
    fn shared_input_masks_feedback_without_removing_functional_path() {
        let network = LocalAnfNetwork::new(
            1,
            vec![gate(vec![0, 1], &[false, false, false, true], 2)],
            gate(vec![0], &[false, true], 2),
        )
        .unwrap();
        let report = compare(&network, &[false], &[true, false, true], &[0], 12).unwrap();
        assert_eq!(report.graph.state[0].functional, vec![0, 1]);
        for (i, depth) in report.depths.iter().enumerate() {
            assert_eq!(depth.functional_reachable, 1);
            assert_eq!(depth.observed_changed, usize::from(i == 0));
        }
    }
}

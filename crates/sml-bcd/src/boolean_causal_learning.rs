//! SML-BCD/7: bounded native recurrent coefficient learning.
//!
//! Select one mutation using TRAIN alone, freeze it, then evaluate DEV once.
//! A rejected proposal is not retried on the same DEV panel by this API.
//! Caller must provide genuinely disjoint episodes and an untouched TEST.

use crate::boolean_causal_plasticity::{PlasticityError, PlasticityState, Proposal};
use crate::boolean_causal_pruning::Cost;
use sml_core::anf_local::LocalAnfNetwork;

pub const MAX_FLIPS: usize = 1024;
pub const MAX_PANEL_STEPS: usize = 4096;
pub const MAX_GATE_EVALUATIONS: u64 = 10_000_000;

#[derive(Debug, Clone, Copy)]
pub struct Lesson<'a> {
    pub initial: &'a [bool],
    pub inputs: &'a [bool],
    pub targets: &'a [bool],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mutation {
    /// State gate index, or state width for the readout gate.
    pub gate: usize,
    pub monomial: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub max_flips: usize,
    pub gate_budget: u64,
    pub max_input_reads: usize,
    pub max_coefficient_words: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LearningError {
    Shape,
    Panel,
    Budget,
    Plasticity(PlasticityError),
}

impl From<PlasticityError> for LearningError {
    fn from(error: PlasticityError) -> Self {
        Self::Plasticity(error)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    NoTrainImprovement,
    DevNotImproved,
    CostLimit,
    Accepted,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearningReport {
    pub decision: Decision,
    pub mutation: Option<Mutation>,
    pub attempted: usize,
    /// Whether all single-coefficient mutations were evaluated.
    pub complete: bool,
    pub train_before: usize,
    pub train_after: usize,
    pub dev_errors: Option<(usize, usize)>,
    pub serving_before: Cost,
    pub proposed_serving: Option<Cost>,
    pub gate_evaluations: u64,
}

pub(super) fn panel_steps(panel: &[Lesson<'_>], width: usize) -> Result<usize, LearningError> {
    if panel.is_empty() || panel.len() > MAX_PANEL_STEPS {
        return Err(LearningError::Panel);
    }
    let mut total = 0;
    for lesson in panel {
        if lesson.initial.len() != width
            || lesson.inputs.is_empty()
            || lesson.inputs.len() != lesson.targets.len()
            || lesson.inputs.len() > MAX_PANEL_STEPS - total
        {
            return Err(LearningError::Panel);
        }
        total += lesson.inputs.len();
    }
    Ok(total)
}

pub(super) fn errors(network: &LocalAnfNetwork, panel: &[Lesson<'_>]) -> usize {
    let mut count = 0;
    for lesson in panel {
        let mut state = lesson.initial.to_vec();
        for (&input, &target) in lesson.inputs.iter().zip(lesson.targets) {
            let (next, output) = network.step(&state, input);
            count += usize::from(output != target);
            state = next;
        }
    }
    count
}

pub(super) fn flipped(network: &LocalAnfNetwork, mutation: Mutation) -> LocalAnfNetwork {
    let mut candidate = network.clone();
    if mutation.gate < candidate.state_bits() {
        candidate.gates_mut()[mutation.gate].flip(mutation.monomial);
    } else {
        let mut readout = candidate.readout().clone();
        readout.flip(mutation.monomial);
        // Only a valid coefficient is flipped; source shape is unchanged.
        candidate
            .set_readout(readout)
            .expect("coefficient mutation preserves native wiring");
    }
    candidate
}

/// One TRAIN-selected mutation, then strict held-out improvement and
/// explicit serving-cost admission. No TEST access and no post-DEV search.
/// Work counts native gate evaluations only, not cloning or certification.
pub fn learn_once(
    state: &mut PlasticityState,
    train: &[Lesson<'_>],
    dev: &[Lesson<'_>],
    limits: Limits,
) -> Result<LearningReport, LearningError> {
    let network = state.training();
    let width = network.state_bits();
    if network.input_bits() != 1 {
        return Err(LearningError::Shape);
    }
    let train_steps = panel_steps(train, width)?;
    let dev_steps = panel_steps(dev, width)?;
    if limits.max_flips == 0
        || limits.max_flips > MAX_FLIPS
        || limits.gate_budget > MAX_GATE_EVALUATIONS
    {
        return Err(LearningError::Budget);
    }

    let total_flips = network.learned_bits();
    let attempted = total_flips.min(limits.max_flips);
    let per_step = width as u64 + 1;
    let train_work = (attempted as u64 + 1) * train_steps as u64 * per_step;
    let dev_work = 2 * dev_steps as u64 * per_step;
    if train_work + dev_work > limits.gate_budget {
        return Err(LearningError::Budget);
    }

    let baseline = errors(network, train);
    let mut best = baseline;
    let mut winner = None;
    let mut visited = 0;
    'search: for (gate, native) in network
        .gates()
        .iter()
        .chain(core::iter::once(network.readout()))
        .enumerate()
    {
        for monomial in 0..native.monomial_count() {
            if visited == attempted {
                break 'search;
            }
            visited += 1;
            let mutation = Mutation { gate, monomial };
            let candidate = flipped(network, mutation);
            let loss = errors(&candidate, train);
            if loss < best {
                best = loss;
                winner = Some(mutation);
            }
        }
    }

    let (_, serving_before) = state.costs();
    let mut report = LearningReport {
        decision: Decision::NoTrainImprovement,
        mutation: winner,
        attempted: visited,
        complete: visited == total_flips,
        train_before: baseline,
        train_after: best,
        dev_errors: None,
        serving_before,
        proposed_serving: None,
        gate_evaluations: train_work,
    };
    let Some(mutation) = winner else {
        return Ok(report);
    };
    let proposal: Proposal = state.stage(flipped(network, mutation))?;
    let (_, cost) = proposal.costs();
    report.proposed_serving = Some(cost);
    if cost.input_reads > limits.max_input_reads
        || cost.coefficient_words > limits.max_coefficient_words
    {
        report.decision = Decision::CostLimit;
        return Ok(report);
    }
    let dev_before = errors(state.serving(), dev);
    let dev_after = errors(proposal.serving(), dev);
    report.dev_errors = Some((dev_before, dev_after));
    report.gate_evaluations += dev_work;
    if dev_after >= dev_before {
        report.decision = Decision::DevNotImproved;
        return Ok(report);
    }
    state.commit(proposal)?;
    report.decision = Decision::Accepted;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sml_core::anf_local::LocalAnfGate;

    fn state() -> PlasticityState {
        // s'=s, readout=s. Input x is wired but dormant.
        let gate =
            LocalAnfGate::from_truth_table(vec![0, 1], &[false, true, false, true], 2).unwrap();
        let readout = LocalAnfGate::from_truth_table(vec![0], &[false, true], 2).unwrap();
        PlasticityState::new(LocalAnfNetwork::new(1, vec![gate], readout).unwrap()).unwrap()
    }

    fn limits() -> Limits {
        Limits {
            max_flips: 6,
            gate_budget: 1000,
            max_input_reads: 3,
            max_coefficient_words: 2,
        }
    }

    #[test]
    fn recurrent_parity_learning_reactivates_dormant_input() {
        let mut state = state();
        let train = [Lesson {
            initial: &[false],
            inputs: &[true, true, false, true],
            targets: &[true, false, false, true],
        }];
        let dev = [Lesson {
            initial: &[true],
            inputs: &[false, true, false, true],
            targets: &[true, false, false, true],
        }];
        let report = learn_once(&mut state, &train, &dev, limits()).unwrap();
        assert_eq!(report.decision, Decision::Accepted);
        assert_eq!(
            report.mutation,
            Some(Mutation {
                gate: 0,
                monomial: 2,
            })
        );
        assert_eq!(report.train_after, 0);
        assert_eq!(report.dev_errors, Some((2, 0)));
        assert_eq!(report.gate_evaluations, 72);
        assert!(report.complete);
        assert_eq!(state.generation(), 1);
        assert_eq!(state.serving().gates()[0].inputs(), &[0, 1]);
    }

    #[test]
    fn dev_rejection_and_cost_limit_leave_training_unchanged() {
        let train = [Lesson {
            initial: &[false],
            inputs: &[true, true, false, true],
            targets: &[true, false, false, true],
        }];
        let dev = [Lesson {
            initial: &[false],
            inputs: &[true, false, true],
            targets: &[false, false, false],
        }];
        let mut state = state();
        let snapshot = state.clone();
        let report = learn_once(&mut state, &train, &dev, limits()).unwrap();
        assert_eq!(report.decision, Decision::DevNotImproved);
        assert_eq!(state, snapshot);
        let mut tight = limits();
        tight.max_input_reads = 2;
        let report = learn_once(&mut state, &train, &dev, tight).unwrap();
        assert_eq!(report.decision, Decision::CostLimit);
        assert_eq!(report.dev_errors, None);
        assert_eq!(state, snapshot);
    }

    #[test]
    fn budget_is_checked_before_mutating() {
        let mut state = state();
        let snapshot = state.clone();
        let panel = [Lesson {
            initial: &[false],
            inputs: &[true],
            targets: &[true],
        }];
        let mut tight = limits();
        tight.gate_budget = 1;
        assert_eq!(
            learn_once(&mut state, &panel, &panel, tight),
            Err(LearningError::Budget)
        );
        assert_eq!(state, snapshot);
    }
}

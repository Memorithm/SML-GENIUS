//! SML-BCD/10: TRAIN-only immediate readout intervention ranking.
//! Rank is a heuristic, not a proof of long-horizon improvement. A fixed
//! exploration reserve retains low-score mutations, including dormant terms.

use crate::boolean_causal_intervention::MAX_STATE_BITS;
use crate::boolean_causal_joint_learning::{
    learn_ordered_once, JointLimits, JointReport, MAX_POOL,
};
use crate::boolean_causal_learning::{
    panel_steps, LearningError, Lesson, Mutation, MAX_GATE_EVALUATIONS,
};
use crate::boolean_causal_plasticity::PlasticityState;
use sml_core::anf_local::LocalAnfGate;

pub const MAX_RANK_VISITS: u64 = 10_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RankedMutation {
    pub mutation: Mutation,
    pub corrected: usize,
    pub harmed: usize,
    pub activated: usize,
}

impl RankedMutation {
    fn net(self) -> i64 {
        self.corrected as i64 - self.harmed as i64
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuidedReport {
    pub selected: Vec<RankedMutation>,
    pub exploration_slots: usize,
    pub ranking_gate_evaluations: u64,
    pub ranking_coefficient_visits: u64,
    pub joint: JointReport,
}

fn address(gate: &LocalAnfGate, state: &[bool], input: bool) -> usize {
    gate.inputs().iter().enumerate().fold(0, |a, (i, &source)| {
        let bit = state.get(source).copied().unwrap_or(input);
        a | (usize::from(bit) << i)
    })
}

/// Rank by net immediate correction of baseline readout errors under a
/// one-step coefficient intervention on an otherwise unchanged trajectory.
/// Reserve the final slots for distinct mutations in canonical order.
/// Ranking scans every coefficient, but does not roll out each mutation.
pub fn learn_guided_once(
    state: &mut PlasticityState,
    train: &[Lesson<'_>],
    dev: &[Lesson<'_>],
    limits: JointLimits,
    exploration: usize,
) -> Result<GuidedReport, LearningError> {
    let network = state.training();
    let width = network.state_bits();
    if width > MAX_STATE_BITS || network.input_bits() != 1 {
        return Err(LearningError::Shape);
    }
    let rows = panel_steps(train, width)?;
    let dev_rows = panel_steps(dev, width)?;
    let count = network.learned_bits();
    let pool_size = count.min(limits.pool);
    if limits.pool == 0
        || limits.pool > MAX_POOL
        || exploration == 0
        || exploration > pool_size
        || limits.max_trials < pool_size
        || limits.max_trials > crate::boolean_causal_learning::MAX_FLIPS
        || limits.gate_budget > MAX_GATE_EVALUATIONS
    {
        return Err(LearningError::Budget);
    }
    let visits = rows as u64 * count as u64;
    let ranking_work = rows as u64 * (width as u64 + 1);
    let pairs = (pool_size * (pool_size - 1) / 2).min(limits.max_trials - pool_size);
    let reserved =
        (1 + pool_size + pairs) as u64 * ranking_work + 2 * dev_rows as u64 * (width as u64 + 1);
    if visits > MAX_RANK_VISITS || ranking_work + reserved > limits.gate_budget {
        return Err(LearningError::Budget);
    }

    let readout = network.readout();
    let readout_table = readout.truth_table();
    let mut scores: Vec<_> = network
        .gates()
        .iter()
        .chain(core::iter::once(readout))
        .enumerate()
        .flat_map(|(gate, native)| {
            (0..native.monomial_count()).map(move |monomial| RankedMutation {
                mutation: Mutation { gate, monomial },
                corrected: 0,
                harmed: 0,
                activated: 0,
            })
        })
        .collect();
    for lesson in train {
        let mut previous = lesson.initial.to_vec();
        for (&input, &target) in lesson.inputs.iter().zip(lesson.targets) {
            let (next, output) = network.step(&previous, input);
            let out_address = address(readout, &next, input);
            let mut offset = 0;
            for (g, native) in network
                .gates()
                .iter()
                .chain(core::iter::once(readout))
                .enumerate()
            {
                let (local, effect) = if g == width {
                    (out_address, true)
                } else {
                    let local = address(native, &previous, input);
                    let effect = readout
                        .inputs()
                        .iter()
                        .position(|&i| i == g)
                        .is_some_and(|i| {
                            readout_table[out_address] != readout_table[out_address ^ (1 << i)]
                        });
                    (local, effect)
                };
                let end = offset + native.monomial_count();
                for score in &mut scores[offset..end] {
                    let term = score.mutation.monomial;
                    if term & local == term {
                        score.activated += 1;
                        if effect {
                            if output != target {
                                score.corrected += 1;
                            } else {
                                score.harmed += 1;
                            }
                        }
                    }
                }
                offset = end;
            }
            previous = next;
        }
    }

    let mut ranked = scores.clone();
    ranked.sort_by(|a, b| {
        b.net()
            .cmp(&a.net())
            // Prefer exact immediate readout changes over state changes on ties.
            .then_with(|| (b.mutation.gate == width).cmp(&(a.mutation.gate == width)))
            .then_with(|| b.activated.cmp(&a.activated))
            .then_with(|| a.mutation.gate.cmp(&b.mutation.gate))
            .then_with(|| a.mutation.monomial.cmp(&b.mutation.monomial))
    });
    let mut selected = ranked[..pool_size - exploration].to_vec();
    for score in scores {
        if selected.len() == pool_size {
            break;
        }
        if !selected.iter().any(|x| x.mutation == score.mutation) {
            selected.push(score);
        }
    }
    let ordered: Vec<_> = selected.iter().map(|x| x.mutation).collect();
    let mut remaining = limits;
    remaining.gate_budget -= ranking_work;
    let joint = learn_ordered_once(state, train, dev, remaining, Some(&ordered))?;
    Ok(GuidedReport {
        selected,
        exploration_slots: exploration,
        ranking_gate_evaluations: ranking_work,
        ranking_coefficient_visits: visits,
        joint,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::boolean_causal_joint_learning::learn_joint_once;
    use crate::boolean_causal_learning::Decision;
    use sml_core::anf_local::LocalAnfNetwork;

    fn fixture() -> PlasticityState {
        let gates = vec![
            LocalAnfGate::zero(vec![0], 3).unwrap(),
            LocalAnfGate::from_truth_table(vec![1], &[false, true], 3).unwrap(),
        ];
        let readout = LocalAnfGate::from_truth_table(vec![1], &[false, true], 3).unwrap();
        PlasticityState::new(LocalAnfNetwork::new(2, gates, readout).unwrap()).unwrap()
    }

    #[test]
    fn immediate_intervention_prioritizes_readout_outside_prefix() {
        let mut guided = fixture();
        let mut fixed = guided.clone();
        let train = [Lesson {
            initial: &[false, false],
            inputs: &[false; 4],
            targets: &[true; 4],
        }];
        let dev = [Lesson {
            initial: &[false, false],
            inputs: &[true; 4],
            targets: &[true; 4],
        }];
        let limits = JointLimits {
            pool: 2,
            max_trials: 2,
            gate_budget: 1000,
            max_input_reads: 3,
            max_coefficient_words: 3,
        };
        let baseline = learn_joint_once(&mut fixed, &train, &dev, limits).unwrap();
        let result = learn_guided_once(&mut guided, &train, &dev, limits, 1).unwrap();
        assert_eq!(baseline.decision, Decision::NoTrainImprovement);
        assert_eq!(result.joint.decision, Decision::Accepted);
        assert_eq!(result.joint.train_after, 0);
        assert_eq!(result.joint.dev_errors, Some((4, 0)));
        assert_eq!(
            result.selected[0].mutation,
            Mutation {
                gate: 2,
                monomial: 0
            }
        );
        assert_eq!(result.selected[0].corrected, 4);
        assert_eq!(
            result.selected[1].mutation,
            Mutation {
                gate: 0,
                monomial: 0
            }
        );
        assert_eq!(result.ranking_gate_evaluations, 12);
        assert_eq!(result.ranking_coefficient_visits, 24);
        assert_eq!(fixed.generation(), 0);
        assert_eq!(guided.generation(), 1);
    }

    #[test]
    fn refuses_insufficient_combined_budget_without_mutation() {
        let mut state = fixture();
        let old = state.clone();
        let panel = [Lesson {
            initial: &[false, false],
            inputs: &[false; 4],
            targets: &[true; 4],
        }];
        let limits = JointLimits {
            pool: 2,
            max_trials: 2,
            gate_budget: 71,
            max_input_reads: 3,
            max_coefficient_words: 3,
        };
        assert_eq!(
            learn_guided_once(&mut state, &panel, &panel, limits, 1),
            Err(LearningError::Budget)
        );
        assert_eq!(state, old);
    }
}

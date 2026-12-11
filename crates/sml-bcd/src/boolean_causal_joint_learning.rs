//! SML-BCD/9: bounded joint coefficient mutations with a frozen DEV gate.
//! Interaction is measured in TRAIN loss, not inferred from correlation.
use crate::boolean_causal_learning::{
    errors, flipped, panel_steps, Decision, LearningError, Lesson, Mutation, MAX_FLIPS,
    MAX_GATE_EVALUATIONS,
};
use crate::boolean_causal_plasticity::PlasticityState;
use crate::boolean_causal_pruning::Cost;

pub const MAX_POOL: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JointLimits {
    pub pool: usize,
    pub max_trials: usize,
    pub gate_budget: u64,
    pub max_input_reads: usize,
    pub max_coefficient_words: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JointReport {
    pub decision: Decision,
    pub mutations: Vec<Mutation>,
    pub singles: usize,
    pub pairs: usize,
    pub complete_pool: bool,
    pub complete_pairs: bool,
    pub train_before: usize,
    pub train_after: usize,
    pub best_single: usize,
    /// L(i)+L(j)-L(i,j)-L(0); positive means superadditive loss reduction.
    pub interaction: Option<i64>,
    pub dev_errors: Option<(usize, usize)>,
    pub proposed_serving: Option<Cost>,
    pub gate_evaluations: u64,
}

/// All single mutations in the declared prefix precede lexicographic pairs.
/// No singleton improvement is required for a coefficient to enter a pair.
/// No second candidate is tried after inspecting DEV.
pub fn learn_joint_once(
    state: &mut PlasticityState,
    train: &[Lesson<'_>],
    dev: &[Lesson<'_>],
    limits: JointLimits,
) -> Result<JointReport, LearningError> {
    learn_ordered_once(state, train, dev, limits, None)
}

/// Caller-ordered pool, independently validated before any evaluation:
/// exactly `min(pool, learned_bits)` distinct in-range mutations, otherwise
/// `LearningError::Shape` without mutation. Used by BCD-10 guided ranking and
/// by seeded shuffled-order controls.
pub fn learn_ordered_once(
    state: &mut PlasticityState,
    train: &[Lesson<'_>],
    dev: &[Lesson<'_>],
    limits: JointLimits,
    ordered: Option<&[Mutation]>,
) -> Result<JointReport, LearningError> {
    let network = state.training();
    let width = network.state_bits();
    if network.input_bits() != 1 {
        return Err(LearningError::Shape);
    }
    let train_steps = panel_steps(train, width)?;
    let dev_steps = panel_steps(dev, width)?;
    if limits.pool == 0
        || limits.pool > MAX_POOL
        || limits.max_trials > MAX_FLIPS
        || limits.gate_budget > MAX_GATE_EVALUATIONS
    {
        return Err(LearningError::Budget);
    }
    let total = network.learned_bits();
    let pool_size = total.min(limits.pool);
    if limits.max_trials < pool_size {
        return Err(LearningError::Budget);
    }
    let pair_count = pool_size * (pool_size - 1) / 2;
    let pairs = pair_count.min(limits.max_trials - pool_size);
    let per_step = width as u64 + 1;
    let train_work = (1 + pool_size + pairs) as u64 * train_steps as u64 * per_step;
    let dev_work = 2 * dev_steps as u64 * per_step;
    if train_work + dev_work > limits.gate_budget {
        return Err(LearningError::Budget);
    }

    let pool: Vec<_> = if let Some(ordered) = ordered {
        if ordered.len() != pool_size {
            return Err(LearningError::Shape);
        }
        for (i, mutation) in ordered.iter().enumerate() {
            let native = if mutation.gate == width {
                network.readout()
            } else {
                network
                    .gates()
                    .get(mutation.gate)
                    .ok_or(LearningError::Shape)?
            };
            if mutation.monomial >= native.monomial_count() || ordered[..i].contains(mutation) {
                return Err(LearningError::Shape);
            }
        }
        ordered.to_vec()
    } else {
        network
            .gates()
            .iter()
            .chain(core::iter::once(network.readout()))
            .enumerate()
            .flat_map(|(gate, native)| {
                (0..native.monomial_count()).map(move |monomial| Mutation { gate, monomial })
            })
            .take(pool_size)
            .collect()
    };
    let baseline = errors(network, train);
    let mut best = baseline;
    let mut winner = Vec::new();
    let mut interaction = None;
    let mut single_losses = Vec::with_capacity(pool_size);
    for &mutation in &pool {
        let loss = errors(&flipped(network, mutation), train);
        single_losses.push(loss);
        if loss < best {
            best = loss;
            winner = vec![mutation];
        }
    }
    let best_single = best;
    let mut attempted_pairs = 0;
    'pairs: for (i, &first) in pool.iter().enumerate() {
        for (j, &second) in pool.iter().enumerate().skip(i + 1) {
            if attempted_pairs == pairs {
                break 'pairs;
            }
            attempted_pairs += 1;
            let candidate = flipped(&flipped(network, first), second);
            let loss = errors(&candidate, train);
            if loss < best {
                best = loss;
                winner = vec![first, second];
                interaction = Some(
                    single_losses[i] as i64 + single_losses[j] as i64
                        - loss as i64
                        - baseline as i64,
                );
            }
        }
    }

    let mut report = JointReport {
        decision: Decision::NoTrainImprovement,
        mutations: winner,
        singles: pool_size,
        pairs: attempted_pairs,
        complete_pool: pool_size == total,
        complete_pairs: attempted_pairs == pair_count,
        train_before: baseline,
        train_after: best,
        best_single,
        interaction,
        dev_errors: None,
        proposed_serving: None,
        gate_evaluations: train_work,
    };
    if report.mutations.is_empty() {
        return Ok(report);
    }
    let mut candidate = network.clone();
    for &mutation in &report.mutations {
        candidate = flipped(&candidate, mutation);
    }
    let proposal = state.stage(candidate)?;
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
    use sml_core::anf_local::{LocalAnfGate, LocalAnfNetwork};

    fn initial() -> PlasticityState {
        let gate = LocalAnfGate::zero(vec![0, 1], 2).unwrap();
        let readout = LocalAnfGate::zero(vec![0], 2).unwrap();
        PlasticityState::new(LocalAnfNetwork::new(1, vec![gate], readout).unwrap()).unwrap()
    }

    fn limits() -> JointLimits {
        JointLimits {
            pool: 6,
            max_trials: 21,
            gate_budget: 1000,
            max_input_reads: 3,
            max_coefficient_words: 2,
        }
    }

    #[test]
    fn pair_escapes_flat_singleton_landscape() {
        let mut state = initial();
        let train = [Lesson {
            initial: &[false],
            inputs: &[false, true, true, false],
            targets: &[false, true, true, false],
        }];
        let dev = [Lesson {
            initial: &[false],
            inputs: &[true, false, false, true],
            targets: &[true, false, false, true],
        }];
        let report = learn_joint_once(&mut state, &train, &dev, limits()).unwrap();
        assert_eq!(report.decision, Decision::Accepted);
        assert_eq!(report.train_before, 2);
        assert_eq!(report.best_single, 2);
        assert_eq!(report.train_after, 0);
        assert_eq!(report.interaction, Some(2));
        assert_eq!(report.dev_errors, Some((2, 0)));
        assert_eq!(report.singles, 6);
        assert_eq!(report.pairs, 15);
        assert_eq!(report.gate_evaluations, 192);
        assert!(report.complete_pool && report.complete_pairs);
        assert_eq!(state.generation(), 1);
    }

    #[test]
    fn truncation_and_rejection_are_explicit() {
        let mut state = initial();
        let before = state.clone();
        let train = [Lesson {
            initial: &[false],
            inputs: &[false, true, true, false],
            targets: &[false, true, true, false],
        }];
        let dev = [Lesson {
            initial: &[false],
            inputs: &[true, false, false, true],
            targets: &[false; 4],
        }];
        let mut short = limits();
        short.max_trials = 6;
        let result = learn_joint_once(&mut state, &train, &dev, short).unwrap();
        assert_eq!(result.decision, Decision::NoTrainImprovement);
        assert!(!result.complete_pairs);
        assert_eq!(result.pairs, 0);
        let result = learn_joint_once(&mut state, &train, &dev, limits()).unwrap();
        assert_eq!(result.decision, Decision::DevNotImproved);
        assert_eq!(state, before);
    }

    #[test]
    fn public_ordered_pool_matches_canonical_and_rejects_bad_pools() {
        let train = [Lesson {
            initial: &[false],
            inputs: &[false, true, true, false],
            targets: &[false, true, true, false],
        }];
        let dev = [Lesson {
            initial: &[false],
            inputs: &[true, false, false, true],
            targets: &[true, false, false, true],
        }];
        let canonical: Vec<_> = (0..4)
            .map(|monomial| Mutation { gate: 0, monomial })
            .chain((0..2).map(|monomial| Mutation { gate: 1, monomial }))
            .collect();
        let mut implicit = initial();
        let mut explicit = initial();
        let a = learn_joint_once(&mut implicit, &train, &dev, limits()).unwrap();
        let b =
            learn_ordered_once(&mut explicit, &train, &dev, limits(), Some(&canonical)).unwrap();
        assert_eq!(a, b);
        assert_eq!(implicit, explicit);

        let mut state = initial();
        let before = state.clone();
        let mut duplicate = canonical.clone();
        duplicate[5] = duplicate[0];
        let out_of_range = {
            let mut v = canonical.clone();
            v[5] = Mutation {
                gate: 1,
                monomial: 2,
            };
            v
        };
        for bad in [&canonical[..5], &duplicate[..], &out_of_range[..]] {
            assert_eq!(
                learn_ordered_once(&mut state, &train, &dev, limits(), Some(bad)),
                Err(LearningError::Shape)
            );
            assert_eq!(state, before);
        }
    }
}

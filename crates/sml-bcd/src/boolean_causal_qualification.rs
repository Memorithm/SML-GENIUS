//! SML-BCD/8: fixed synthetic qualification, not a production benchmark.
//! Compare the BCD learner with unpruned fixed-order and seeded shuffled
//! coefficient search. All use identical TRAIN/DEV/TEST episodes and trial caps.

use crate::boolean_causal_learning::{learn_once, Decision, LearningError, Lesson, Limits};
use crate::boolean_causal_plasticity::PlasticityState;
use crate::boolean_causal_pruning::Cost;
use sml_core::anf_local::{LocalAnfGate, LocalAnfNetwork};

pub const SEEDS: [u64; 8] = [1, 7, 19, 41, 73, 101, 149, 211];
pub const CAPS: [usize; 2] = [3, 6];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Task {
    Parity,
    MaskedFeedback,
    Toggle,
}

pub const TASKS: [Task; 3] = [Task::Parity, Task::MaskedFeedback, Task::Toggle];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Arm {
    pub accepted: bool,
    pub trials: usize,
    pub search_gate_evaluations: u64,
    pub test_errors: usize,
    pub test_steps: usize,
    pub serving: Cost,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trial {
    pub seed: u64,
    pub task: Task,
    pub cap: usize,
    pub baseline_test_errors: usize,
    pub bcd: Arm,
    pub unpruned: Arm,
    pub shuffled: Arm,
    pub serving_parity: bool,
}

#[derive(Clone)]
struct Episode {
    initial: [bool; 1],
    inputs: [bool; 6],
    targets: [bool; 6],
}

fn rng(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

fn shuffle<T>(values: &mut [T], seed: u64) {
    let mut state = seed;
    for i in (1..values.len()).rev() {
        let j = (rng(&mut state) % (i as u64 + 1)) as usize;
        values.swap(i, j);
    }
}

fn episodes(task: Task, seed: u64) -> Vec<Episode> {
    // All 128 (initial state, six-input sequence) identities are unique.
    // Permute once, then split without replacement before training.
    let mut ids: Vec<_> = (0_u8..128).collect();
    shuffle(&mut ids, seed);
    ids.into_iter()
        .map(|id| {
            let initial = [id & 64 != 0];
            let inputs = core::array::from_fn(|i| id & (1 << i) != 0);
            let mut s = initial[0];
            let targets = inputs.map(|x| {
                s = match task {
                    Task::Parity => s ^ x,
                    Task::MaskedFeedback => s && !x,
                    Task::Toggle => !s,
                };
                s
            });
            Episode {
                initial,
                inputs,
                targets,
            }
        })
        .collect()
}

fn lessons(panel: &[Episode]) -> Vec<Lesson<'_>> {
    panel
        .iter()
        .map(|e| Lesson {
            initial: &e.initial,
            inputs: &e.inputs,
            targets: &e.targets,
        })
        .collect()
}

fn initial_network() -> LocalAnfNetwork {
    let gate = LocalAnfGate::from_truth_table(vec![0, 1], &[false, true, false, true], 2)
        .expect("fixed fixture state gate");
    let readout =
        LocalAnfGate::from_truth_table(vec![0], &[false, true], 2).expect("fixed fixture readout");
    LocalAnfNetwork::new(1, vec![gate], readout).expect("fixed fixture network")
}

fn evaluate(network: &LocalAnfNetwork, panel: &[Episode]) -> (usize, Vec<bool>) {
    let mut loss = 0;
    let mut outputs = Vec::new();
    for episode in panel {
        let mut state = episode.initial.to_vec();
        for (&x, &target) in episode.inputs.iter().zip(&episode.targets) {
            let (next, output) = network.step(&state, x);
            loss += usize::from(output != target);
            outputs.push(output);
            outputs.extend_from_slice(&next);
            state = next;
        }
    }
    (loss, outputs)
}

fn cost(network: &LocalAnfNetwork) -> Cost {
    Cost {
        input_reads: network.bits_read_per_token(),
        coefficient_bits: network.learned_bits(),
        coefficient_words: network
            .gates()
            .iter()
            .chain(core::iter::once(network.readout()))
            .map(|g| g.monomial_count().div_ceil(64))
            .sum(),
    }
}

fn reference_flip(network: &LocalAnfNetwork, index: usize) -> LocalAnfNetwork {
    let mut candidate = network.clone();
    if index < 4 {
        candidate.gates_mut()[0].flip(index);
    } else {
        let mut readout = candidate.readout().clone();
        readout.flip(index - 4);
        candidate
            .set_readout(readout)
            .expect("fixed fixture wiring");
    }
    candidate
}

/// Independent reference loop, deliberately not using BCD pruning or staging.
/// Same strict TRAIN selection, first-tie rule and single DEV comparison.
fn reference(
    initial: &LocalAnfNetwork,
    order: &[usize],
    train: &[Episode],
    dev: &[Episode],
    test: &[Episode],
) -> Arm {
    let mut best = evaluate(initial, train).0;
    let mut winner = None;
    for &index in order {
        let candidate = reference_flip(initial, index);
        let loss = evaluate(&candidate, train).0;
        if loss < best {
            best = loss;
            winner = Some(candidate);
        }
    }
    let mut work = (order.len() as u64 + 1) * train.len() as u64 * 6 * 2;
    let mut accepted = false;
    let mut selected = initial.clone();
    if let Some(candidate) = winner {
        work += 2 * dev.len() as u64 * 6 * 2;
        if evaluate(&candidate, dev).0 < evaluate(initial, dev).0 {
            selected = candidate;
            accepted = true;
        }
    }
    Arm {
        accepted,
        trials: order.len(),
        search_gate_evaluations: work,
        test_errors: evaluate(&selected, test).0,
        test_steps: test.len() * 6,
        serving: cost(&selected),
    }
}

/// Fixed panel of 48 trials, no selection based on TEST results.
/// Nonbinding serving ceilings isolate the effect of certified pruning.
/// Gate-work counts exclude TEST evaluation and certification in every arm.
pub fn run_panel() -> Result<Vec<Trial>, LearningError> {
    let mut results = Vec::new();
    for seed in SEEDS {
        for task in TASKS {
            let data = episodes(task, seed);
            let train = &data[..32];
            let dev = &data[32..64];
            let test = &data[64..];
            let train_lessons = lessons(train);
            let dev_lessons = lessons(dev);
            let initial = initial_network();
            for cap in CAPS {
                let mut state = PlasticityState::new(initial.clone())?;
                let report = learn_once(
                    &mut state,
                    &train_lessons,
                    &dev_lessons,
                    Limits {
                        max_flips: cap,
                        gate_budget: 10_000_000,
                        max_input_reads: 3,
                        max_coefficient_words: 2,
                    },
                )?;
                let full = evaluate(state.training(), test);
                let served = evaluate(state.serving(), test);
                let fixed = [0, 1, 2, 3, 4, 5];
                let mut random = fixed;
                shuffle(&mut random, seed ^ 0x431d_7b29);
                results.push(Trial {
                    seed,
                    task,
                    cap,
                    baseline_test_errors: evaluate(&initial, test).0,
                    bcd: Arm {
                        accepted: report.decision == Decision::Accepted,
                        trials: report.attempted,
                        search_gate_evaluations: report.gate_evaluations,
                        test_errors: served.0,
                        test_steps: test.len() * 6,
                        serving: cost(state.serving()),
                    },
                    unpruned: reference(&initial, &fixed[..cap], train, dev, test),
                    shuffled: reference(&initial, &random[..cap], train, dev, test),
                    serving_parity: full == served,
                });
            }
        }
    }
    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixture_splits_have_disjoint_episode_identities() {
        for seed in SEEDS {
            let panel = episodes(Task::Parity, seed);
            let mut seen = [false; 128];
            for episode in panel {
                let id = episode
                    .inputs
                    .iter()
                    .enumerate()
                    .fold(usize::from(episode.initial[0]) << 6, |id, (i, &x)| {
                        id | (usize::from(x) << i)
                    });
                assert!(!seen[id]);
                seen[id] = true;
            }
            assert!(seen.into_iter().all(|x| x));
        }
    }

    #[test]
    fn matched_native_reference_and_serving_parity() {
        let panel = run_panel().unwrap();
        assert_eq!(panel.len(), 48);
        assert_eq!(panel, run_panel().unwrap());
        for trial in panel {
            assert!(trial.serving_parity);
            assert_eq!(trial.bcd.trials, trial.cap);
            assert_eq!(trial.shuffled.trials, trial.cap);
            assert_eq!(trial.bcd.accepted, trial.unpruned.accepted);
            assert_eq!(
                trial.bcd.search_gate_evaluations,
                trial.unpruned.search_gate_evaluations
            );
            assert_eq!(trial.bcd.test_errors, trial.unpruned.test_errors);
            assert!(trial.bcd.serving.input_reads <= trial.unpruned.serving.input_reads);
            assert!(
                trial.bcd.serving.coefficient_words <= trial.unpruned.serving.coefficient_words
            );
            if trial.cap == 6 {
                assert!(trial.bcd.accepted);
                assert_eq!(trial.bcd.test_errors, 0);
                assert_eq!(trial.shuffled.test_errors, 0);
            }
        }
    }
}

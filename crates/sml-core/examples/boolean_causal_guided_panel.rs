//! Fixed synthetic SML-BCD/10 panel: fixed-prefix joint search (BCD-9),
//! a seeded shuffled-order pool and intervention-ranked guided search
//! (BCD-10) at the same pool and trial cap. Identical TRAIN/DEV/TEST episodes per (seed, task); TEST is
//! read only after selection. Work counts include ranking for the guided arm.
//! Mechanism panel only: no wall-clock timing, no superiority claim. The
//! delayed task is included on purpose: a one-step ranking can miss it.
use sml_core::anf_local::{LocalAnfGate, LocalAnfNetwork};
use sml_core::boolean_causal_guided_learning::learn_guided_once;
use sml_core::boolean_causal_joint_learning::{
    learn_joint_once, learn_ordered_once, JointLimits, JointReport,
};
use sml_core::boolean_causal_learning::{Decision, Lesson, Mutation, MAX_GATE_EVALUATIONS};
use sml_core::boolean_causal_plasticity::PlasticityState;

const SEEDS: [u64; 8] = [1, 7, 19, 41, 73, 101, 149, 211];
const POOLS: [usize; 2] = [2, 3];
const EXPLORATION: usize = 1;
const STEPS: usize = 6;

#[derive(Clone, Copy, Debug)]
enum Task {
    Parity,
    MaskedFeedback,
    Toggle,
    Delayed2,
}

const TASKS: [Task; 4] = [
    Task::Parity,
    Task::MaskedFeedback,
    Task::Toggle,
    Task::Delayed2,
];

struct Episode {
    initial: [bool; 2],
    inputs: [bool; STEPS],
    targets: [bool; STEPS],
}

fn rng(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// All 128 (initial bit, six inputs) identities, permuted once per seed and
/// split without replacement: 32 TRAIN, 32 DEV, 64 TEST.
fn episodes(task: Task, seed: u64) -> Vec<Episode> {
    let mut ids: Vec<u8> = (0..128).collect();
    let mut state = seed;
    for i in (1..ids.len()).rev() {
        let j = (rng(&mut state) % (i as u64 + 1)) as usize;
        ids.swap(i, j);
    }
    ids.into_iter()
        .map(|id| {
            let initial = [id & 64 != 0, false];
            let inputs: [bool; STEPS] = core::array::from_fn(|i| id & (1 << i) != 0);
            let mut s = initial[0];
            let targets = core::array::from_fn(|t| {
                let x = inputs[t];
                match task {
                    Task::Parity => s ^= x,
                    Task::MaskedFeedback => s = s && !x,
                    Task::Toggle => s = !s,
                    Task::Delayed2 => s = t >= 2 && inputs[t - 2],
                }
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

/// Two state bits and one input (source index 2). Initially: s0 holds,
/// s1 records the last input, readout copies s0. 12 learned coefficients.
fn initial_network() -> LocalAnfNetwork {
    let hold = LocalAnfGate::from_truth_table(vec![0, 2], &[false, true, false, true], 3)
        .expect("fixed fixture hold gate");
    let last = LocalAnfGate::from_truth_table(vec![1, 2], &[false, false, true, true], 3)
        .expect("fixed fixture input-record gate");
    let readout = LocalAnfGate::from_truth_table(vec![0, 1], &[false, true, false, true], 3)
        .expect("fixed fixture readout");
    LocalAnfNetwork::new(2, vec![hold, last], readout).expect("fixed fixture network")
}

/// Every coefficient in canonical order, permuted by a seeded Fisher-Yates
/// shuffle independent of TRAIN/DEV/TEST content, truncated to the pool.
fn shuffled_pool(network: &LocalAnfNetwork, pool: usize, seed: u64) -> Vec<Mutation> {
    let mut all: Vec<_> = network
        .gates()
        .iter()
        .chain(core::iter::once(network.readout()))
        .enumerate()
        .flat_map(|(gate, native)| {
            (0..native.monomial_count()).map(move |monomial| Mutation { gate, monomial })
        })
        .collect();
    let mut state = seed ^ 0x5bd1_e995_0000_0b10;
    for i in (1..all.len()).rev() {
        let j = (rng(&mut state) % (i as u64 + 1)) as usize;
        all.swap(i, j);
    }
    all.truncate(pool);
    all
}

fn test_errors(network: &LocalAnfNetwork, panel: &[Episode]) -> usize {
    let mut errors = 0;
    for episode in panel {
        let mut state = episode.initial.to_vec();
        for (&x, &target) in episode.inputs.iter().zip(&episode.targets) {
            let (next, output) = network.step(&state, x);
            errors += usize::from(output != target);
            state = next;
        }
    }
    errors
}

fn row(
    seed: u64,
    task: Task,
    pool: usize,
    arm: &str,
    report: &JointReport,
    ranking: u64,
    test: usize,
) {
    let (dev_before, dev_after) = report
        .dev_errors
        .map_or(("na".into(), "na".into()), |(b, a)| {
            (b.to_string(), a.to_string())
        });
    println!(
        "{seed},{task:?},{pool},{arm},{},{},{},{},{},{dev_before},{dev_after},{ranking},{},{test}",
        report.decision == Decision::Accepted,
        report.singles,
        report.pairs,
        report.train_before,
        report.train_after,
        report.gate_evaluations + ranking,
    );
}

fn main() {
    println!("seed,task,pool,arm,accepted,singles,pairs,train_before,train_after,dev_before,dev_after,ranking_gate_evaluations,total_gate_evaluations,test_errors");
    for seed in SEEDS {
        for task in TASKS {
            let data = episodes(task, seed);
            let (train, rest) = data.split_at(32);
            let (dev, test) = rest.split_at(32);
            let (train, dev) = (lessons(train), lessons(dev));
            for pool in POOLS {
                let limits = JointLimits {
                    pool,
                    max_trials: pool + pool * (pool - 1) / 2,
                    gate_budget: MAX_GATE_EVALUATIONS,
                    max_input_reads: 4,
                    max_coefficient_words: 3,
                };
                let initial = PlasticityState::new(initial_network()).expect("fixed fixture state");
                let mut fixed = initial.clone();
                let report =
                    learn_joint_once(&mut fixed, &train, &dev, limits).expect("fixed BCD-9 panel");
                row(
                    seed,
                    task,
                    pool,
                    "fixed_prefix",
                    &report,
                    0,
                    test_errors(fixed.serving(), test),
                );
                let mut shuffled = initial.clone();
                let order = shuffled_pool(shuffled.training(), pool, seed);
                let report = learn_ordered_once(&mut shuffled, &train, &dev, limits, Some(&order))
                    .expect("fixed shuffled-order panel");
                row(
                    seed,
                    task,
                    pool,
                    "shuffled",
                    &report,
                    0,
                    test_errors(shuffled.serving(), test),
                );
                let mut guided = initial;
                let report = learn_guided_once(&mut guided, &train, &dev, limits, EXPLORATION)
                    .expect("fixed BCD-10 panel");
                row(
                    seed,
                    task,
                    pool,
                    "guided",
                    &report.joint,
                    report.ranking_gate_evaluations,
                    test_errors(guided.serving(), test),
                );
            }
        }
    }
}

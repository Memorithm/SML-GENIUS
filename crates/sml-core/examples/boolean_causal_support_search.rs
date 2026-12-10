//! Fixed synthetic SML-BCD/2 support-search panel: bounded joint support
//! discovery on one generated panel, then frozen confirmation on a disjoint
//! generated panel. Synthetic mechanism checks only. No wall-clock timing and
//! no causal claims.
use sml_core::boolean_causal_lag::{Episode, LagFeature};
use sml_core::boolean_causal_search::{confirm_candidate, discover, MAX_ORDER, MAX_WORK};

const SEEDS: [u64; 4] = [1, 7, 19, 41];
const EPISODES: usize = 4;
const EPISODE_LEN: usize = 256;
const CHANNEL_MASK: u64 = 0b1111;
const SHORT_BUDGET: u64 = 4_000;
const DISCOVERY: u64 = 1;
const CONFIRMATION: u64 = 2;

const XOR_POOL: [LagFeature; 6] = [
    LagFeature { channel: 0, lag: 1 },
    LagFeature { channel: 1, lag: 3 },
    LagFeature { channel: 2, lag: 1 },
    LagFeature { channel: 2, lag: 3 },
    LagFeature { channel: 0, lag: 3 },
    LagFeature { channel: 1, lag: 1 },
];
const XOR_TRUE: [LagFeature; 2] = [
    LagFeature { channel: 0, lag: 1 },
    LagFeature { channel: 1, lag: 3 },
];
const PARITY_POOL: [LagFeature; 6] = [
    LagFeature { channel: 0, lag: 1 },
    LagFeature { channel: 1, lag: 2 },
    LagFeature { channel: 2, lag: 4 },
    LagFeature { channel: 3, lag: 1 },
    LagFeature { channel: 0, lag: 2 },
    LagFeature { channel: 1, lag: 4 },
];
const PARITY_TRUE: [LagFeature; 3] = [
    LagFeature { channel: 0, lag: 1 },
    LagFeature { channel: 1, lag: 2 },
    LagFeature { channel: 2, lag: 4 },
];

/// Minimal deterministic generator (splitmix64).
struct SplitMix64(u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

#[derive(Clone, Copy)]
enum Task {
    LaggedXor,
    TripleParity,
    Null,
    ShortBudget,
}

impl Task {
    const ALL: [Task; 4] = [
        Task::LaggedXor,
        Task::TripleParity,
        Task::Null,
        Task::ShortBudget,
    ];

    fn name(self) -> &'static str {
        match self {
            Task::LaggedXor => "a_lagged_xor",
            Task::TripleParity => "b_triple_parity",
            Task::Null => "c_null_noise",
            Task::ShortBudget => "d_short_budget",
        }
    }

    fn pool(self) -> &'static [LagFeature] {
        match self {
            Task::LaggedXor | Task::Null | Task::ShortBudget => &XOR_POOL[..],
            Task::TripleParity => &PARITY_POOL[..],
        }
    }

    fn truth(self) -> Option<&'static [LagFeature]> {
        match self {
            Task::LaggedXor | Task::ShortBudget => Some(&XOR_TRUE[..]),
            Task::TripleParity => Some(&PARITY_TRUE[..]),
            Task::Null => None,
        }
    }

    fn budget(self) -> u64 {
        match self {
            Task::ShortBudget => SHORT_BUDGET,
            _ => MAX_WORK,
        }
    }

    /// Task (d) reuses the data stream of task (a) so only the budget differs.
    fn stream(self) -> u64 {
        match self {
            Task::LaggedXor | Task::ShortBudget => 0,
            Task::TripleParity => 1,
            Task::Null => 2,
        }
    }

    fn target(self, inputs: &[u64], t: usize, rng: &mut SplitMix64) -> bool {
        match self {
            Task::LaggedXor | Task::ShortBudget => {
                lagged(inputs, t, 0, 1) ^ lagged(inputs, t, 1, 3)
            }
            Task::TripleParity => {
                lagged(inputs, t, 0, 1) ^ lagged(inputs, t, 1, 2) ^ lagged(inputs, t, 2, 4)
            }
            Task::Null => rng.next_u64() & 1 == 1,
        }
    }
}

/// Bit of `channel` at time `t - lag`; positions before the lag are never used.
fn lagged(inputs: &[u64], t: usize, channel: usize, lag: usize) -> bool {
    t.checked_sub(lag)
        .is_some_and(|source| (inputs[source] >> channel) & 1 == 1)
}

fn panel(seed: u64, task: Task, role: u64) -> Vec<(Vec<u64>, Vec<bool>)> {
    let mut rng = SplitMix64(seed ^ (role << 56) ^ (task.stream() << 48));
    let mut episodes = Vec::with_capacity(EPISODES);
    for _ in 0..EPISODES {
        let inputs: Vec<u64> = (0..EPISODE_LEN)
            .map(|_| rng.next_u64() & CHANNEL_MASK)
            .collect();
        let targets: Vec<bool> = (0..EPISODE_LEN)
            .map(|t| task.target(&inputs, t, &mut rng))
            .collect();
        episodes.push((inputs, targets));
    }
    episodes
}

fn views(panel: &[(Vec<u64>, Vec<bool>)]) -> Vec<Episode<'_>> {
    panel
        .iter()
        .map(|(inputs, targets)| Episode {
            inputs: inputs.as_slice(),
            targets: targets.as_slice(),
        })
        .collect()
}

fn main() {
    println!(
        "seed,task,pool,horizon,rows,budget,complete,attempted,candidates,incomplete,conflicting,redundant,work_charge,true_support_found,confirmed_candidates,true_confirmed"
    );
    for seed in SEEDS {
        for task in Task::ALL {
            let pool = task.pool();
            let discovery = panel(seed, task, DISCOVERY);
            let report = discover(pool, &views(&discovery), MAX_ORDER, task.budget())
                .expect("fixed BCD-2 discovery panel");

            let confirmation = panel(seed, task, CONFIRMATION);
            let frozen = views(&confirmation);
            let mut confirmed_candidates = 0_usize;
            for candidate in &report.candidates {
                let ok = confirm_candidate(candidate, report.common_horizon, &frozen)
                    .expect("fixed BCD-2 confirmation panel");
                confirmed_candidates += usize::from(ok);
            }
            let true_support = task.truth().map(|truth| {
                report
                    .candidates
                    .iter()
                    .find(|candidate| candidate.features.as_slice() == truth)
            });
            let true_support_found = match true_support {
                Some(found) => found.is_some().to_string(),
                None => "na".to_string(),
            };
            let true_confirmed = match true_support {
                Some(Some(candidate)) => {
                    confirm_candidate(candidate, report.common_horizon, &frozen)
                        .expect("fixed BCD-2 confirmation panel")
                        .to_string()
                }
                Some(None) => "false".to_string(),
                None => "na".to_string(),
            };

            println!(
                "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
                seed,
                task.name(),
                pool.len(),
                report.common_horizon,
                report.common_rows,
                task.budget(),
                report.complete,
                report.attempted,
                report.candidates.len(),
                report.incomplete,
                report.conflicting,
                report.redundant,
                report.work,
                true_support_found,
                confirmed_candidates,
                true_confirmed,
            );
        }
    }
}

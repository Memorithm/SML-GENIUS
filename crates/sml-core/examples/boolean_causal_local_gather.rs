//! BCD-24: compare collection strategies with the same prepared topology.
use sml_core::anf_local::{LocalAnfGate, LocalAnfNetwork};
use sml_core::boolean_causal_intervention::{intervene, MAX_GATE_EVALUATIONS};
use sml_core::boolean_causal_sparse_packed::{GatherMode, HybridReport, PreparedHybrid};
use std::hint::black_box;
use std::time::Instant;

fn fixture(width: usize, k: usize, modular: bool) -> LocalAnfNetwork {
    let gates = (0..width)
        .map(|i| {
            let mut wiring: Vec<_> = (0..k - 1)
                .map(|j| {
                    if modular {
                        (i / 8) * 8 + (i + j) % 8
                    } else {
                        (i + 13 * j) % width
                    }
                })
                .collect();
            wiring.push(width);
            let table: Vec<_> = (0..1_usize << k)
                .map(|a| {
                    let others = ((a >> 1) & ((1 << (k - 2)) - 1)).count_ones() % 2 == 1;
                    (a & 1 != 0) ^ (others && a & (1 << (k - 1)) != 0)
                })
                .collect();
            LocalAnfGate::from_truth_table(wiring, &table, width + 1).unwrap()
        })
        .collect();
    let readout =
        LocalAnfGate::from_truth_table(vec![0, width - 1], &[false, true, true, false], width + 1)
            .unwrap();
    LocalAnfNetwork::new(width, gates, readout).unwrap()
}

fn run(
    plan: &PreparedHybrid<'_>,
    initial: &[bool],
    inputs: &[bool],
    sources: &[usize],
) -> (u128, HybridReport) {
    let start = Instant::now();
    let report = black_box(
        plan.execute(initial, inputs, sources, MAX_GATE_EVALUATIONS)
            .unwrap(),
    );
    (start.elapsed().as_nanos(), report)
}

fn main() {
    println!("modular,width,fan_in,horizon,sources,repeat,first,full_ns,local_ns,full_words,local_words,state_calls,readout_calls,local_calls");
    for modular in [false, true] {
        for width in [32, 128, 256] {
            for k in [3, 8] {
                let network = fixture(width, k, modular);
                let full = PreparedHybrid::new(&network, None).unwrap();
                let local =
                    PreparedHybrid::with_gather_mode(&network, None, GatherMode::Local).unwrap();
                let initial: Vec<_> = (0..width).map(|i| i % 5 < 2).collect();
                for horizon in [4, 24] {
                    let inputs: Vec<_> = (0..horizon).map(|t| t % 7 < 4).collect();
                    for count in [1, 16, 64] {
                        if count > width {
                            continue;
                        }
                        let sources: Vec<_> = (0..count).map(|i| (i * 13 + 19) % width).collect();
                        let oracle =
                            intervene(&network, &initial, &inputs, &sources, MAX_GATE_EVALUATIONS)
                                .unwrap();
                        let (_, a) = run(&full, &initial, &inputs, &sources);
                        let (_, b) = run(&local, &initial, &inputs, &sources);
                        assert_eq!(a.logical, oracle);
                        assert_eq!(b.logical, oracle);
                        for repeat in 0..7 {
                            let (ft, f, lt, l) = if repeat % 2 == 0 {
                                let (ft, f) = run(&full, &initial, &inputs, &sources);
                                let (lt, l) = run(&local, &initial, &inputs, &sources);
                                (ft, f, lt, l)
                            } else {
                                let (lt, l) = run(&local, &initial, &inputs, &sources);
                                let (ft, f) = run(&full, &initial, &inputs, &sources);
                                (ft, f, lt, l)
                            };
                            assert_eq!(f.logical, oracle);
                            assert_eq!(l.logical, oracle);
                            assert_eq!(f.work.word_state_gate_calls, l.work.word_state_gate_calls);
                            assert_eq!(f.work.word_readout_calls, l.work.word_readout_calls);
                            assert_eq!(
                                l.work.local_gather_calls,
                                l.work.word_state_gate_calls + l.work.word_readout_calls
                            );
                            assert_eq!(
                                l.work.gathered_words,
                                k as u64 * l.work.word_state_gate_calls
                                    + 2 * l.work.word_readout_calls
                            );
                            let first = if repeat % 2 == 0 { "full" } else { "local" };
                            println!("{},{width},{k},{horizon},{count},{repeat},{first},{ft},{lt},{},{},{},{},{}",
                                usize::from(modular), f.work.gathered_words, l.work.gathered_words,
                                l.work.word_state_gate_calls, l.work.word_readout_calls, l.work.local_gather_calls);
                        }
                    }
                }
            }
        }
    }
}

//! BCD-23: matched repeated-panel timing with immutable topology reuse.
use sml_core::anf_local::{LocalAnfGate, LocalAnfNetwork};
use sml_core::boolean_causal_intervention::{intervene, MAX_GATE_EVALUATIONS};
use sml_core::boolean_causal_sparse_packed::{
    intervene_dynamic, intervene_sparse_packed, FrontierPolicy, HybridReport, PreparedHybrid,
};
use std::hint::black_box;
use std::time::Instant;

const PANELS: usize = 8;
const REPEATS: usize = 7;

struct Context {
    initial: Vec<bool>,
    inputs: Vec<bool>,
    sources: Vec<usize>,
}

fn fixture(width: usize, fan_in: usize) -> LocalAnfNetwork {
    let gates = (0..width)
        .map(|i| {
            let mut wiring: Vec<_> = (0..fan_in - 1).map(|j| (i + 7 * j) % width).collect();
            wiring.push(width);
            let table: Vec<_> = (0..1_usize << fan_in)
                .map(|a| (a & 1 != 0) ^ (a & 6 == 6))
                .collect();
            LocalAnfGate::from_truth_table(wiring, &table, width + 1).unwrap()
        })
        .collect();
    let readout =
        LocalAnfGate::from_truth_table(vec![0, width - 1], &[false, true, true, false], width + 1)
            .unwrap();
    LocalAnfNetwork::new(width, gates, readout).unwrap()
}

fn one_shot(
    network: &LocalAnfNetwork,
    policy: Option<FrontierPolicy>,
    contexts: &[Context],
) -> (u128, Vec<HybridReport>) {
    let start = Instant::now();
    let reports: Vec<_> = contexts
        .iter()
        .map(|c| {
            let result = match policy {
                None => intervene_sparse_packed(
                    network,
                    &c.initial,
                    &c.inputs,
                    &c.sources,
                    MAX_GATE_EVALUATIONS,
                ),
                Some(p) => intervene_dynamic(
                    network,
                    &c.initial,
                    &c.inputs,
                    &c.sources,
                    MAX_GATE_EVALUATIONS,
                    p,
                ),
            };
            black_box(result.unwrap())
        })
        .collect();
    (start.elapsed().as_nanos(), reports)
}

fn prepared(
    network: &LocalAnfNetwork,
    policy: Option<FrontierPolicy>,
    contexts: &[Context],
) -> (u128, u128, Vec<HybridReport>) {
    let start = Instant::now();
    let plan = black_box(PreparedHybrid::new(network, policy).unwrap());
    let preparation = start.elapsed().as_nanos();
    let start = Instant::now();
    let reports: Vec<_> = contexts
        .iter()
        .map(|c| {
            black_box(
                plan.execute(&c.initial, &c.inputs, &c.sources, MAX_GATE_EVALUATIONS)
                    .unwrap(),
            )
        })
        .collect();
    (preparation, start.elapsed().as_nanos(), reports)
}

fn main() {
    println!(
        "width,fan_in,horizon,sources,policy,repeat,first,panels,one_shot_ns,prepare_ns,execute_ns"
    );
    for width in [32, 128] {
        for fan_in in [3, 8] {
            let network = fixture(width, fan_in);
            for horizon in [4, 16] {
                for count in [1, 16] {
                    let contexts: Vec<_> = (0..PANELS)
                        .map(|p| Context {
                            initial: (0..width).map(|i| (i + p) % 5 < 2).collect(),
                            inputs: (0..horizon).map(|t| (t + p) % 7 < 4).collect(),
                            sources: (0..count).map(|i| (i * 13 + p) % width).collect(),
                        })
                        .collect();
                    let oracle: Vec<_> = contexts
                        .iter()
                        .map(|c| {
                            intervene(
                                &network,
                                &c.initial,
                                &c.inputs,
                                &c.sources,
                                MAX_GATE_EVALUATIONS,
                            )
                            .unwrap()
                        })
                        .collect();
                    for (name, policy) in [
                        ("fixed", None),
                        ("unique50", FrontierPolicy::unique_weighted(50)),
                    ] {
                        let (_, _, warm) = prepared(&network, policy, &contexts);
                        let (_, other) = one_shot(&network, policy, &contexts);
                        assert_eq!(warm, other);
                        for (report, expected) in warm.iter().zip(&oracle) {
                            assert_eq!(&report.logical, expected);
                        }
                        drop((warm, other));
                        for repeat in 0..REPEATS {
                            let (one, prep, exec, a, b) = if repeat % 2 == 0 {
                                let (one, a) = one_shot(&network, policy, &contexts);
                                let (prep, exec, b) = prepared(&network, policy, &contexts);
                                (one, prep, exec, a, b)
                            } else {
                                let (prep, exec, b) = prepared(&network, policy, &contexts);
                                let (one, a) = one_shot(&network, policy, &contexts);
                                (one, prep, exec, a, b)
                            };
                            assert_eq!(a, b);
                            for (report, expected) in a.iter().zip(&oracle) {
                                assert_eq!(&report.logical, expected);
                            }
                            let first = if repeat % 2 == 0 {
                                "one_shot"
                            } else {
                                "prepared"
                            };
                            println!("{width},{fan_in},{horizon},{count},{name},{repeat},{first},{PANELS},{one},{prep},{exec}");
                        }
                    }
                }
            }
        }
    }
}

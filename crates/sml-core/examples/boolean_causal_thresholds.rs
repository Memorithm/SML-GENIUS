//! BCD-20: bounded exploratory threshold sweep, with exact parity.
//! Threshold zero denotes fixed sparse packed, not a dynamic policy.
use sml_core::anf_local::{LocalAnfGate, LocalAnfNetwork};
use sml_core::boolean_causal_intervention::{intervene, MAX_GATE_EVALUATIONS};
use sml_core::boolean_causal_sparse_packed::{
    intervene_dynamic, intervene_sparse_packed, FrontierPolicy, HybridReport,
};
use std::hint::black_box;
use std::time::Instant;

const THRESHOLDS: [u8; 11] = [0, 10, 20, 30, 40, 50, 60, 70, 80, 90, 100];
// Weighted policies use codes 110..=200, representing thresholds 10..=100.
// Keep BCD-20's original panel unchanged unless explicitly requested.
const WEIGHTED: [u8; 21] = [
    0, 10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120, 130, 140, 150, 160, 170, 180, 190, 200,
];

fn fixture(width: usize, family: usize, seed: usize) -> LocalAnfNetwork {
    let gates = (0..width)
        .map(|i| {
            let k = if (i + seed) % 3 == 0 { 8 } else { 3 };
            let mut wiring = vec![i];
            for j in 0..width {
                let source = match family {
                    0 => (i + (j + 1) * (2 * seed + 1)) % width,
                    1 => (i / 8) * 8 + (i + j + seed) % 8,
                    2 => (j + seed) % width,
                    _ => (i + width / 2 + j * 7 + seed) % width,
                };
                if !wiring.contains(&source) {
                    wiring.push(source);
                }
                if wiring.len() == k - 1 {
                    break;
                }
            }
            assert_eq!(wiring.len(), k - 1);
            wiring.push(width);
            let table: Vec<_> = (0..1_usize << k)
                .map(|a| {
                    let self_bit = a & 1 != 0;
                    let neighbors = ((a >> 1) & ((1 << (k - 2)) - 1)).count_ones() % 2 == 1;
                    let input = a & (1 << (k - 1)) != 0;
                    self_bit ^ (neighbors && input)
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
    network: &LocalAnfNetwork,
    initial: &[bool],
    inputs: &[bool],
    sources: &[usize],
    threshold: u8,
    unique_comparison: bool,
) -> (u128, HybridReport) {
    let start = Instant::now();
    let result = if threshold == 0 {
        intervene_sparse_packed(network, initial, inputs, sources, MAX_GATE_EVALUATIONS)
    } else {
        intervene_dynamic(
            network,
            initial,
            inputs,
            sources,
            MAX_GATE_EVALUATIONS,
            if unique_comparison && threshold > 100 {
                FrontierPolicy::unique_weighted(threshold - 100).unwrap()
            } else if unique_comparison {
                FrontierPolicy::weighted(threshold).unwrap()
            } else if threshold > 100 {
                FrontierPolicy::weighted(threshold - 100).unwrap()
            } else {
                FrontierPolicy::new(threshold).unwrap()
            },
        )
    };
    let report = black_box(result.unwrap());
    (start.elapsed().as_nanos(), report)
}

fn main() {
    let mode = std::env::args().nth(1);
    let unique = mode.as_deref() == Some("--unique-comparison");
    let (policies, seeds): (&[u8], [usize; 2]) = match mode.as_deref() {
        None => (&THRESHOLDS, [3, 11]),
        Some("--weighted-comparison") => (&WEIGHTED, [5, 13]),
        Some("--unique-comparison") => (&WEIGHTED, [7, 17]),
        Some(_) => panic!("expected --weighted-comparison, --unique-comparison or no argument"),
    };
    println!("family,seed,width,horizon,sources,repeat,position,threshold,elapsed_ns,sparse_steps,dense_steps,mode_switches,degree_lookups,edge_visits,baseline_calls,word_calls,gathered_words,extinct_steps,changed_coordinates,unique_weight_lookups,duplicate_targets");
    for family in 0..4 {
        for seed in seeds {
            for width in [32, 128] {
                let network = fixture(width, family, seed);
                let initial: Vec<_> = (0..width).map(|i| (i + seed) % 5 < 2).collect();
                for horizon in [8, 24] {
                    let inputs: Vec<_> = (0..horizon).map(|i| (i + seed) % 7 < 4).collect();
                    for count in [1, 16, 64] {
                        if count > width {
                            continue;
                        }
                        let sources: Vec<_> = (0..count).map(|i| (i * 13 + seed) % width).collect();
                        let oracle =
                            intervene(&network, &initial, &inputs, &sources, MAX_GATE_EVALUATIONS)
                                .unwrap();
                        for &threshold in policies {
                            let (_, report) =
                                run(&network, &initial, &inputs, &sources, threshold, unique);
                            assert_eq!(report.logical, oracle);
                        }
                        // Each policy occupies every ordinal position once.
                        for repeat in 0..policies.len() {
                            for position in 0..policies.len() {
                                let threshold = policies[(repeat + position) % policies.len()];
                                let (elapsed, report) =
                                    run(&network, &initial, &inputs, &sources, threshold, unique);
                                assert_eq!(report.logical, oracle);
                                let w = report.work;
                                println!(
                                    "{family},{seed},{width},{horizon},{count},{repeat},{position},{threshold},{elapsed},{},{},{},{},{},{},{},{},{},{},{},{}",
                                    w.sparse_steps,
                                    w.dense_steps,
                                    w.mode_switches,
                                    w.degree_lookups,
                                    w.edge_visits,
                                    w.baseline_gate_calls,
                                    w.word_state_gate_calls + w.word_readout_calls,
                                    w.gathered_words,
                                    w.extinct_batch_steps,
                                    w.changed_lane_coordinates,
                                    w.unique_weight_lookups,
                                    w.duplicate_targets,
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}

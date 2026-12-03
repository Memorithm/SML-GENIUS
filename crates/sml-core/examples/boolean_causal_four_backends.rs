//! BCD-17: fixed four-backend physical comparison.
//! Single-threaded, full report semantics, no timing-dependent selection.
use sml_core::anf_local::{LocalAnfGate, LocalAnfNetwork};
use sml_core::boolean_causal_intervention::{intervene, InterventionReport, MAX_GATE_EVALUATIONS};
use sml_core::boolean_causal_packed::intervene_packed;
use sml_core::boolean_causal_sparse::intervene_sparse;
use sml_core::boolean_causal_sparse_packed::intervene_sparse_packed;
use std::hint::black_box;
use std::time::Instant;

const REPEATS: usize = 8;
const NAMES: [&str; 4] = ["scalar", "packed", "sparse", "hybrid"];

#[derive(Clone, Copy, Debug)]
enum Family {
    Local,
    Modular,
    Dispersed,
    Hub,
}

const FAMILIES: [Family; 4] = [
    Family::Local,
    Family::Modular,
    Family::Dispersed,
    Family::Hub,
];

fn fixture(width: usize, fan_in: usize, family: Family) -> LocalAnfNetwork {
    let gates = (0..width)
        .map(|i| {
            let mut wiring = vec![i];
            // Enumerate a permutation of the candidate state coordinates,
            // taking distinct inputs. Width is a power of two in this panel.
            for j in 0..width {
                let source = match family {
                    Family::Local => (i + j + 1) % width,
                    Family::Modular => {
                        let group = (i / 8) * 8;
                        group + (i + j + 1) % 8
                    }
                    Family::Dispersed => (i + (j + 1) * 13) % width,
                    Family::Hub => j,
                };
                if !wiring.contains(&source) {
                    wiring.push(source);
                }
                if wiring.len() == fan_in - 1 {
                    break;
                }
            }
            assert_eq!(wiring.len(), fan_in - 1);
            wiring.push(width);
            let table: Vec<_> = (0..1_usize << fan_in)
                .map(|a| {
                    let feedback = a & 1 != 0;
                    let neighbors = ((a >> 1) & ((1 << (fan_in - 2)) - 1)).count_ones() % 2 == 1;
                    let input = a & (1 << (fan_in - 1)) != 0;
                    feedback ^ (neighbors && input)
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

#[derive(Default)]
struct Work {
    scalar_calls: u64,
    word_calls: u64,
    edges: u64,
    buffer_entries: u64,
}

fn run(
    backend: usize,
    network: &LocalAnfNetwork,
    initial: &[bool],
    inputs: &[bool],
    sources: &[usize],
) -> (u128, InterventionReport, Work) {
    let mut work = Work::default();
    let start = Instant::now();
    let report = match backend {
        0 => {
            let r = intervene(network, initial, inputs, sources, MAX_GATE_EVALUATIONS).unwrap();
            work.scalar_calls = r.gate_evaluations;
            r
        }
        1 => {
            let r =
                intervene_packed(network, initial, inputs, sources, MAX_GATE_EVALUATIONS).unwrap();
            work.word_calls = r.word_gate_evaluations;
            r.logical
        }
        2 => {
            let r =
                intervene_sparse(network, initial, inputs, sources, MAX_GATE_EVALUATIONS).unwrap();
            work.scalar_calls = r.work.gate_calls();
            work.edges = r.work.edge_visits;
            work.buffer_entries = r.work.copied_coordinates;
            r.logical
        }
        3 => {
            let r =
                intervene_sparse_packed(network, initial, inputs, sources, MAX_GATE_EVALUATIONS)
                    .unwrap();
            work.scalar_calls = r.work.baseline_gate_calls;
            work.word_calls = r.work.word_state_gate_calls + r.work.word_readout_calls;
            work.edges = r.work.edge_visits;
            work.buffer_entries = r.work.gathered_words;
            r.logical
        }
        _ => unreachable!("fixed backend order"),
    };
    let report = black_box(report);
    (start.elapsed().as_nanos(), report, work)
}

fn main() {
    println!("family,width,fan_in,horizon,sources,repeat,position,backend,elapsed_ns,logical_gates,scalar_calls,word_calls,edge_visits,buffer_entries,changed_coordinates,possible_coordinates");
    for family in FAMILIES {
        for width in [16, 64, 128] {
            for fan_in in [3, 8] {
                let network = fixture(width, fan_in, family);
                let initial: Vec<_> = (0..width).map(|i| i % 3 == 0).collect();
                for horizon in [8, 32] {
                    let inputs: Vec<_> = (0..horizon).map(|i| i % 5 < 3).collect();
                    for count in [1, 4, 16, 63, 64, 128] {
                        if count > width {
                            continue;
                        }
                        let sources: Vec<_> = (0..count).rev().collect();
                        let (_, oracle, _) = run(0, &network, &initial, &inputs, &sources);
                        for backend in 1..4 {
                            let (_, report, _) =
                                run(backend, &network, &initial, &inputs, &sources);
                            assert_eq!(oracle, report);
                        }
                        let changed: usize = oracle
                            .effects
                            .iter()
                            .flat_map(|effect| &effect.steps)
                            .map(|step| step.changed.len())
                            .sum();
                        // Four cyclic orders and their reversals: every
                        // backend appears twice in each ordinal position.
                        for repeat in 0..REPEATS {
                            for position in 0..4 {
                                let offset = if repeat < 4 { position } else { 3 - position };
                                let backend = (repeat + offset) % 4;
                                let (elapsed, report, work) =
                                    run(backend, &network, &initial, &inputs, &sources);
                                assert_eq!(oracle, report);
                                println!(
                                    "{family:?},{width},{fan_in},{horizon},{count},{repeat},{position},{},{elapsed},{},{},{},{},{},{changed},{}",
                                    NAMES[backend],
                                    report.gate_evaluations,
                                    work.scalar_calls,
                                    work.word_calls,
                                    work.edges,
                                    work.buffer_entries,
                                    width * horizon * count,
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}

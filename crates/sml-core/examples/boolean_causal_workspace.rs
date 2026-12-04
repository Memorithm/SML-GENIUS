//! BCD-25: matched repeated-panel timing with reusable scratch.
use sml_core::anf_local::{LocalAnfGate, LocalAnfNetwork};
use sml_core::boolean_causal_intervention::{intervene, MAX_GATE_EVALUATIONS};
use sml_core::boolean_causal_sparse_packed::{
    GatherMode, HybridReport, HybridWorkspace, PreparedHybrid,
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

fn run(
    plan: &PreparedHybrid<'_>,
    contexts: &[Context],
    workspace: Option<&mut HybridWorkspace>,
) -> (u128, Vec<HybridReport>) {
    let start = Instant::now();
    let mut workspace = workspace;
    let reports = contexts
        .iter()
        .map(|c| {
            let report = match workspace.as_deref_mut() {
                Some(scratch) => plan.execute_reusing(
                    &c.initial,
                    &c.inputs,
                    &c.sources,
                    MAX_GATE_EVALUATIONS,
                    scratch,
                ),
                None => plan.execute(&c.initial, &c.inputs, &c.sources, MAX_GATE_EVALUATIONS),
            };
            black_box(report.unwrap())
        })
        .collect();
    (start.elapsed().as_nanos(), reports)
}

fn main() {
    println!("width,fan_in,horizon,sources,mode,repeat,first,panels,fresh_ns,reused_ns");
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
                    for (name, mode) in [("full", GatherMode::Full), ("local", GatherMode::Local)] {
                        let plan = PreparedHybrid::with_gather_mode(&network, None, mode).unwrap();
                        let mut workspace = HybridWorkspace::default();
                        let (_, a) = run(&plan, &contexts, None);
                        let (_, b) = run(&plan, &contexts, Some(&mut workspace));
                        assert_eq!(a, b);
                        let capacities = workspace.capacities();
                        drop((a, b));
                        for repeat in 0..REPEATS {
                            let (fresh, reused, a, b) = if repeat % 2 == 0 {
                                let (fresh, a) = run(&plan, &contexts, None);
                                let (reused, b) = run(&plan, &contexts, Some(&mut workspace));
                                (fresh, reused, a, b)
                            } else {
                                let (reused, b) = run(&plan, &contexts, Some(&mut workspace));
                                let (fresh, a) = run(&plan, &contexts, None);
                                (fresh, reused, a, b)
                            };
                            assert_eq!(a, b);
                            assert_eq!(workspace.capacities(), capacities);
                            for (report, expected) in a.iter().zip(&oracle) {
                                assert_eq!(&report.logical, expected);
                            }
                            let first = if repeat % 2 == 0 { "fresh" } else { "reused" };
                            println!("{width},{fan_in},{horizon},{count},{name},{repeat},{first},{PANELS},{fresh},{reused}");
                        }
                    }
                }
            }
        }
    }
}

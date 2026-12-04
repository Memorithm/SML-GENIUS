//! BCD-26: matched repeated interventions with a frozen reference.
use sml_core::anf_local::{LocalAnfGate, LocalAnfNetwork};
use sml_core::boolean_causal_intervention::{intervene, MAX_GATE_EVALUATIONS};
use sml_core::boolean_causal_sparse_packed::{
    GatherMode, HybridReport, HybridWorkspace, PreparedHybrid,
};
use std::hint::black_box;
use std::time::Instant;

const PANELS: usize = 8;
const REPEATS: usize = 7;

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
    initial: &[bool],
    inputs: &[bool],
    panels: &[Vec<usize>],
    workspace: &mut HybridWorkspace,
    frozen: bool,
) -> (u128, Vec<HybridReport>) {
    let start = Instant::now();
    let reference = frozen.then(|| plan.freeze_reference(initial, inputs).unwrap());
    let reports = panels
        .iter()
        .map(|sources| {
            let report = match &reference {
                Some(r) => r.execute(sources, MAX_GATE_EVALUATIONS, workspace),
                None => {
                    plan.execute_reusing(initial, inputs, sources, MAX_GATE_EVALUATIONS, workspace)
                }
            };
            black_box(report.unwrap())
        })
        .collect();
    drop(reference);
    (start.elapsed().as_nanos(), reports)
}

fn main() {
    println!("width,fan_in,horizon,sources,mode,repeat,first,panels,fresh_ns,frozen_ns,baseline_calls,saved_calls");
    for width in [32, 128] {
        for fan_in in [3, 8] {
            let network = fixture(width, fan_in);
            for horizon in [4, 16] {
                let initial: Vec<_> = (0..width).map(|i| i % 5 < 2).collect();
                let inputs: Vec<_> = (0..horizon).map(|t| t % 7 < 4).collect();
                for count in [1, 16] {
                    let panels: Vec<Vec<usize>> = (0..PANELS)
                        .map(|p| (0..count).map(|i| (i * 13 + p) % width).collect())
                        .collect();
                    let oracle: Vec<_> = panels
                        .iter()
                        .map(|sources| {
                            intervene(&network, &initial, &inputs, sources, MAX_GATE_EVALUATIONS)
                                .unwrap()
                        })
                        .collect();
                    for (name, mode) in [("full", GatherMode::Full), ("local", GatherMode::Local)] {
                        let plan = PreparedHybrid::with_gather_mode(&network, None, mode).unwrap();
                        let mut a_scratch = HybridWorkspace::default();
                        let mut b_scratch = HybridWorkspace::default();
                        let (_, a) = run(&plan, &initial, &inputs, &panels, &mut a_scratch, false);
                        let (_, b) = run(&plan, &initial, &inputs, &panels, &mut b_scratch, true);
                        assert_eq!(a.len(), b.len());
                        drop((a, b));
                        for repeat in 0..REPEATS {
                            let (fresh, frozen, a, b) = if repeat % 2 == 0 {
                                let (fresh, a) =
                                    run(&plan, &initial, &inputs, &panels, &mut a_scratch, false);
                                let (frozen, b) =
                                    run(&plan, &initial, &inputs, &panels, &mut b_scratch, true);
                                (fresh, frozen, a, b)
                            } else {
                                let (frozen, b) =
                                    run(&plan, &initial, &inputs, &panels, &mut b_scratch, true);
                                let (fresh, a) =
                                    run(&plan, &initial, &inputs, &panels, &mut a_scratch, false);
                                (fresh, frozen, a, b)
                            };
                            let base = horizon as u64 * (width as u64 + 1);
                            for ((mut f, cached), expected) in a.into_iter().zip(b).zip(&oracle) {
                                assert_eq!(&f.logical, expected);
                                assert_eq!(f.work.baseline_gate_calls, base);
                                f.work.baseline_gate_calls = 0;
                                assert_eq!(f, cached);
                            }
                            let first = if repeat % 2 == 0 { "fresh" } else { "frozen" };
                            println!("{width},{fan_in},{horizon},{count},{name},{repeat},{first},{PANELS},{fresh},{frozen},{base},{}", base * (PANELS as u64 - 1));
                        }
                    }
                }
            }
        }
    }
}

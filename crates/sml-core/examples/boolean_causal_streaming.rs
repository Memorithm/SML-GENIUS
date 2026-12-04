//! BCD-28: compare direct assembly with full report then BCD1 encoding.
use sml_core::anf_local::{LocalAnfGate, LocalAnfNetwork};
use sml_core::boolean_causal_compact::CompactReport;
use sml_core::boolean_causal_intervention::{intervene, MAX_GATE_EVALUATIONS};
use sml_core::boolean_causal_sparse_packed::{GatherMode, HybridWorkspace, PreparedHybrid};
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
    scratch: &mut HybridWorkspace,
    direct: bool,
) -> (u128, CompactReport) {
    let start = Instant::now();
    let compact = if direct {
        plan.execute_compact(initial, inputs, sources, MAX_GATE_EVALUATIONS, scratch)
            .unwrap()
            .logical
    } else {
        let report = plan
            .execute_reusing(initial, inputs, sources, MAX_GATE_EVALUATIONS, scratch)
            .unwrap();
        CompactReport::encode(&report.logical).unwrap()
    };
    (start.elapsed().as_nanos(), black_box(compact))
}

fn memory_arm(arm: &str, path: &str) {
    let direct = match arm {
        "full" => false,
        "direct" => true,
        _ => panic!("expected full or direct"),
    };
    let width = 256;
    let network = fixture(width, 8, false);
    let initial: Vec<_> = (0..width).map(|i| i % 5 < 2).collect();
    let inputs: Vec<_> = (0..128).map(|t| t % 7 < 5).collect();
    let sources: Vec<_> = (0..128).map(|i| (i * 13 + 19) % width).collect();
    let plan = PreparedHybrid::new(&network, None).unwrap();
    let mut scratch = HybridWorkspace::default();
    let (_, compact) = run(&plan, &initial, &inputs, &sources, &mut scratch, direct);
    // No full decoding or oracle in either isolated RSS process.
    std::fs::write(path, compact.as_bytes()).unwrap();
}

fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if let [arm, path] = args.as_slice() {
        memory_arm(arm, path);
        return;
    }
    assert!(args.is_empty(), "expected no arguments or ARM OUTPUT");
    println!("modular,width,fan_in,horizon,sources,repeat,first,full_ns,direct_ns,bytes");
    for modular in [false, true] {
        for width in [32, 128, 256] {
            for k in [3, 8] {
                let network = fixture(width, k, modular);
                let plan = PreparedHybrid::with_gather_mode(&network, None, GatherMode::Full)
                    .unwrap();
                let initial: Vec<_> = (0..width).map(|i| i % 5 < 2).collect();
                for horizon in [8, 32] {
                    let inputs: Vec<_> = (0..horizon).map(|t| t % 7 < 4).collect();
                    for count in [1, 16, 65] {
                        if count > width {
                            continue;
                        }
                        let sources: Vec<_> = (0..count).map(|i| (i * 13 + 19) % width).collect();
                        let oracle =
                            intervene(&network, &initial, &inputs, &sources, MAX_GATE_EVALUATIONS)
                                .unwrap();
                        let mut a_scratch = HybridWorkspace::default();
                        let mut b_scratch = HybridWorkspace::default();
                        let (_, a) = run(&plan, &initial, &inputs, &sources, &mut a_scratch, false);
                        let (_, b) = run(&plan, &initial, &inputs, &sources, &mut b_scratch, true);
                        assert_eq!(a, b);
                        assert_eq!(a.decode().unwrap(), oracle);
                        for repeat in 0..7 {
                            let (full, direct, a, b) = if repeat % 2 == 0 {
                                let (full, a) =
                                    run(&plan, &initial, &inputs, &sources, &mut a_scratch, false);
                                let (direct, b) =
                                    run(&plan, &initial, &inputs, &sources, &mut b_scratch, true);
                                (full, direct, a, b)
                            } else {
                                let (direct, b) =
                                    run(&plan, &initial, &inputs, &sources, &mut b_scratch, true);
                                let (full, a) =
                                    run(&plan, &initial, &inputs, &sources, &mut a_scratch, false);
                                (full, direct, a, b)
                            };
                            assert_eq!(a, b);
                            assert_eq!(b.decode().unwrap(), oracle);
                            let first = if repeat % 2 == 0 { "full" } else { "direct" };
                            println!("{},{width},{k},{horizon},{count},{repeat},{first},{full},{direct},{}",
                                usize::from(modular), b.as_bytes().len());
                        }
                    }
                }
            }
        }
    }
}

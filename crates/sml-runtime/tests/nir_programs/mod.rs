//! Frozen NIR-02 corpus. The oracle works on whole words from the generated
//! lists. It calls neither the scalar control nor any other evaluator.
use sml_core::tutor::hash::Digest;
use sml_runtime::native_exec::{
    program::{AnfProgram, Executed, Gate, ProgramBackend, Words, ANF_PROGRAM},
    run_threaded, serial_reference, Binding, Cost, CostTable, Device, End, Limits, Need, OpId,
    Placement, Plan, Planner, Record, Scheduler, Target,
};
use std::collections::BTreeSet;
use std::sync::{atomic::AtomicBool, Arc};

pub const BINDING: Binding = Binding {
    model: Digest::ZERO,
    memory: Digest::ZERO,
};

pub struct Program {
    pub compiled: Arc<AnfProgram>,
    inputs: usize,
    gates: Vec<Gate>,
}

pub struct Case {
    /// Three programs over direct words, then one over their outputs.
    pub programs: Vec<Program>,
    pub direct: Vec<Vec<u64>>,
    pub expected: Vec<Vec<u64>>,
}

fn next(x: &mut u64) -> u64 {
    *x ^= *x << 13;
    *x ^= *x >> 7;
    *x ^= *x << 17;
    *x
}

fn below(x: &mut u64, n: usize) -> usize {
    (next(x) % n as u64) as usize
}

fn program(x: &mut u64, inputs: usize, wide: bool) -> Program {
    let mut gates = Vec::new();
    if wide {
        // Shared three-variable prefixes: the shape on which pruning applies.
        gates.push(Gate::Anf {
            inputs: (0..inputs).rev().collect(),
            monomials: (0..4)
                .flat_map(|j| (8..inputs).map(move |i| vec![0, 1, 2 + j, i]))
                .collect(),
        });
    }
    for _ in 0..3 + below(x, 6) {
        let signals = inputs + gates.len();
        gates.push(if next(x) % 2 == 0 {
            Gate::Truth2 {
                left: below(x, signals),
                right: below(x, signals),
                table: (next(x) % 16) as u8,
            }
        } else {
            let from: BTreeSet<usize> = (0..1 + below(x, 9)).map(|_| below(x, signals)).collect();
            let terms: BTreeSet<Vec<usize>> = (0..below(x, 12))
                .map(|_| (0..from.len()).filter(|_| next(x) % 3 == 0).collect())
                .collect();
            Gate::Anf {
                inputs: from.into_iter().collect(),
                monomials: terms.into_iter().collect(),
            }
        });
    }
    // The last gate reads the first one, so nothing wide is dead code.
    gates.push(Gate::Truth2 {
        left: inputs,
        right: inputs + gates.len() - 1,
        table: 0b0110,
    });
    let output = inputs + gates.len() - 1;
    Program {
        compiled: Arc::new(AnfProgram::new(inputs, gates.clone(), output).unwrap()),
        inputs,
        gates,
    }
}

fn oracle(p: &Program, words: &[u64]) -> Vec<u64> {
    let block = |block: &[u64]| {
        let mut s = block.to_vec();
        for gate in &p.gates {
            s.push(match gate {
                Gate::Truth2 { left, right, table } => {
                    let row = |i: u8, a: u64, b: u64| if table >> i & 1 == 1 { a & b } else { 0 };
                    let (l, r) = (s[*left], s[*right]);
                    row(0, !l, !r) ^ row(1, l, !r) ^ row(2, !l, r) ^ row(3, l, r)
                }
                Gate::Anf { inputs, monomials } => monomials.iter().fold(0, |sum, m| {
                    sum ^ m
                        .iter()
                        .fold(u64::MAX, |product, &v| product & s[inputs[v]])
                }),
            });
        }
        s[s.len() - 1]
    };
    words.chunks(p.inputs).map(block).collect()
}

pub fn corpus() -> Vec<Case> {
    (0..24u64)
        .map(|seed| {
            let mut x = 0xd1b5_4a32_d192_ed03 ^ (seed + 1);
            // One block, both sides of a workgroup, and more than two.
            let blocks = [1, 2, 63, 64, 65, 130][seed as usize % 6];
            let mut case = Case {
                programs: Vec::new(),
                direct: Vec::new(),
                expected: Vec::new(),
            };
            for i in 0..3 {
                let wide = i == 0 && seed % 4 == 0;
                let inputs = if wide { 256 } else { 1 + below(&mut x, 80) };
                let p = program(&mut x, inputs, wide);
                let words: Vec<u64> = (0..blocks * inputs)
                    .map(|w| match (w / inputs) % 5 {
                        0 => 0,
                        1 => u64::MAX,
                        2 => next(&mut x) & next(&mut x) & next(&mut x),
                        _ => next(&mut x) | next(&mut x),
                    })
                    .collect();
                case.expected.push(oracle(&p, &words));
                case.direct.push(words);
                case.programs.push(p);
            }
            let p = program(&mut x, 3, false);
            let gathered: Vec<u64> = (0..blocks)
                .flat_map(|b| [0, 1, 2].map(|d: usize| case.expected[d][b]))
                .collect();
            case.expected.push(oracle(&p, &gathered));
            case.programs.push(p);
            case
        })
        .collect()
}

/// Costs that make one implementation the cheapest for every workload.
pub fn prefer(implementation: &'static str, device: &Device) -> CostTable {
    let mut costs = Vec::new();
    for inputs in 0..=9 {
        for blocks in 0..=8 {
            for size in 0..=12 {
                let of = |bits: u32| (1u64 << bits) >> 1;
                let need = Need {
                    operator: ANF_PROGRAM,
                    target: Target::Cpu,
                    inputs: of(inputs),
                    blocks: of(blocks),
                    size: of(size),
                    max_host_bytes: 0,
                    max_device_bytes: 0,
                };
                costs.push(Cost {
                    implementation,
                    revision: 1,
                    device: device.clone(),
                    class: need.class(),
                    nanos: 1,
                });
            }
        }
    }
    CostTable::freeze(costs).unwrap()
}

pub const fn unbounded(target: Target) -> Placement {
    Placement {
        target,
        max_host_bytes: u64::MAX / 2,
        max_device_bytes: u64::MAX,
    }
}

pub fn plan(backend: &mut ProgramBackend, case: &Case, target: Target) -> (Plan, Vec<OpId>) {
    let mut planner = Planner::new(Digest::ZERO, BINDING, 8);
    let mut ids = Vec::new();
    for (p, words) in case.programs.iter().zip(&case.direct) {
        let words = Words::Direct(words.clone());
        let id = backend.push(&mut planner, &p.compiled, words, unbounded(target));
        ids.push(id.unwrap());
    }
    let last = &case.programs[3].compiled;
    let composed = Words::Composed(ids.clone());
    let id = backend.push(&mut planner, last, composed, unbounded(target));
    ids.push(id.unwrap());
    (planner.finish().unwrap(), ids)
}

fn assert_exact(case: &Case, records: &[Record]) {
    assert_eq!(records.len(), 4);
    for (record, words) in records.iter().zip(&case.expected) {
        let End::Committed { output, .. } = &record.end else {
            panic!("{record:?}");
        };
        let expected: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        assert_eq!(**output, expected);
    }
}

/// Serial and scheduled runs of the corpus: complete outputs equal the oracle
/// and every operation was executed by `name` on `device`.
pub fn check_corpus(
    mut backend: ProgramBackend,
    target: Target,
    name: &'static str,
    device: &Device,
) {
    let cases = corpus();
    let planned: Vec<_> = cases
        .iter()
        .map(|c| plan(&mut backend, c, target))
        .collect();
    let ran = Executed {
        implementation: name,
        device: device.clone(),
    };
    for (case, (plan, ids)) in cases.iter().zip(&planned) {
        assert!(ids.iter().all(|&id| backend.executed(id).is_none()));
        assert_exact(case, &serial_reference(plan, &backend));
        for &id in ids {
            assert_eq!(backend.selection(id).unwrap().implementation.name, name);
            assert_eq!(backend.executed(id).as_ref(), Some(&ran));
        }
    }
    let limits = Limits {
        host_bytes: 4 << 20,
        max_in_flight: 4,
        max_live_ops: 32,
        max_batch: 2,
        max_bypass: 4,
    };
    let mut s = Scheduler::new(limits, target.class(), BINDING).unwrap();
    let plans = planned.into_iter().map(|p| p.0).collect();
    let results = run_threaded(&mut s, plans, &backend, 4, &AtomicBool::new(false));
    for (case, records) in cases.iter().zip(results) {
        assert_exact(case, &records.unwrap());
    }
    assert!(s.held_bytes() == 0 && s.peak_bytes() <= limits.host_bytes);
}

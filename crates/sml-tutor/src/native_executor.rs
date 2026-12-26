//! Opt-in native packed execution of both historical ANF and CSL-1 factored
//! hypotheses. Checkpoint semantics and default exam path remain unchanged.
use crate::anf_lesson::{evaluate, monomials, AnfTask, MAX_INPUTS};
use crate::hypothesis::Hypothesis;
use sml_compose::net::{Id, Net, Node, MAX_LUT_ARITY};
use sml_core::anf_native_program::{
    NativeAnfOp, NativeAnfProgram, NativeProgramError, NativeProgramLimits,
};
use sml_core::anf_wide_sparse::{
    construction_bound, WideAnfGate, WideAnfLimits, WideAnfPruningPolicy,
};
use sml_core::train::TruthTable2;
use std::mem::size_of;

#[derive(Clone, Copy, Debug)]
pub struct NativeExamLimits {
    pub max_compose_nodes: usize,
    pub max_cases: usize,
    pub max_extra_bytes: usize,
    pub max_compile_payload_bytes: usize,
    pub program: NativeProgramLimits,
    pub gate: WideAnfLimits,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeCheckpointKind {
    Witness,
    Compose,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeExamReceipt {
    pub kind: NativeCheckpointKind,
    pub correct: u64,
    pub total: u64,
    pub batches: u64,
    pub truth2_evaluated: u64,
    pub wide_evaluated: u64,
    pub wide_pruned: u64,
    pub skipped_prefix_nodes: u64,
    pub sampled_ands: u64,
    pub program_payload_bytes: usize,
    pub scratch_words: usize,
    pub extra_payload_bytes: usize,
}
fn fail() -> String {
    "native ANF program refused shape or resource budget".into()
}
fn err(e: NativeProgramError) -> String {
    format!("native ANF program refused: {e:?}")
}
fn wide_err(e: sml_core::anf_wide_sparse::WideAnfError) -> String {
    format!("native ANF gate refused: {e:?}")
}
fn add_bytes(total: usize, count: usize, width: usize) -> Result<usize, String> {
    count
        .checked_mul(width)
        .and_then(|b| total.checked_add(b))
        .ok_or_else(fail)
}
fn charge_gate(
    k: usize,
    masks: &[u32],
    retained: &mut usize,
    compile: &mut usize,
    limits: NativeExamLimits,
) -> Result<(), String> {
    let refs = masks
        .iter()
        .map(|m| m.count_ones() as usize)
        .try_fold(0usize, |s, v| s.checked_add(v).ok_or_else(fail))?;
    let bound = construction_bound(k, masks.len(), refs, limits.gate).map_err(wide_err)?;
    *retained = retained
        .checked_add(bound.retained_payload_upper)
        .ok_or_else(fail)?;
    *compile = add_bytes(*compile, k, size_of::<usize>())?;
    *compile = add_bytes(*compile, masks.len(), size_of::<Vec<usize>>())?;
    *compile = add_bytes(*compile, refs, size_of::<usize>())?;
    *compile = compile
        .checked_add(bound.temporary_bytes)
        .and_then(|v| v.checked_add(bound.retained_payload_upper))
        .ok_or_else(fail)?;
    if *retained > limits.program.max_program_payload_bytes
        || *compile > limits.max_compile_payload_bytes
    {
        return Err(fail());
    }
    Ok(())
}
fn local_terms(masks: impl Iterator<Item = u32>, k: usize) -> Vec<Vec<usize>> {
    masks
        .map(|m| (0..k).filter(|i| m & (1 << i) != 0).collect())
        .collect()
}

/// Lower a factored DAG node-by-node, never flattening the entire function.
/// LUTs retain an exact native ANF gate on their DISTINCT source signals;
/// duplicate LUT child positions are folded through the original table.
fn lower_compose(
    net: &Net,
    root: Id,
    limits: NativeExamLimits,
) -> Result<NativeAnfProgram, String> {
    let n = usize::from(net.inputs());
    if n == 0
        || n > limits.program.max_inputs
        || net.len() > limits.max_compose_nodes
        || root as usize >= net.len()
    {
        return Err(fail());
    }
    // Reachability uses visited flags, an edge stack (at most eight per
    // node) and an ordered ID list. Keep a conservative compiler payload cap.
    let mut compile = add_bytes(0, net.len(), 1 + 9 * size_of::<Id>() + size_of::<usize>())?;
    if compile > limits.max_compile_payload_bytes {
        return Err(fail());
    }
    let order = net.reachable(root);
    if order.len() > limits.program.max_operations {
        return Err(fail());
    }
    let mut retained = add_bytes(0, order.len(), size_of::<NativeAnfOp>())?;
    compile = compile.checked_add(retained).ok_or_else(fail)?;
    if retained > limits.program.max_program_payload_bytes
        || compile > limits.max_compile_payload_bytes
    {
        return Err(fail());
    }
    let mut map = Vec::new();
    map.try_reserve_exact(net.len()).map_err(|_| fail())?;
    map.resize(net.len(), usize::MAX);
    let mut ops = Vec::new();
    ops.try_reserve_exact(order.len()).map_err(|_| fail())?;
    for id in order {
        let next = n.checked_add(ops.len()).ok_or_else(fail)?;
        let resolve = |child: Id| {
            map.get(child as usize)
                .copied()
                .filter(|&v| v < next)
                .ok_or_else(fail)
        };
        let output = match net.node(id) {
            Node::Var(i) => usize::from(*i),
            Node::Zero | Node::One => {
                let table = if matches!(net.node(id), Node::Zero) {
                    TruthTable2::FALSE
                } else {
                    TruthTable2::TRUE
                };
                ops.push(NativeAnfOp::Truth2 {
                    left: 0,
                    right: 0,
                    table,
                });
                next
            }
            Node::And(a, b) | Node::Xor(a, b) => {
                let table = if matches!(net.node(id), Node::And(..)) {
                    TruthTable2::AND
                } else {
                    TruthTable2::XOR
                };
                ops.push(NativeAnfOp::Truth2 {
                    left: resolve(*a)?,
                    right: resolve(*b)?,
                    table,
                });
                next
            }
            Node::Lut { ins, table } => {
                if ins.is_empty() || ins.len() > MAX_LUT_ARITY {
                    return Err(fail());
                }
                compile = add_bytes(compile, MAX_LUT_ARITY, 3 * size_of::<usize>())?;
                compile = add_bytes(compile, 1usize << MAX_LUT_ARITY, 1 + size_of::<u32>())?;
                if compile > limits.max_compile_payload_bytes {
                    return Err(fail());
                }
                let mut unique = Vec::new();
                let mut slots = Vec::new();
                for &child in ins {
                    let signal = resolve(child)?;
                    let i = if let Some(i) = unique.iter().position(|&x| x == signal) {
                        i
                    } else {
                        unique.push(signal);
                        unique.len() - 1
                    };
                    slots.push(i);
                }
                let k = unique.len();
                if k > limits.gate.max_fan_in {
                    return Err(fail());
                }
                let source_cells = 1usize << ins.len();
                if table.len() != source_cells.div_ceil(64) {
                    return Err(fail());
                }
                let mut coef = (0..1usize << k)
                    .map(|address| {
                        let old = slots
                            .iter()
                            .enumerate()
                            .fold(0usize, |x, (i, p)| x | ((address >> p & 1) << i));
                        table[old / 64] >> (old % 64) & 1 != 0
                    })
                    .collect::<Vec<_>>();
                for bit in 0..k {
                    for x in 0..coef.len() {
                        if x >> bit & 1 != 0 {
                            coef[x] ^= coef[x ^ (1 << bit)];
                        }
                    }
                }
                let masks = coef
                    .iter()
                    .enumerate()
                    .filter(|(_, on)| **on)
                    .map(|(i, _)| i as u32)
                    .collect::<Vec<_>>();
                charge_gate(k, &masks, &mut retained, &mut compile, limits)?;
                let terms = local_terms(masks.into_iter(), k);
                let gate = WideAnfGate::from_monomials(unique, terms, next, limits.gate)
                    .map_err(wide_err)?;
                ops.push(NativeAnfOp::Wide(gate));
                next
            }
        };
        map[id as usize] = output;
    }
    let output = map[root as usize];
    NativeAnfProgram::new(n, ops, output, limits.program).map_err(err)
}
fn compile(
    h: &Hypothesis,
    limits: NativeExamLimits,
) -> Result<(NativeAnfProgram, NativeCheckpointKind), String> {
    match h {
        Hypothesis::Anf {
            inputs,
            degree,
            coeffs,
        } => {
            let k = usize::from(*inputs);
            if k == 0
                || *inputs > MAX_INPUTS
                || k > limits.program.max_inputs
                || k > limits.gate.max_fan_in
            {
                return Err(fail());
            }
            let mut retained = size_of::<NativeAnfOp>();
            // Basis and filtered masks are bounded before allocation (k<=12).
            let mut compile = add_bytes(retained, 1usize << k, 2 * size_of::<u32>())?;
            if compile > limits.max_compile_payload_bytes || limits.program.max_operations < 1 {
                return Err(fail());
            }
            let basis = monomials(*inputs, *degree);
            if coeffs.len() != basis.len().div_ceil(64) {
                return Err(fail());
            }
            let masks = basis
                .into_iter()
                .enumerate()
                .filter(|(i, _)| coeffs[i / 64] >> (i % 64) & 1 != 0)
                .map(|(_, m)| m)
                .collect::<Vec<_>>();
            charge_gate(k, &masks, &mut retained, &mut compile, limits)?;
            let terms = local_terms(masks.into_iter(), k);
            let gate = WideAnfGate::from_monomials((0..k).collect(), terms, k, limits.gate)
                .map_err(wide_err)?;
            Ok((
                NativeAnfProgram::new(k, vec![NativeAnfOp::Wide(gate)], k, limits.program)
                    .map_err(err)?,
                NativeCheckpointKind::Witness,
            ))
        }
        Hypothesis::Circuit { net, root } => Ok((
            lower_compose(net, *root, limits)?,
            NativeCheckpointKind::Compose,
        )),
    }
}

/// Exact checkpoint re-examination using the same native packed scheduler for
/// both historical and factored hypotheses. No reader/trainer/weight mutation.
pub(crate) fn exam(
    h: &Hypothesis,
    task: &AnfTask,
    cases: &[u32],
    policy: WideAnfPruningPolicy,
    limits: NativeExamLimits,
) -> Result<NativeExamReceipt, String> {
    let n = usize::from(h.inputs());
    if n == 0
        || n > usize::from(MAX_INPUTS)
        || n != usize::from(task.inputs)
        || cases.is_empty()
        || cases.len() > limits.max_cases
        || cases.iter().any(|&v| v >= 1u32 << n)
    {
        return Err(fail());
    }
    let (program, kind) = compile(h, limits)?;
    let plan = program
        .prepare(policy, limits.max_extra_bytes)
        .map_err(err)?;
    let truth = monomials(task.inputs, task.max_degree);
    if task.target.len() != truth.len().div_ceil(64) {
        return Err(fail());
    }
    let mut scratch = Vec::new();
    scratch
        .try_reserve_exact(program.scratch_words())
        .map_err(|_| fail())?;
    scratch.resize(program.scratch_words(), 0);
    let mut words = Vec::new();
    words.try_reserve_exact(n).map_err(|_| fail())?;
    words.resize(n, 0u64);
    let mut receipt = NativeExamReceipt {
        kind,
        correct: 0,
        total: cases.len() as u64,
        batches: 0,
        truth2_evaluated: 0,
        wide_evaluated: 0,
        wide_pruned: 0,
        skipped_prefix_nodes: 0,
        sampled_ands: 0,
        program_payload_bytes: program.payload_bytes(),
        scratch_words: program.scratch_words(),
        extra_payload_bytes: plan.extra_payload_bytes(),
    };
    for group in cases.chunks(64) {
        words.fill(0);
        let mut expected = 0u64;
        for (lane, &x) in group.iter().enumerate() {
            for (i, v) in words.iter_mut().enumerate() {
                *v |= u64::from(x >> i & 1) << lane;
            }
            expected |= u64::from(evaluate(&truth, &task.target, x)) << lane;
        }
        let r = plan.evaluate_lanes(&words, &mut scratch).map_err(err)?;
        let valid = if group.len() == 64 {
            u64::MAX
        } else {
            (1u64 << group.len()) - 1
        };
        receipt.correct += u64::from((!(r.output ^ expected) & valid).count_ones());
        receipt.batches += 1;
        receipt.truth2_evaluated = receipt
            .truth2_evaluated
            .checked_add(r.truth2_nodes as u64)
            .ok_or_else(fail)?;
        receipt.wide_evaluated = receipt
            .wide_evaluated
            .checked_add(r.wide_nodes as u64)
            .ok_or_else(fail)?;
        receipt.wide_pruned = receipt
            .wide_pruned
            .checked_add(r.pruned_wide_nodes as u64)
            .ok_or_else(fail)?;
        receipt.skipped_prefix_nodes = receipt
            .skipped_prefix_nodes
            .checked_add(r.skipped_prefix_nodes as u64)
            .ok_or_else(fail)?;
        receipt.sampled_ands = receipt
            .sampled_ands
            .checked_add(r.sampled_ands as u64)
            .ok_or_else(fail)?;
    }
    Ok(receipt)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limits() -> NativeExamLimits {
        NativeExamLimits {
            max_compose_nodes: 128,
            max_cases: 64,
            max_extra_bytes: 4096,
            max_compile_payload_bytes: 1 << 20,
            program: NativeProgramLimits {
                max_inputs: 8,
                max_operations: 128,
                max_program_payload_bytes: 1 << 20,
                max_scratch_words: 4096,
            },
            gate: WideAnfLimits::new(8, 256, 2048, 256, 2048),
        }
    }
    #[test]
    fn decoded_hypotheses_agree_with_the_scalar_oracle_after_packed_execution() {
        let task = crate::anf_lesson::random_task(3, 2, 112);
        let cases: Vec<_> = (0..8).collect();
        let h = Hypothesis::Anf {
            inputs: 3,
            degree: 2,
            coeffs: task.target.clone(),
        };
        let mut net = Net::new(3);
        let root = net.var(0);
        let circuit = Hypothesis::Circuit { net, root };
        for item in [h, circuit] {
            let restored = Hypothesis::decode(&item.encode()).unwrap();
            let receipt = exam(
                &restored,
                &task,
                &cases,
                WideAnfPruningPolicy::Adaptive,
                limits(),
            )
            .unwrap();
            assert_eq!((receipt.correct, receipt.total), item.exam(&task, &cases));
        }
    }

    #[test]
    fn local_lut_lowering_keeps_asymmetric_and_repeated_input_semantics() {
        let limits = limits();
        let inputs = [
            0xaaaaaaaaaaaaaaaau64,
            0xcccccccccccccccc,
            0xf0f0f0f0f0f0f0f0,
        ];
        for table in 0..=255u64 {
            for repeated in [false, true] {
                let mut net = Net::new(3);
                let a = net.var(0);
                let b = net.var(1);
                let c = net.var(2);
                // Noncanonical variable order and repeated sources must be
                // interpreted with the original LUT position convention.
                let ins = if repeated {
                    vec![c, a, c]
                } else {
                    vec![c, a, b]
                };
                let root = net.lut(ins, vec![table]);
                let p = lower_compose(&net, root, limits).unwrap();
                let mut scratch = vec![0; p.scratch_words()];
                let expected = (0..64).fold(0u64, |word, lane| {
                    let x = inputs
                        .iter()
                        .enumerate()
                        .fold(0u64, |acc, (i, v)| acc | ((v >> lane & 1) << i));
                    word | (u64::from(net.eval(root, x)) << lane)
                });
                for policy in [
                    WideAnfPruningPolicy::Unconditional,
                    WideAnfPruningPolicy::Adaptive,
                ] {
                    let result = p
                        .prepare(policy, limits.max_extra_bytes)
                        .unwrap()
                        .evaluate_lanes(&inputs, &mut scratch)
                        .unwrap();
                    assert_eq!(
                        result.output, expected,
                        "table={table}, repeated={repeated}"
                    );
                }
            }
        }
        let mut net = Net::new(3);
        let a = net.var(0);
        let b = net.var(1);
        let c = net.var(2);
        let root = net.lut(vec![c, a, b], vec![0b10001011]);
        let mut tiny = limits;
        tiny.max_compile_payload_bytes = 1;
        assert!(lower_compose(&net, root, tiny).is_err());
    }
}

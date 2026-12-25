//! Unified native packed GF(2) execution contract for factored Boolean DAGs
//! and wide polynomial gates. No expansion of the whole circuit to ANF.
use crate::anf_wide_sparse::{WideAnfError, WideAnfGate, WideAnfPruningPlan, WideAnfPruningPolicy};
use crate::diff_logic::HardGate;
use crate::train::TruthTable2;
use std::mem::size_of;

#[path = "anf_gpu_plan.rs"]
mod gpu_plan;
pub use gpu_plan::{NativeAnfGpuLimits, NativeAnfGpuPlan};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativeAnfOp {
    Truth2 {
        left: usize,
        right: usize,
        table: TruthTable2,
    },
    Wide(WideAnfGate),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeProgramLimits {
    pub max_inputs: usize,
    pub max_operations: usize,
    pub max_program_payload_bytes: usize,
    pub max_scratch_words: usize,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeProgramError {
    Shape,
    ForwardSignal,
    Budget,
    Allocation,
    Gate(WideAnfError),
}
impl std::fmt::Display for NativeProgramError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for NativeProgramError {}
impl From<WideAnfError> for NativeProgramError {
    fn from(e: WideAnfError) -> Self {
        Self::Gate(e)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeProgramReceipt {
    pub output: u64,
    pub truth2_nodes: usize,
    pub wide_nodes: usize,
    pub pruned_wide_nodes: usize,
    pub skipped_prefix_nodes: usize,
    pub sampled_ands: usize,
}
/// A validated, topologically ordered, single-output execution program. Gate
/// position j produces signal input_count+j; inputs and prior outputs are the
/// shared source vector. Factored AND/XOR and wide ANF stay factored.
pub struct NativeAnfProgram {
    inputs: usize,
    operations: Vec<NativeAnfOp>,
    output: usize,
    scratch: usize,
    payload: usize,
}
impl NativeAnfProgram {
    pub fn new(
        inputs: usize,
        operations: Vec<NativeAnfOp>,
        output: usize,
        limits: NativeProgramLimits,
    ) -> Result<Self, NativeProgramError> {
        if inputs == 0 {
            return Err(NativeProgramError::Shape);
        }
        if inputs > limits.max_inputs || operations.len() > limits.max_operations {
            return Err(NativeProgramError::Budget);
        }
        let signals = inputs
            .checked_add(operations.len())
            .ok_or(NativeProgramError::Budget)?;
        if output >= signals {
            return Err(NativeProgramError::ForwardSignal);
        }
        let mut payload = operations
            .len()
            .checked_mul(size_of::<NativeAnfOp>())
            .ok_or(NativeProgramError::Budget)?;
        let mut wide_scratch = 0;
        for (i, op) in operations.iter().enumerate() {
            let end = inputs + i;
            match op {
                NativeAnfOp::Truth2 { left, right, .. } => {
                    if *left >= end || *right >= end {
                        return Err(NativeProgramError::ForwardSignal);
                    }
                }
                NativeAnfOp::Wide(g) => {
                    if g.input_positions().iter().any(|&p| p >= end) {
                        return Err(NativeProgramError::ForwardSignal);
                    }
                    wide_scratch = wide_scratch.max(g.scratch_words());
                    payload = payload
                        .checked_add(g.payload_bytes())
                        .ok_or(NativeProgramError::Budget)?;
                }
            }
        }
        let scratch = signals
            .checked_add(wide_scratch)
            .ok_or(NativeProgramError::Budget)?;
        if payload > limits.max_program_payload_bytes || scratch > limits.max_scratch_words {
            return Err(NativeProgramError::Budget);
        }
        Ok(Self {
            inputs,
            operations,
            output,
            scratch,
            payload,
        })
    }
    #[must_use]
    pub const fn scratch_words(&self) -> usize {
        self.scratch
    }
    #[must_use]
    pub const fn payload_bytes(&self) -> usize {
        self.payload
    }
    #[must_use]
    pub fn operations(&self) -> usize {
        self.operations.len()
    }
    /// A borrowed plan; unconditional mode does not allocate per-operation
    /// pruning metadata. Adaptive/dense choices remain the existing wide gate's.
    pub fn prepare(
        &self,
        policy: WideAnfPruningPolicy,
        max_extra_bytes: usize,
    ) -> Result<PreparedNativeAnf<'_>, NativeProgramError> {
        let mut extras = 0usize;
        let mut plans = Vec::new();
        if policy != WideAnfPruningPolicy::Unconditional {
            extras = self
                .operations
                .len()
                .checked_mul(size_of::<Option<WideAnfPruningPlan<'_>>>())
                .ok_or(NativeProgramError::Budget)?;
            if extras > max_extra_bytes {
                return Err(NativeProgramError::Budget);
            }
            plans
                .try_reserve_exact(self.operations.len())
                .map_err(|_| NativeProgramError::Allocation)?;
            for op in &self.operations {
                let p = match op {
                    NativeAnfOp::Wide(g) => {
                        let plan = g.prepare_pruning(max_extra_bytes - extras)?;
                        extras = extras
                            .checked_add(plan.extra_payload_bytes())
                            .ok_or(NativeProgramError::Budget)?;
                        Some(plan)
                    }
                    NativeAnfOp::Truth2 { .. } => None,
                };
                plans.push(p);
            }
        }
        Ok(PreparedNativeAnf {
            program: self,
            plans,
            policy,
            extra_bytes: extras,
        })
    }
}
/// Reuse native two-input truth-table semantics. HardGate indexes 2*a+b;
/// TruthTable2 indexes left+2*right, so the generic fallback swaps operands.
fn truth2_word(table: TruthTable2, left: u64, right: u64) -> u64 {
    match table {
        TruthTable2::FALSE => 0,
        TruthTable2::TRUE => u64::MAX,
        TruthTable2::AND => left & right,
        TruthTable2::XOR => left ^ right,
        TruthTable2::OR => left | right,
        _ => HardGate {
            a: 0,
            b: 0,
            table: table.code(),
        }
        .eval_word(right, left),
    }
}
pub struct PreparedNativeAnf<'a> {
    program: &'a NativeAnfProgram,
    plans: Vec<Option<WideAnfPruningPlan<'a>>>,
    policy: WideAnfPruningPolicy,
    extra_bytes: usize,
}
impl PreparedNativeAnf<'_> {
    #[must_use]
    pub const fn extra_payload_bytes(&self) -> usize {
        self.extra_bytes
    }
    /// Read explicitly selected signals from one evaluation of the same DAG.
    /// All shape checks precede evaluation; output words remain unchanged on
    /// error. Scratch layout is private and no output allocation is performed.
    pub fn evaluate_selected_lanes(
        &self,
        inputs: &[u64],
        scratch: &mut [u64],
        selected: &[usize],
        outputs: &mut [u64],
    ) -> Result<NativeProgramReceipt, NativeProgramError> {
        let signals = self.program.inputs + self.program.operations.len();
        if selected.is_empty() || selected.len() > signals || outputs.len() != selected.len() {
            return Err(NativeProgramError::Shape);
        }
        if selected.iter().any(|&i| i >= signals) {
            return Err(NativeProgramError::ForwardSignal);
        }
        let receipt = self.evaluate_lanes(inputs, scratch)?;
        for (out, &i) in outputs.iter_mut().zip(selected) {
            *out = scratch[i];
        }
        Ok(receipt)
    }
    /// One packed 64-lane invocation. Caller-owned scratch, no per-call
    /// allocation, and all operation outputs overwritten before use.
    pub fn evaluate_lanes(
        &self,
        inputs: &[u64],
        scratch: &mut [u64],
    ) -> Result<NativeProgramReceipt, NativeProgramError> {
        let p = self.program;
        if inputs.len() != p.inputs {
            return Err(NativeProgramError::Shape);
        }
        if scratch.len() < p.scratch {
            return Err(NativeProgramError::Budget);
        }
        let (signals, work) = scratch.split_at_mut(p.inputs + p.operations.len());
        signals[..p.inputs].copy_from_slice(inputs);
        let mut receipt = NativeProgramReceipt {
            output: 0,
            truth2_nodes: 0,
            wide_nodes: 0,
            pruned_wide_nodes: 0,
            skipped_prefix_nodes: 0,
            sampled_ands: 0,
        };
        for (i, op) in p.operations.iter().enumerate() {
            let position = p.inputs + i;
            let value = match op {
                NativeAnfOp::Truth2 { left, right, table } => {
                    receipt.truth2_nodes += 1;
                    truth2_word(*table, signals[*left], signals[*right])
                }
                NativeAnfOp::Wide(g) => {
                    receipt.wide_nodes += 1;
                    if let Some(Some(plan)) = self.plans.get(i) {
                        let r = plan.evaluate_lanes(&signals[..position], work, self.policy)?;
                        receipt.pruned_wide_nodes += usize::from(r.used_pruning);
                        receipt.skipped_prefix_nodes = receipt
                            .skipped_prefix_nodes
                            .checked_add(r.skipped_prefix_nodes)
                            .ok_or(NativeProgramError::Budget)?;
                        receipt.sampled_ands = receipt
                            .sampled_ands
                            .checked_add(r.sample_ands)
                            .ok_or(NativeProgramError::Budget)?;
                        r.output
                    } else {
                        g.evaluate_lanes(&signals[..position], work)?
                    }
                }
            };
            signals[position] = value;
        }
        receipt.output = signals[p.output];
        Ok(receipt)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::anf_wide_sparse::WideAnfLimits;
    fn limits() -> NativeProgramLimits {
        NativeProgramLimits {
            max_inputs: 4096,
            max_operations: 4096,
            max_program_payload_bytes: 1 << 24,
            max_scratch_words: 1 << 20,
        }
    }
    #[test]
    fn all_native_truth_tables_match_scalar_including_asymmetric() {
        let l = 0xaaaaaaaaaaaaaaaau64;
        let r = 0xccccccccccccccccu64;
        for code in 0..16 {
            let t = TruthTable2::new(code).unwrap();
            let actual = truth2_word(t, l, r);
            for lane in 0..64 {
                assert_eq!(
                    actual >> lane & 1 != 0,
                    t.evaluate(l >> lane & 1 != 0, r >> lane & 1 != 0)
                );
            }
        }
    }
    #[test]
    fn mixed_factored_and_wide_program_uses_same_packed_source_and_pruning() {
        let k = 256usize;
        let wiring = (0..k).collect::<Vec<_>>();
        let terms = (0..4)
            .flat_map(|j| (32..k).map(move |i| vec![0, 1, 2 + j, i]))
            .collect::<Vec<_>>();
        let gate = WideAnfGate::from_monomials(
            wiring,
            terms,
            k,
            WideAnfLimits::new(1024, 1024, 4096, 4096, 4096),
        )
        .unwrap();
        let program = NativeAnfProgram::new(
            k,
            vec![
                NativeAnfOp::Wide(gate.clone()),
                NativeAnfOp::Truth2 {
                    left: k,
                    right: 3,
                    table: TruthTable2::XOR,
                },
            ],
            k + 1,
            limits(),
        )
        .unwrap();
        let off = program
            .prepare(WideAnfPruningPolicy::Unconditional, 0)
            .unwrap();
        let on = program
            .prepare(WideAnfPruningPolicy::Adaptive, 1 << 20)
            .unwrap();
        let mut input = vec![u64::MAX; k];
        input[0] = 0;
        input[3] = 0x123456;
        let mut scratch = vec![0; program.scratch_words()];
        let a = off.evaluate_lanes(&input, &mut scratch).unwrap();
        scratch.fill(u64::MAX);
        let b = on.evaluate_lanes(&input, &mut scratch).unwrap();
        assert_eq!(a.output, input[3]);
        assert_eq!(b.output, a.output);
        assert_eq!(
            (b.truth2_nodes, b.wide_nodes, b.pruned_wide_nodes),
            (1, 1, 1)
        );
        assert!(b.skipped_prefix_nodes > 0);
        assert!(program.prepare(WideAnfPruningPolicy::Adaptive, 0).is_err());
        assert!(on.evaluate_lanes(&input, &mut scratch[..1]).is_err());
    }
    #[test]
    fn selected_signals_are_exact_and_shape_refusal_is_atomic() {
        let p = NativeAnfProgram::new(
            2,
            vec![NativeAnfOp::Truth2 {
                left: 0,
                right: 1,
                table: TruthTable2::XOR,
            }],
            2,
            limits(),
        )
        .unwrap();
        let plan = p.prepare(WideAnfPruningPolicy::Unconditional, 0).unwrap();
        let mut scratch = vec![99; p.scratch_words()];
        let mut out = [77, 88];
        assert_eq!(
            plan.evaluate_selected_lanes(&[5, 6], &mut scratch, &[0, 3], &mut out),
            Err(NativeProgramError::ForwardSignal)
        );
        assert_eq!(out, [77, 88]);
        assert!(scratch.iter().all(|&x| x == 99));
        assert_eq!(
            plan.evaluate_selected_lanes(&[5, 6], &mut scratch[..1], &[0, 2], &mut out),
            Err(NativeProgramError::Budget)
        );
        assert_eq!(out, [77, 88]);
        let receipt = plan
            .evaluate_selected_lanes(&[5, 6], &mut scratch, &[0, 2], &mut out)
            .unwrap();
        assert_eq!(out, [5, 3]);
        assert_eq!(receipt.truth2_nodes, 1);
        assert_eq!(receipt.output, 3);
    }
    #[test]
    fn rejects_forward_refs_and_payload_limits() {
        let bad = NativeAnfOp::Truth2 {
            left: 2,
            right: 0,
            table: TruthTable2::AND,
        };
        assert!(matches!(
            NativeAnfProgram::new(2, vec![bad], 2, limits()),
            Err(NativeProgramError::ForwardSignal)
        ));
        let mut restricted = limits();
        restricted.max_program_payload_bytes = 0;
        assert!(matches!(
            NativeAnfProgram::new(
                2,
                vec![NativeAnfOp::Truth2 {
                    left: 0,
                    right: 1,
                    table: TruthTable2::XOR
                }],
                2,
                restricted
            ),
            Err(NativeProgramError::Budget)
        ));
    }
}

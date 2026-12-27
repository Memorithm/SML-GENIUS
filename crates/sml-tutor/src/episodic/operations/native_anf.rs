//! Native factored/wide arithmetic for the *already selected* numeric lesson
//! operator. No selector weights, evidence choice or parser semantics change.
use super::extended::ir::{
    render_native_wide, IrError, NativeIntegerPlan, NumericIrGraph, Operator,
};
use sml_core::anf_integer::{CarryPlan, IntegerProgram, Op, ResultWord};
use sml_core::{
    anf_native_program::{
        NativeAnfOp, NativeAnfProgram, NativeProgramError, NativeProgramLimits,
        NativeProgramReceipt,
    },
    anf_wide_sparse::{WideAnfGate, WideAnfLimits, WideAnfPruningPolicy},
    train::TruthTable2,
    tutor::hash::Digest,
};

const BITS: usize = 20;
const INPUTS: usize = 2 * BITS + 1;
const ZERO: usize = INPUTS - 1;
const MAX_VALUE: u32 = 999_999;

struct Circuit {
    graph: NativeAnfProgram,
    outputs: Vec<usize>,
    scratch: Vec<u64>,
}
struct Builder(Vec<NativeAnfOp>);
impl Builder {
    fn truth(&mut self, a: usize, b: usize, table: TruthTable2) -> usize {
        let out = INPUTS + self.0.len();
        self.0.push(NativeAnfOp::Truth2 {
            left: a,
            right: b,
            table,
        });
        out
    }
    fn wide(
        &mut self,
        a: usize,
        b: usize,
        c: usize,
        borrow: bool,
    ) -> Result<usize, NativeProgramError> {
        let out = INPUTS + self.0.len();
        // Carry = ab ^ ac ^ bc. Borrow = b ^ c ^ ab ^ ac ^ bc.
        let mut terms = vec![vec![0, 1], vec![0, 2], vec![1, 2]];
        if borrow {
            terms.extend([vec![1], vec![2]]);
        }
        let gate = WideAnfGate::from_monomials(
            vec![a, b, c],
            terms,
            out,
            WideAnfLimits::new(3, 5, 8, 5, 16),
        )?;
        self.0.push(NativeAnfOp::Wide(gate));
        Ok(out)
    }
    fn chain(
        &mut self,
        reverse: bool,
        subtract: bool,
    ) -> Result<(Vec<usize>, usize), NativeProgramError> {
        let (a, b) = if reverse { (BITS, 0) } else { (0, BITS) };
        let mut carry = ZERO;
        let mut bits = Vec::with_capacity(BITS);
        for i in 0..BITS {
            let propagate = self.truth(a + i, b + i, TruthTable2::XOR);
            bits.push(self.truth(propagate, carry, TruthTable2::XOR));
            carry = self.wide(a + i, b + i, carry, subtract)?;
        }
        Ok((bits, carry))
    }
    fn finish(self, outputs: Vec<usize>) -> Result<Circuit, NativeProgramError> {
        let top = *outputs.last().ok_or(NativeProgramError::Shape)?;
        let graph = NativeAnfProgram::new(
            INPUTS,
            self.0,
            top,
            NativeProgramLimits {
                max_inputs: INPUTS,
                max_operations: 256,
                max_program_payload_bytes: 1 << 20,
                max_scratch_words: 1024,
            },
        )?;
        let scratch = vec![0; graph.scratch_words()];
        Ok(Circuit {
            graph,
            outputs,
            scratch,
        })
    }
}
impl Circuit {
    fn add() -> Result<Self, NativeProgramError> {
        let mut b = Builder(Vec::new());
        let (mut outputs, carry) = b.chain(false, false)?;
        outputs.push(carry);
        b.finish(outputs)
    }
    fn gap() -> Result<Self, NativeProgramError> {
        let mut b = Builder(Vec::new());
        let (forward, borrow) = b.chain(false, true)?;
        let (reverse, _) = b.chain(true, true)?;
        // Select a-b when a>=b, b-a otherwise, using only the computed
        // borrow bit. No host comparison or arithmetic result is injected.
        let mut outputs = Vec::with_capacity(BITS);
        for (f, r) in forward.into_iter().zip(reverse) {
            let delta = b.truth(f, r, TruthTable2::XOR);
            let selected = b.truth(delta, borrow, TruthTable2::AND);
            outputs.push(b.truth(f, selected, TruthTable2::XOR));
        }
        b.finish(outputs)
    }
    fn run(
        &mut self,
        pairs: &[(u32, u32)],
        values: &mut [u32],
    ) -> Result<NativeProgramReceipt, NativeProgramError> {
        if pairs.is_empty()
            || pairs.len() > 64
            || values.len() != pairs.len()
            || pairs.iter().any(|&(a, b)| a > MAX_VALUE || b > MAX_VALUE)
        {
            return Err(NativeProgramError::Shape);
        }
        let mut input = [0u64; INPUTS];
        for (lane, &(a, b)) in pairs.iter().enumerate() {
            for i in 0..BITS {
                input[i] |= u64::from((a >> i) & 1) << lane;
                input[BITS + i] |= u64::from((b >> i) & 1) << lane;
            }
        }
        let plan = self.graph.prepare(WideAnfPruningPolicy::Unconditional, 0)?;
        let mut bitplanes = [0u64; BITS + 1];
        let receipt = plan.evaluate_selected_lanes(
            &input,
            &mut self.scratch,
            &self.outputs,
            &mut bitplanes[..self.outputs.len()],
        )?;
        // Reassemble the returned native signal planes, never recompute the operation.
        for (lane, value) in values.iter_mut().enumerate() {
            *value = 0;
            for (i, &word) in bitplanes[..self.outputs.len()].iter().enumerate() {
                *value |= ((word >> lane & 1) as u32) << i;
            }
        }
        Ok(receipt)
    }
}

/// Replay identity for an explicitly compiled IR execution.
/// A READ is marked identity-only; semantic grounding is not certified.
#[derive(Clone, Debug)]
pub struct NumericIrAudit {
    pub graph: NumericIrGraph,
    pub graph_digest: Digest,
    pub result_digest: Digest,
    pub backend: &'static str,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NumericIrExecutionError {
    Ir(IrError),
    Native(NativeProgramError),
    Parity,
}
impl std::fmt::Display for NumericIrExecutionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for NumericIrExecutionError {}
impl From<IrError> for NumericIrExecutionError {
    fn from(e: IrError) -> Self {
        Self::Ir(e)
    }
}
impl From<NativeProgramError> for NumericIrExecutionError {
    fn from(e: NativeProgramError) -> Self {
        Self::Native(e)
    }
}

/// Opt-in wide result without changing the existing R1 `u32` ABI.
#[derive(Clone, Debug)]
pub struct WideNumericIrAudit {
    pub value: String,
    pub graph_digest: Digest,
    pub result_digest: Digest,
    pub dimension: Vec<(String, i8)>,
    pub receipts: Vec<NativeProgramReceipt>,
}
/// Separate, reusable wide arithmetic circuits. No fallback to the old
/// selector or reference arithmetic. Width is fixed at 512 for this first
/// slice; later adaptive admission can select a smaller proven circuit.
pub struct WideNumericAnfExecutor {
    add: IntegerProgram,
    sub: IntegerProgram,
}
impl WideNumericAnfExecutor {
    pub fn new() -> Result<Self, NativeProgramError> {
        let limits = NativeProgramLimits {
            max_inputs: 1025,
            max_operations: 16384,
            max_program_payload_bytes: 8 << 20,
            max_scratch_words: 32768,
        };
        Ok(Self {
            add: IntegerProgram::new(512, Op::Add, CarryPlan::Ripple, limits)?,
            sub: IntegerProgram::new(512, Op::Sub, CarryPlan::Ripple, limits)?,
        })
    }
    pub fn execute(
        &mut self,
        graph: &NumericIrGraph,
        q: &str,
        p: &str,
    ) -> Result<WideNumericIrAudit, NumericIrExecutionError> {
        let plan = graph.native_wide_plan(q, p)?;
        let mut bytes = graph.canonical_bytes(q, p)?;
        let graph_digest = Digest::of(&bytes);
        let (x, y) = (plan.left, plan.right);
        let mut output = [ResultWord::default()];
        let mut receipts = Vec::with_capacity(2);
        let value = if plan.operator == Operator::Add {
            receipts.push(self.add.run(&[(x, y)], &mut output)?);
            render_native_wide(output[0].words, output[0].carry_or_borrow)
        } else {
            receipts.push(self.sub.run(&[(x, y)], &mut output)?);
            if output[0].carry_or_borrow {
                // Calculate the reverse magnitude on the actual native circuit,
                // never by negating/recomputing a truncated host value.
                receipts.push(self.sub.run(&[(y, x)], &mut output)?);
                if output[0].carry_or_borrow {
                    return Err(NumericIrExecutionError::Parity);
                }
                let m = render_native_wide(output[0].words, false);
                if plan.operator == Operator::Sub {
                    format!("-{m}")
                } else {
                    m
                }
            } else {
                render_native_wide(output[0].words, false)
            }
        };
        if value != plan.reference_value {
            return Err(NumericIrExecutionError::Parity);
        }
        bytes.extend_from_slice(b"SML-NUMERIC-IR-WIDE-RESULT-v1");
        bytes.extend_from_slice(&512u64.to_le_bytes());
        bytes.extend_from_slice(&(value.len() as u64).to_le_bytes());
        bytes.extend_from_slice(value.as_bytes());
        bytes.extend_from_slice(b"native_anf_cpu_ripple");
        let result_digest = Digest::of(&bytes);
        Ok(WideNumericIrAudit {
            value,
            graph_digest,
            result_digest,
            dimension: plan.dimension,
            receipts,
        })
    }
}

/// Reuses each arithmetic DAG and scratch across model requests.
pub struct NumericAnfExecutor {
    sum: Circuit,
    gap: Circuit,
}
impl NumericAnfExecutor {
    pub fn new() -> Result<Self, NativeProgramError> {
        Ok(Self {
            sum: Circuit::add()?,
            gap: Circuit::gap()?,
        })
    }
    /// Compile only the supported normalized integer IR plan. The native result is
    /// authoritative; the scalar reference is a parity check, never fallback.
    pub fn execute_ir(
        &mut self,
        graph: NumericIrGraph,
        q: &str,
        passage: &str,
    ) -> Result<(u32, Option<NativeProgramReceipt>, NumericIrAudit), NumericIrExecutionError> {
        let bytes = graph.canonical_bytes(q, passage)?;
        let plan = graph.native_integer_plan(q, passage)?;
        let (value, receipt, backend) = match plan {
            NativeIntegerPlan::Read(a) => (a, None, "identity_read"),
            NativeIntegerPlan::Add(a, b) => {
                let (v, r) = self.execute(false, a, b)?;
                (v, Some(r), "native_anf_cpu")
            }
            NativeIntegerPlan::AbsGap(a, b) => {
                let (v, r) = self.execute(true, a, b)?;
                (v, Some(r), "native_anf_cpu")
            }
        };
        let expected = graph.evaluate(q, passage)?;
        if expected.value != value.to_string() {
            return Err(NumericIrExecutionError::Parity);
        }
        let graph_digest = Digest::of(&bytes);
        let mut result_bytes = bytes;
        result_bytes.extend_from_slice(b"SML-NUMERIC-IR-RESULT-v1");
        result_bytes.extend_from_slice(&value.to_le_bytes());
        result_bytes.extend_from_slice(backend.as_bytes());
        let result_digest = Digest::of(&result_bytes);
        Ok((
            value,
            receipt,
            NumericIrAudit {
                graph,
                graph_digest,
                result_digest,
                backend,
            },
        ))
    }

    pub(super) fn execute(
        &mut self,
        is_gap: bool,
        a: u32,
        b: u32,
    ) -> Result<(u32, NativeProgramReceipt), NativeProgramError> {
        let mut result = [0];
        let circuit = if is_gap { &mut self.gap } else { &mut self.sum };
        let receipt = circuit.run(&[(a, b)], &mut result)?;
        Ok((result[0], receipt))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn packed_native_arithmetic_parity_and_bounds() {
        let mut exec = NumericAnfExecutor::new().unwrap();
        let boundary = [
            0, 1, 2, 3, 7, 8, 255, 256, 32767, 32768, 524287, 524288, 999998, 999999,
        ];
        let mut pairs = Vec::new();
        for a in boundary {
            for b in boundary {
                pairs.push((a, b));
            }
        }
        let mut x = 0x5bde1234u32;
        for _ in 0..16384 {
            x = x.wrapping_mul(1664525).wrapping_add(1013904223);
            let a = x % 1_000_000;
            x = x.wrapping_mul(1664525).wrapping_add(1013904223);
            let b = x % 1_000_000;
            pairs.push((a, b));
        }
        for chunk in pairs.chunks(64) {
            let mut out = vec![0; chunk.len()];
            let r = exec.sum.run(chunk, &mut out).unwrap();
            assert_eq!((r.wide_nodes, r.truth2_nodes), (20, 40));
            for (&(a, b), &v) in chunk.iter().zip(&out) {
                assert_eq!(v, a + b);
            }
            let r = exec.gap.run(chunk, &mut out).unwrap();
            assert_eq!((r.wide_nodes, r.truth2_nodes), (40, 140));
            for (&(a, b), &v) in chunk.iter().zip(&out) {
                assert_eq!(v, a.abs_diff(b));
            }
        }
        let mut out = [77];
        assert_eq!(
            exec.sum.run(&[(1_000_000, 0)], &mut out),
            Err(NativeProgramError::Shape)
        );
        assert_eq!(out, [77]);
        assert_eq!(exec.gap.run(&[], &mut out), Err(NativeProgramError::Shape));
        assert_eq!(out, [77]);
    }
}

//! Original bounded arithmetic lowering prototype for the native factored ANF engine.
//! Each u64 signal stores 64 independent cases, not a 64-bit arithmetic operand.
use crate::{
    anf_native_program::{
        NativeAnfOp, NativeAnfProgram, NativeProgramError, NativeProgramLimits,
        NativeProgramReceipt,
    },
    anf_wide_sparse::{WideAnfGate, WideAnfLimits, WideAnfPruningPolicy},
    train::TruthTable2,
};

#[path = "anf_integer/natural.rs"]
pub mod natural;

pub const MAX_BITS: usize = 512;
pub type Words = [u64; MAX_BITS / 64];
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Op {
    Add,
    Sub,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CarryPlan {
    Ripple,
    Prefix,
}
#[derive(Clone, Copy, Default, Debug, Eq, PartialEq)]
pub struct ResultWord {
    pub words: Words,
    pub carry_or_borrow: bool,
    pub signed_overflow: bool,
    pub zero: bool,
    pub signed_less: bool,
}
struct Builder {
    inputs: usize,
    ops: Vec<NativeAnfOp>,
    limits: NativeProgramLimits,
    payload: usize,
    wide_scratch: usize,
}
impl Builder {
    fn push(&mut self, op: NativeAnfOp) -> Result<usize, NativeProgramError> {
        if self.ops.len() >= self.limits.max_operations {
            return Err(NativeProgramError::Budget);
        }
        let (extra, work) = match &op {
            NativeAnfOp::Truth2 { .. } => (0, 0),
            NativeAnfOp::Wide(g) => (g.payload_bytes(), g.scratch_words()),
        };
        let bytes = self
            .payload
            .checked_add(std::mem::size_of::<NativeAnfOp>())
            .and_then(|n| n.checked_add(extra))
            .ok_or(NativeProgramError::Budget)?;
        let wide_scratch = self.wide_scratch.max(work);
        let scratch = self
            .inputs
            .checked_add(self.ops.len() + 1)
            .and_then(|n| n.checked_add(wide_scratch))
            .ok_or(NativeProgramError::Budget)?;
        if bytes > self.limits.max_program_payload_bytes || scratch > self.limits.max_scratch_words
        {
            return Err(NativeProgramError::Budget);
        }
        self.ops
            .try_reserve(1)
            .map_err(|_| NativeProgramError::Allocation)?;
        let out = self.inputs + self.ops.len();
        self.ops.push(op);
        self.payload = bytes;
        self.wide_scratch = wide_scratch;
        Ok(out)
    }
    fn gate(
        &mut self,
        a: usize,
        b: usize,
        table: TruthTable2,
    ) -> Result<usize, NativeProgramError> {
        self.push(NativeAnfOp::Truth2 {
            left: a,
            right: b,
            table,
        })
    }
    fn carry(&mut self, a: usize, b: usize, c: usize, op: Op) -> Result<usize, NativeProgramError> {
        let mut terms = vec![vec![0, 1], vec![0, 2], vec![1, 2]];
        if op == Op::Sub {
            terms.extend([vec![1], vec![2]]);
        }
        let out = self.inputs + self.ops.len();
        self.push(NativeAnfOp::Wide(WideAnfGate::from_monomials(
            vec![a, b, c],
            terms,
            out,
            WideAnfLimits::new(3, 5, 8, 5, 16),
        )?))
    }
    fn or_reduce(&mut self, mut bits: Vec<usize>) -> Result<usize, NativeProgramError> {
        while bits.len() > 1 {
            let mut next = Vec::with_capacity(bits.len().div_ceil(2));
            for pair in bits.chunks(2) {
                next.push(if pair.len() == 1 {
                    pair[0]
                } else {
                    self.gate(pair[0], pair[1], TruthTable2::OR)?
                });
            }
            bits = next;
        }
        bits.first().copied().ok_or(NativeProgramError::Shape)
    }
}

/// The validated native program is reusable. All results, including arithmetic flags,
/// are selected from actual native signal planes, never recomputed on the host.
pub struct IntegerProgram {
    width: usize,
    op: Op,
    program: NativeAnfProgram,
    selected: Vec<usize>,
    input: Vec<u64>,
    scratch: Vec<u64>,
    output: Vec<u64>,
}
impl IntegerProgram {
    pub fn new(
        width: usize,
        op: Op,
        topology: CarryPlan,
        limits: NativeProgramLimits,
    ) -> Result<Self, NativeProgramError> {
        if !(1..=MAX_BITS).contains(&width) {
            return Err(NativeProgramError::Shape);
        }
        let n = 2 * width + 1;
        let z = n - 1;
        if n > limits.max_inputs || n >= limits.max_scratch_words {
            return Err(NativeProgramError::Budget);
        }
        let mut b = Builder {
            inputs: n,
            ops: Vec::new(),
            limits,
            payload: 0,
            wide_scratch: 0,
        };
        let not = |b: &mut Builder, x| {
            b.gate(
                x,
                z,
                TruthTable2::new(0b0101).expect("valid NOT-left truth table"),
            )
        };
        let mut xor = Vec::with_capacity(width);
        for i in 0..width {
            xor.push(b.gate(i, width + i, TruthTable2::XOR)?);
        }
        let mut carries = Vec::with_capacity(width + 1);
        carries.push(z);
        match topology {
            CarryPlan::Ripple => {
                for i in 0..width {
                    carries.push(b.carry(i, width + i, carries[i], op)?);
                }
            }
            CarryPlan::Prefix => {
                // Sklansky prefix of (generate, propagate) blocks. For subtraction
                // g=~a&b and p=~(a^b). g and p are disjoint, so OR==XOR here.
                let mut g = Vec::with_capacity(width);
                let mut p = Vec::with_capacity(width);
                for (i, &x) in xor.iter().enumerate() {
                    let a = if op == Op::Add { i } else { not(&mut b, i)? };
                    g.push(b.gate(a, width + i, TruthTable2::AND)?);
                    p.push(if op == Op::Add { x } else { not(&mut b, x)? });
                }
                let mut stride = 1;
                while stride < width {
                    for block in (0..width).step_by(2 * stride) {
                        let pivot = block + stride - 1;
                        if pivot >= width {
                            continue;
                        }
                        let (gp, pp) = (g[pivot], p[pivot]);
                        for j in block + stride..(block + 2 * stride).min(width) {
                            let carried = b.gate(p[j], gp, TruthTable2::AND)?;
                            g[j] = b.gate(g[j], carried, TruthTable2::XOR)?;
                            p[j] = b.gate(p[j], pp, TruthTable2::AND)?;
                        }
                    }
                    stride *= 2;
                }
                carries.extend(g);
            }
        }
        let mut selected = Vec::with_capacity(width + 4);
        for i in 0..width {
            selected.push(b.gate(xor[i], carries[i], TruthTable2::XOR)?);
        }
        let msb = selected[width - 1];
        let sign_diff = xor[width - 1];
        let sign_change = b.gate(width - 1, msb, TruthTable2::XOR)?;
        let ov_sign = if op == Op::Add {
            not(&mut b, sign_diff)?
        } else {
            sign_diff
        };
        let overflow = b.gate(ov_sign, sign_change, TruthTable2::AND)?;
        let any = b.or_reduce(selected.clone())?;
        let zero = not(&mut b, any)?;
        let signed_less = if op == Op::Sub {
            b.gate(msb, overflow, TruthTable2::XOR)?
        } else {
            z
        };
        selected.extend([carries[width], overflow, zero, signed_less]);
        let program = NativeAnfProgram::new(n, b.ops, carries[width], limits)?;
        fn zeros(n: usize) -> Result<Vec<u64>, NativeProgramError> {
            let mut a = Vec::new();
            a.try_reserve_exact(n)
                .map_err(|_| NativeProgramError::Allocation)?;
            a.resize(n, 0);
            Ok(a)
        }
        let scratch = zeros(program.scratch_words())?;
        Ok(Self {
            width,
            op,
            program,
            selected,
            input: zeros(n)?,
            scratch,
            output: zeros(width + 4)?,
        })
    }
    pub fn operations(&self) -> usize {
        self.program.operations()
    }
    pub fn scratch_words(&self) -> usize {
        self.program.scratch_words()
    }
    pub fn payload_bytes(&self) -> usize {
        self.program.payload_bytes()
    }
    fn valid(&self, x: &Words) -> bool {
        let w = self.width / 64;
        let r = self.width % 64;
        if r == 0 {
            x[w..].iter().all(|&v| v == 0)
        } else {
            (x[w] >> r) == 0 && x[w + 1..].iter().all(|&v| v == 0)
        }
    }
    pub fn run(
        &mut self,
        pairs: &[(Words, Words)],
        out: &mut [ResultWord],
    ) -> Result<NativeProgramReceipt, NativeProgramError> {
        if pairs.is_empty()
            || pairs.len() > 64
            || out.len() != pairs.len()
            || pairs.iter().any(|(a, b)| !self.valid(a) || !self.valid(b))
        {
            return Err(NativeProgramError::Shape);
        }
        self.input.fill(0);
        for (lane, (a, b)) in pairs.iter().enumerate() {
            for i in 0..self.width {
                self.input[i] |= ((a[i / 64] >> (i % 64)) & 1) << lane;
                self.input[self.width + i] |= ((b[i / 64] >> (i % 64)) & 1) << lane;
            }
        }
        let plan = self
            .program
            .prepare(WideAnfPruningPolicy::Unconditional, 0)?;
        let receipt = plan.evaluate_selected_lanes(
            &self.input,
            &mut self.scratch,
            &self.selected,
            &mut self.output,
        )?;
        for (lane, item) in out.iter_mut().enumerate() {
            let mut x = ResultWord::default();
            for i in 0..self.width {
                x.words[i / 64] |= ((self.output[i] >> lane) & 1) << (i % 64);
            }
            let flag = |i: usize| (self.output[self.width + i] >> lane) & 1 != 0;
            x.carry_or_borrow = flag(0);
            x.signed_overflow = flag(1);
            x.zero = flag(2);
            x.signed_less = self.op == Op::Sub && flag(3);
            *item = x;
        }
        Ok(receipt)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn limits() -> NativeProgramLimits {
        NativeProgramLimits {
            max_inputs: 1025,
            max_operations: 16384,
            max_program_payload_bytes: 8 << 20,
            max_scratch_words: 32768,
        }
    }
    fn mask(mut x: Words, n: usize) -> Words {
        let q = n / 64;
        let r = n % 64;
        if r == 0 {
            x[q..].fill(0);
        } else {
            x[q] &= (1u64 << r) - 1;
            x[q + 1..].fill(0);
        }
        x
    }
    fn sign(x: &Words, n: usize) -> bool {
        (x[(n - 1) / 64] >> ((n - 1) % 64)) & 1 != 0
    }
    // Independent word-level arithmetic; width overflow is checked after exact
    // limb addition, and borrow is a lexicographic unsigned comparison.
    fn oracle(a: Words, b: Words, n: usize, op: Op) -> ResultWord {
        let mut raw = [0u64; 8];
        let mut carry = 0u128;
        let mut borrow = false;
        for i in 0..8 {
            match op {
                Op::Add => {
                    let v = a[i] as u128 + b[i] as u128 + carry;
                    raw[i] = v as u64;
                    carry = v >> 64;
                }
                Op::Sub => {
                    let (t, b0) = a[i].overflowing_sub(b[i]);
                    let (v, b1) = t.overflowing_sub(u64::from(borrow));
                    raw[i] = v;
                    borrow = b0 || b1;
                }
            }
        }
        let words = mask(raw, n);
        let carry_or_borrow = if op == Op::Add {
            carry != 0 || raw != words
        } else {
            a.iter().rev().cmp(b.iter().rev()).is_lt()
        };
        let sa = sign(&a, n);
        let sb = sign(&b, n);
        let sr = sign(&words, n);
        ResultWord {
            words,
            carry_or_borrow,
            signed_overflow: if op == Op::Add {
                sa == sb && sa != sr
            } else {
                sa != sb && sa != sr
            },
            zero: words == [0; 8],
            signed_less: op == Op::Sub
                && if sa != sb {
                    sa
                } else {
                    a.iter().rev().cmp(b.iter().rev()).is_lt()
                },
        }
    }
    fn check(n: usize, pairs: &[(Words, Words)], op: Op) {
        let mut ripple = IntegerProgram::new(n, op, CarryPlan::Ripple, limits()).unwrap();
        let mut prefix = IntegerProgram::new(n, op, CarryPlan::Prefix, limits()).unwrap();
        for chunk in pairs.chunks(64) {
            let mut r = vec![ResultWord::default(); chunk.len()];
            let mut p = r.clone();
            let rr = ripple.run(chunk, &mut r).unwrap();
            let pr = prefix.run(chunk, &mut p).unwrap();
            assert_eq!(rr.wide_nodes + rr.truth2_nodes, ripple.operations());
            assert_eq!(
                rr.output,
                r.iter().enumerate().fold(0u64, |acc, (i, v)| acc
                    | (u64::from(v.carry_or_borrow) << i))
            );
            assert_eq!(pr.wide_nodes + pr.truth2_nodes, prefix.operations());
            assert_eq!(
                pr.output,
                p.iter().enumerate().fold(0u64, |acc, (i, v)| acc
                    | (u64::from(v.carry_or_borrow) << i))
            );
            for ((a, b), (x, y)) in chunk.iter().zip(r.iter().zip(&p)) {
                let want = oracle(*a, *b, n, op);
                assert_eq!(*x, want, "ripple width {n}");
                assert_eq!(*y, want, "prefix width {n}");
            }
        }
        println!("width={n} op={op:?} cases={} ripple_ops={} prefix_ops={} ripple_scratch={} prefix_scratch={} ripple_payload={} prefix_payload={}",pairs.len(),ripple.operations(),prefix.operations(),ripple.scratch_words(),prefix.scratch_words(),ripple.payload_bytes(),prefix.payload_bytes());
    }
    #[test]
    fn exhaustive_small() {
        for n in 1..=8 {
            let pairs = (0..1u64 << n)
                .flat_map(|a| {
                    (0..1u64 << n).map(move |b| {
                        let mut x = [0; 8];
                        let mut y = [0; 8];
                        x[0] = a;
                        y[0] = b;
                        (x, y)
                    })
                })
                .collect::<Vec<_>>();
            for op in [Op::Add, Op::Sub] {
                check(n, &pairs, op);
            }
        }
    }
    #[test]
    fn wide_adversarial() {
        let mut state = 0x9e3779b97f4a7c15u64;
        let mut rng = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for n in [31, 32, 63, 64, 65, 127, 128, 255, 256, 511, 512] {
            let max = mask([u64::MAX; 8], n);
            let mut one = [0; 8];
            one[0] = 1;
            let mut high = [0; 8];
            high[(n - 1) / 64] = 1 << ((n - 1) % 64);
            let zero = [0; 8];
            let mut pairs = vec![
                (max, one),
                (zero, one),
                (one, max),
                (max, max),
                (high, high),
                (high, one),
                (one, high),
                (zero, zero),
                (max, zero),
                (zero, max),
            ];
            for _ in 0..4096 {
                let a = mask(std::array::from_fn(|_| rng()), n);
                let b = mask(std::array::from_fn(|_| rng()), n);
                pairs.push((a, b));
            }
            for op in [Op::Add, Op::Sub] {
                check(n, &pairs, op);
            }
        }
    }
    #[test]
    fn refuse() {
        assert!(IntegerProgram::new(0, Op::Add, CarryPlan::Ripple, limits()).is_err());
        assert!(IntegerProgram::new(513, Op::Add, CarryPlan::Prefix, limits()).is_err());
        assert!(IntegerProgram::new(
            512,
            Op::Add,
            CarryPlan::Prefix,
            NativeProgramLimits {
                max_operations: 32,
                ..limits()
            }
        )
        .is_err());
        for topology in [CarryPlan::Ripple, CarryPlan::Prefix] {
            let exact = IntegerProgram::new(512, Op::Add, topology, limits()).unwrap();
            let bounded = NativeProgramLimits {
                max_inputs: 1025,
                max_operations: exact.operations(),
                max_program_payload_bytes: exact.payload_bytes(),
                max_scratch_words: exact.scratch_words(),
            };
            assert!(IntegerProgram::new(512, Op::Add, topology, bounded).is_ok());
            for too_tight in [
                NativeProgramLimits {
                    max_operations: bounded.max_operations - 1,
                    ..bounded
                },
                NativeProgramLimits {
                    max_program_payload_bytes: bounded.max_program_payload_bytes - 1,
                    ..bounded
                },
                NativeProgramLimits {
                    max_scratch_words: bounded.max_scratch_words - 1,
                    ..bounded
                },
            ] {
                assert!(matches!(
                    IntegerProgram::new(512, Op::Add, topology, too_tight),
                    Err(NativeProgramError::Budget)
                ));
            }
        }
        let mut c = IntegerProgram::new(65, Op::Add, CarryPlan::Prefix, limits()).unwrap();
        let mut bad = [0u64; 8];
        bad[1] = 2;
        let mut out = [ResultWord {
            words: [42; 8],
            ..ResultWord::default()
        }];
        assert!(c.run(&[(bad, [0; 8])], &mut out).is_err());
        assert_eq!(out[0].words, [42; 8]);
    }
}

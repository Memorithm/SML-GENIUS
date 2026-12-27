//! Unsigned streaming product and widened sums on the native truth2 backend.
//! The caller owns the gate budget. Decimal conversion is I/O only.
use super::{
    NativeAnfOp, NativeAnfProgram, NativeProgramError as Error, NativeProgramLimits, TruthTable2,
    WideAnfPruningPolicy, MAX_BITS,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arithmetic {
    Sum,
    Product,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Work {
    pub width: usize,
    pub passes: usize,
    pub gates: usize,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Natural(Vec<u64>);

impl Natural {
    // One lane, low plane first. Widths grow only from native output wires.
    pub fn from_decimal(s: &str) -> Result<Self, Error> {
        if s.is_empty() || s.len() > 155 || !s.bytes().all(|c| c.is_ascii_digit()) {
            return Err(Error::Shape);
        }
        let mut bits = vec![0];
        for byte in s.bytes() {
            let mut carry = u64::from(byte - b'0');
            for v in &mut bits {
                let d = *v * 10 + carry;
                *v = d & 1;
                carry = d >> 1;
            }
            while carry != 0 {
                if bits.len() >= MAX_BITS {
                    return Err(Error::Shape);
                }
                bits.push(carry & 1);
                carry >>= 1;
            }
        }
        Ok(Self(bits))
    }
    pub fn decimal(&self) -> String {
        let mut d = vec![0u8];
        for &plane in self.0.iter().rev() {
            let mut carry = plane as u8;
            for x in &mut d {
                let v = *x * 2 + carry;
                *x = v % 10;
                carry = v / 10;
            }
            if carry != 0 {
                d.push(carry)
            }
        }
        d.iter().rev().map(|x| char::from(b'0' + x)).collect()
    }
    pub fn bits(&self) -> usize {
        self.0.len()
    }

    pub fn work(&self, op: Arithmetic, other: &Self) -> Result<Work, Error> {
        let width = self.bits().max(other.bits());
        let (passes, per_bit) = match op {
            Arithmetic::Sum => (1, 5),
            Arithmetic::Product if width <= MAX_BITS => (self.bits().min(other.bits()), 6),
            _ => return Err(Error::Shape),
        };
        let gates = width
            .checked_mul(per_bit)
            .and_then(|n| n.checked_mul(passes))
            .ok_or(Error::Budget)?;
        Ok(Work {
            width,
            passes,
            gates,
        })
    }
}

// One row of full adders. A product reuses the same circuit on every
// multiplier plane. Shift wiring is a permutation of returned signals.
pub struct RowCircuit {
    op: Arithmetic,
    width: usize,
    circuit: NativeAnfProgram,
    outputs: Vec<usize>,
    scratch: Vec<u64>,
}
impl RowCircuit {
    pub fn compile(op: Arithmetic, width: usize, max_row_gates: usize) -> Result<Self, Error> {
        if width == 0 || (op == Arithmetic::Product && width > MAX_BITS) {
            return Err(Error::Shape);
        }
        let n = width
            .checked_mul(if op == Arithmetic::Product { 6 } else { 5 })
            .ok_or(Error::Budget)?;
        if n > max_row_gates {
            return Err(Error::Budget);
        }
        let inputs = 2 * width + 2;
        let signals = inputs.checked_add(n).ok_or(Error::Budget)?;
        let payload = n
            .checked_mul(size_of::<NativeAnfOp>())
            .ok_or(Error::Budget)?;
        let mut ops = Vec::new();
        ops.try_reserve_exact(n).map_err(|_| Error::Allocation)?;
        let mut wire = |left, right, table| {
            let index = inputs + ops.len();
            ops.push(NativeAnfOp::Truth2 { left, right, table });
            index
        };
        let mut carry = inputs - 1;
        let mut outputs = Vec::with_capacity(width + 1);
        for i in 0..width {
            let x = if op == Arithmetic::Product {
                wire(i, inputs - 2, TruthTable2::AND)
            } else {
                i
            };
            let y = width + i;
            let prop = wire(x, y, TruthTable2::XOR);
            outputs.push(wire(prop, carry, TruthTable2::XOR));
            let g = wire(x, y, TruthTable2::AND);
            let u = wire(prop, carry, TruthTable2::AND);
            carry = wire(g, u, TruthTable2::XOR);
        }
        outputs.push(carry);
        let circuit = NativeAnfProgram::new(
            inputs,
            ops,
            carry,
            NativeProgramLimits {
                max_inputs: inputs,
                max_operations: n,
                max_program_payload_bytes: payload,
                max_scratch_words: signals,
            },
        )?;
        let scratch = vec![0; circuit.scratch_words()];
        Ok(Self {
            op,
            width,
            circuit,
            outputs,
            scratch,
        })
    }
    pub fn evaluate(
        &mut self,
        left: &Natural,
        right: &Natural,
        remaining: &mut usize,
    ) -> Result<(Natural, Work), Error> {
        let expected = left.work(self.op, right)?;
        if expected.width != self.width {
            return Err(Error::Shape);
        }
        *remaining = remaining.checked_sub(expected.gates).ok_or(Error::Budget)?;
        let (a, b) = if left.bits() >= right.bits() {
            (&left.0, &right.0)
        } else {
            (&right.0, &left.0)
        };
        let w = self.width;
        let mut input = vec![0; 2 * w + 2];
        input[..w].copy_from_slice(a);
        if self.op == Arithmetic::Sum {
            input[w..w + b.len()].copy_from_slice(b)
        }
        let mut row = vec![0; w + 1];
        let mut bits = Vec::with_capacity(w + expected.passes);
        let plan = self
            .circuit
            .prepare(WideAnfPruningPolicy::Unconditional, 0)?;
        let mut gates = 0;
        for &plane in b.iter().take(expected.passes) {
            input[2 * w] = plane;
            let receipt =
                plan.evaluate_selected_lanes(&input, &mut self.scratch, &self.outputs, &mut row)?;
            gates += receipt.truth2_nodes;
            if self.op == Arithmetic::Product {
                bits.push(row[0]);
                input[w..2 * w].copy_from_slice(&row[1..]);
            }
        }
        match self.op {
            Arithmetic::Sum => bits.extend(row),
            Arithmetic::Product => bits.extend_from_slice(&input[w..2 * w]),
        }
        if gates != expected.gates {
            return Err(Error::Shape);
        }
        while bits.len() > 1 && bits.last() == Some(&0) {
            bits.pop();
        }
        Ok((Natural(bits), Work { gates, ..expected }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn run(a: &Natural, b: &Natural, op: Arithmetic) -> Natural {
        let w = a.work(op, b).unwrap();
        let mut row = RowCircuit::compile(op, w.width, w.gates).unwrap();
        let mut limit = w.gates - 1;
        assert_eq!(row.evaluate(a, b, &mut limit), Err(Error::Budget));
        assert_eq!(limit, w.gates - 1);
        let mut limit = w.gates;
        let (x, m) = row.evaluate(a, b, &mut limit).unwrap();
        assert_eq!(m, w);
        assert_eq!(limit, 0);
        x
    }
    #[test]
    fn exact_small_words_and_carries() {
        for a in 0..32 {
            for b in 0..32 {
                let x = Natural::from_decimal(&a.to_string()).unwrap();
                let y = Natural::from_decimal(&b.to_string()).unwrap();
                assert_eq!(run(&x, &y, Arithmetic::Sum).decimal(), (a + b).to_string());
                assert_eq!(
                    run(&x, &y, Arithmetic::Product).decimal(),
                    (a * b).to_string()
                );
            }
        }
    }
    #[test]
    fn full_product_widens_without_saturating() {
        let x = Natural(vec![1; 512]);
        assert_eq!(Natural::from_decimal(&x.decimal()).unwrap(), x);
        let one = Natural::from_decimal("1").unwrap();
        let p = run(&x, &x, Arithmetic::Product);
        assert_eq!(p.bits(), 1024);
        // (2^512 - 1)^2 = 2^1024 - 2^513 + 1
        assert_eq!(p.0[0], 1);
        assert!(p.0[1..513].iter().all(|v| *v == 0));
        assert!(p.0[513..].iter().all(|v| *v == 1));
        assert_eq!(run(&p, &p, Arithmetic::Sum).bits(), 1025);
        assert_eq!(p.work(Arithmetic::Product, &one), Err(Error::Shape));
        assert_eq!(
            Natural::from_decimal(&run(&x, &one, Arithmetic::Sum).decimal()),
            Err(Error::Shape)
        );
    }
}

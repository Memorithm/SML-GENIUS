//! Projection to a normalized integer tape. A tape literal always points
//! back to a checked source occurrence and fraction component. The typed
//! IR is the parity oracle, never the source of the emitted answer.
use super::super::super::{Literal as Quantity, Node, NumericIrGraph, Operator, Profile, Role};
use super::{
    solve::Amount, Digest, Literal, Operation, Plan, Proof, Refusal, Relation, Source, Span,
};
use sml_core::{
    anf_integer::{
        natural::{Arithmetic, Natural, RowCircuit},
        CarryPlan, IntegerProgram, Op, ResultWord, Words,
    },
    anf_native_program::NativeProgramLimits,
};
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Tape {
    text: String,
    nodes: Vec<Node>,
    literals: Vec<Literal>,
}
impl Tape {
    pub(super) fn number(
        &mut self,
        row: usize,
        value: u64,
        scalar: bool,
        component: &'static str,
    ) -> usize {
        let node = self.nodes.len();
        let start = self.text.len();
        self.text.push_str(&value.to_string());
        let end = self.text.len();
        self.text.push_str(" units; ");
        let span = |start, end| Span {
            start,
            end,
            source: Source::Passage,
        };
        self.nodes.push(Node::Quantity(Quantity {
            number: span(start, end),
            object: (!scalar).then_some(span(end + 1, end + 6)),
            owner: None,
            role: Role::Measure,
            unit: None,
        }));
        self.literals.push(Literal {
            node,
            row,
            component,
            value,
        });
        node
    }
    pub(super) fn pair(&mut self, op: Operator, left: usize, right: usize) -> usize {
        let id = self.nodes.len();
        self.nodes.push(Node::Binary { op, left, right });
        id
    }
    fn edge(&mut self, row: usize, base: usize, role: Relation, a: Amount, inverse: bool) -> usize {
        let shift = |t: &mut Self, x, undo: bool| {
            if let Some((v, add)) = a.shift {
                let i = t.number(row, v, false, "offset");
                t.pair(
                    if add ^ undo {
                        Operator::Add
                    } else {
                        Operator::Sub
                    },
                    x,
                    i,
                )
            } else {
                x
            }
        };
        let base = if inverse {
            shift(self, base, true)
        } else {
            base
        };
        let relative = matches!(role, Relation::Reduce | Relation::Raise);
        let scalar = relative || role == Relation::Scale;
        let n = self.number(row, a.numerator, scalar, "numerator");
        if !scalar {
            let op = if (role == Relation::Plus) ^ inverse {
                Operator::Add
            } else {
                Operator::Sub
            };
            return self.pair(op, base, n);
        }
        let denom =
            (a.denominator != 1).then(|| self.number(row, a.denominator, true, "denominator"));
        let factor = match (role, denom) {
            (Relation::Raise, Some(d)) => self.pair(Operator::Add, d, n),
            (Relation::Reduce, Some(d)) => self.pair(Operator::Sub, d, n),
            _ => n,
        };
        let (mul, div) = if inverse {
            (denom, Some(factor))
        } else {
            (Some(factor), denom)
        };
        let top = mul.map_or(base, |k| self.pair(Operator::Mul, base, k));
        let result = div.map_or(top, |k| self.pair(Operator::Div, top, k));
        if inverse {
            result
        } else {
            shift(self, result, false)
        }
    }
    fn compose(&mut self, plan: &Plan, amounts: &[Amount]) -> Result<usize, Refusal> {
        let mut memo = BTreeMap::new();
        let mut root = None;
        for path in &plan.paths {
            let mut last = None;
            for step in path {
                let row = step.row;
                let id = if let Some(&known) = memo.get(&step.to) {
                    known
                } else {
                    let n = if let Some(base) = last {
                        self.edge(
                            row,
                            base,
                            plan.facts[row].relation,
                            amounts[row],
                            step.inverse,
                        )
                    } else {
                        self.number(row, amounts[row].numerator, false, "numerator")
                    };
                    memo.insert(&step.to, n);
                    n
                };
                last = Some(id)
            }
            let v = last.ok_or(Refusal::Proof)?;
            root = Some(if let Some(prev) = root {
                self.pair(
                    if plan.target.difference {
                        Operator::Sub
                    } else {
                        Operator::Add
                    },
                    prev,
                    v,
                )
            } else {
                v
            });
        }
        root.ok_or(Refusal::Missing)
    }
}

fn word(n: u64) -> Words {
    let mut a = Words::default();
    a[0] = n;
    a
}

// Restoring binary division. The remainder and quotient bits depend only
// on the ANF subtractor's borrow and difference. Lane shifts are wiring.
fn subtract(x: u64, y: u64, division: bool, left: &mut usize) -> Result<u64, Refusal> {
    if division && y == 0 {
        return Err(Refusal::Domain);
    }
    let width = (64 - (x | y).leading_zeros()).max(1) as usize;
    let limits = NativeProgramLimits {
        max_inputs: 2 * width + 1,
        max_operations: *left,
        max_program_payload_bytes: 8 << 20,
        max_scratch_words: 32768,
    };
    let mut sub = IntegerProgram::new(width, Op::Sub, CarryPlan::Ripple, limits)
        .map_err(|_| Refusal::Budget)?;
    let mut run = |a| {
        if sub.operations() > *left {
            return Err(Refusal::Budget);
        }
        let mut out = [ResultWord::default()];
        let r = sub
            .run(&[(word(a), word(y))], &mut out)
            .map_err(|_| Refusal::Proof)?;
        if r.truth2_nodes + r.wide_nodes != sub.operations() {
            return Err(Refusal::Proof);
        }
        *left -= sub.operations();
        Ok(out[0])
    };
    if !division {
        let d = run(x)?;
        return if d.carry_or_borrow {
            Err(Refusal::Domain)
        } else {
            Ok(d.words[0])
        };
    }
    let (mut rem, mut quotient) = (0, 0);
    for bit in (0..width).rev() {
        rem = (rem << 1) | ((x >> bit) & 1);
        let d = run(rem)?;
        if !d.carry_or_borrow {
            rem = d.words[0];
            quotient |= 1u64 << bit;
        }
    }
    if rem != 0 {
        return Err(Refusal::Domain);
    }
    Ok(quotient)
}

fn apply(
    op: Operator,
    x: u64,
    y: u64,
    remaining: &mut usize,
) -> Result<(&'static str, u64), Refusal> {
    match op {
        Operator::Add | Operator::Mul => {
            let (kind, name) = if op == Operator::Add {
                (Arithmetic::Sum, "add")
            } else {
                (Arithmetic::Product, "mul")
            };
            let input = |v: u64| Natural::from_decimal(&v.to_string()).map_err(|_| Refusal::Domain);
            let (a, b) = (input(x)?, input(y)?);
            let w = a.work(kind, &b).map_err(|_| Refusal::Budget)?;
            if w.gates > *remaining {
                return Err(Refusal::Budget);
            }
            let mut circuit =
                RowCircuit::compile(kind, w.width, *remaining).map_err(|_| Refusal::Budget)?;
            let (n, _) = circuit
                .evaluate(&a, &b, remaining)
                .map_err(|_| Refusal::Proof)?;
            Ok((name, n.decimal().parse().map_err(|_| Refusal::Domain)?))
        }
        Operator::Sub => Ok(("sub", subtract(x, y, false, remaining)?)),
        Operator::Div => Ok(("div", subtract(x, y, true, remaining)?)),
        _ => Err(Refusal::Proof),
    }
}

pub(super) fn execute(
    plan: &Plan,
    amounts: &[Amount],
    budget: usize,
    proof: &mut Proof,
) -> Result<u64, Refusal> {
    let mut tape = Tape::default();
    let root = tape.compose(plan, amounts)?;
    run(tape, root, budget, proof)
}

// Common parity and budget gate for both graph planners.
pub(super) fn run(
    tape: Tape,
    root: usize,
    budget: usize,
    proof: &mut Proof,
) -> Result<u64, Refusal> {
    let ir = NumericIrGraph {
        nodes: tape.nodes,
        root,
        profile: Profile::TypedReference,
        french: false,
    };
    let query = "How many units?";
    let oracle = ir
        .evaluate(query, &tape.text)
        .map_err(|_| Refusal::Domain)?;
    let canonical = ir
        .canonical_bytes(query, &tape.text)
        .map_err(|_| Refusal::Proof)?;
    proof.program = Some(Digest::of(&canonical).to_hex());
    proof.literals = tape.literals;
    let mut literals = proof.literals.iter();
    let mut remaining = budget;
    let mut values = Vec::new();
    for (node, op) in ir.nodes.iter().enumerate() {
        let expected = &oracle.trace[node].exact_base_value;
        let n = if let Node::Binary { op, left, right } = *op {
            let before = remaining;
            let run = apply(op, values[left], values[right], &mut remaining);
            proof.gates = budget - remaining;
            let (op, value) = run?;
            let native_parity = &value.to_string() == expected;
            proof.steps.push(Operation {
                node,
                op,
                left,
                right,
                gates: before - remaining,
                value,
                native_parity,
            });
            if !native_parity {
                return Err(Refusal::Proof);
            }
            value
        } else {
            let literal = literals.next().ok_or(Refusal::Proof)?;
            if literal.node != node || &literal.value.to_string() != expected {
                return Err(Refusal::Proof);
            }
            literal.value
        };
        values.push(n);
    }
    Ok(values[root])
}

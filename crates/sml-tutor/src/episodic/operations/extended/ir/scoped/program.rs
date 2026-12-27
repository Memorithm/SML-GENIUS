use super::*;
use sml_core::anf_integer::natural::{Arithmetic, Natural, RowCircuit};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Type {
    Units,
    Currency,
    CurrencyPerUnit,
}
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Op {
    Source { row: usize, field: Field },
    Extend { count: usize, price: usize },
    Combine { left: usize, right: usize },
}
#[derive(Debug, Serialize)]
pub struct Node {
    pub(super) op: Op,
    pub(super) dimension: Type,
}
#[derive(Debug, Serialize)]
pub struct Execution {
    pub node: usize,
    pub width: usize,
    pub passes: usize,
    pub truth2_gates: usize,
    pub output_bits: usize,
    pub exact: String,
    pub native_parity: bool,
    pub reused_circuit: bool,
}
fn push(nodes: &mut Vec<Node>, op: Op, dimension: Type) -> usize {
    let id = nodes.len();
    nodes.push(Node { op, dimension });
    id
}
/// One leaf or product per transaction. An explicit total is cheaper than a
/// product and is only usable after the independent consistency check.
pub(super) fn compose(p: &str, intent: &Intent, d: &mut Decision) -> Result<String> {
    let mut group = Vec::new();
    let mut currency = None;
    let dim = match intent.goal {
        Goal::Units => Type::Units,
        Goal::Spend => Type::Currency,
    };
    for (row, r) in d.records.iter().enumerate() {
        if r.selection != Selection::Included {
            continue;
        }
        let mut source = |field, dim| push(&mut d.graph, Op::Source { row, field }, dim);
        let id = if intent.goal == Goal::Units {
            source(Field::Count, Type::Units)
        } else {
            let field = if r.cell(Field::Amount).is_some() {
                Field::Amount
            } else {
                Field::Price
            };
            let (_, unit) = r
                .value(p, field)
                .ok_or(Refusal::Missing)?
                .split_once(' ')
                .ok_or(Refusal::Dimension)?;
            if currency.replace(unit).is_some_and(|c| c != unit) {
                return Err(Refusal::Dimension);
            }
            if field == Field::Amount {
                source(field, Type::Currency)
            } else {
                let count = source(Field::Count, Type::Units);
                let price = source(Field::Price, Type::CurrencyPerUnit);
                push(&mut d.graph, Op::Extend { count, price }, Type::Currency)
            }
        };
        group.push(id)
    }
    while group.len() > 1 {
        group = group
            .chunks(2)
            .map(|pair| {
                if let [a, b] = pair {
                    push(
                        &mut d.graph,
                        Op::Combine {
                            left: *a,
                            right: *b,
                        },
                        dim,
                    )
                } else {
                    pair[0]
                }
            })
            .collect();
    }
    d.root = Some(*group.first().ok_or(Refusal::Missing)?);
    Ok(currency.unwrap_or(&intent.item).to_owned())
}

pub(super) fn run(p: &str, d: &mut Decision) -> Result<String> {
    let mut remaining = d.gate_budget;
    let mut values: Vec<Natural> = Vec::new();
    let mut last: Option<(Arithmetic, usize, RowCircuit)> = None;
    for (index, n) in d.graph.iter().enumerate() {
        let (op, left, right) = match n.op {
            Op::Source { row, field } => {
                let raw = d.records[row].value(p, field).ok_or(Refusal::Binding)?;
                let token = raw
                    .split_ascii_whitespace()
                    .next()
                    .ok_or(Refusal::Missing)?;
                values.push(Natural::from_decimal(token).map_err(|_| Refusal::UnsupportedNumber)?);
                continue;
            }
            Op::Extend { count, price } => (Arithmetic::Product, count, price),
            Op::Combine { left, right } => (Arithmetic::Sum, left, right),
        };
        let a = values.get(left).ok_or(Refusal::Program)?;
        let b = values.get(right).ok_or(Refusal::Program)?;
        let work = a.work(op, b).map_err(|_| Refusal::Native)?;
        if work.gates > remaining {
            return Err(Refusal::Budget);
        }
        let reused = last
            .as_ref()
            .is_some_and(|(k, w, _)| *k == op && *w == work.width);
        if !reused {
            let start = Instant::now();
            last = Some((
                op,
                work.width,
                RowCircuit::compile(op, work.width, remaining).map_err(|_| Refusal::Native)?,
            ));
            d.timing.compile_ns += start.elapsed().as_nanos();
        }
        let start = Instant::now();
        let (value, receipt) = last
            .as_mut()
            .ok_or(Refusal::Native)?
            .2
            .evaluate(a, b, &mut remaining)
            .map_err(|_| Refusal::Native)?;
        d.timing.native_ns += start.elapsed().as_nanos();
        let exact = value.decimal();
        let start = Instant::now();
        let parity =
            exact == witness::arithmetic(&a.decimal(), &b.decimal(), op == Arithmetic::Product);
        d.timing.witness_ns += start.elapsed().as_nanos();
        d.steps.push(Execution {
            node: index,
            width: receipt.width,
            passes: receipt.passes,
            truth2_gates: receipt.gates,
            output_bits: value.bits(),
            exact,
            native_parity: parity,
            reused_circuit: reused,
        });
        if !parity {
            return Err(Refusal::Parity);
        }
        values.push(value);
    }
    values
        .get(d.root.ok_or(Refusal::Program)?)
        .map(Natural::decimal)
        .ok_or(Refusal::Program)
}

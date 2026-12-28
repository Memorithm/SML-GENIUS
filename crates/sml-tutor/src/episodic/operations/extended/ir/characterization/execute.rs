//! Grounded, unsigned stock changes. The model supplies the direction and
//! the ordered observations. The arithmetic result must come from native gates.
use super::super::{
    source_bounds, tag, whole_numeric_span, IrError, Literal, Node, NumericIrGraph, Operator,
    Profile, Role, Source, MAX_NODES, N,
};
use super::*;
use sml_core::{
    anf_integer::{CarryPlan, IntegerProgram, Op, ResultWord, Words},
    anf_native_program::{NativeProgramError, NativeProgramLimits},
    tutor::hash::Digest,
};

#[derive(Default, Debug, serde::Serialize)]
pub struct Proof {
    pub ir_sha256: Option<String>,
    pub leaves: Vec<Leaf>,
    pub steps: Vec<Step>,
    pub truth2: usize,
    pub wide: usize,
    pub gates: usize,
    #[serde(skip)]
    pub compile_ns: u128,
    #[serde(skip)]
    pub native_ns: u128,
}

#[derive(Debug, serde::Serialize)]
pub struct Leaf {
    pub node: usize,
    pub observation: usize,
    pub edge: Edge,
    // Half-open byte offsets in the passage.
    pub number: [usize; 2],
    pub item: [usize; 2],
    pub owner: [usize; 2],
    pub value: String,
}

#[derive(Debug, serde::Serialize)]
pub struct Step {
    pub node: usize,
    pub left: usize,
    pub right: usize,
    pub op: &'static str,
    pub width: usize,
    pub truth2: usize,
    pub wide: usize,
    pub gates: usize,
    pub value: String,
    pub native_parity: bool,
}

fn leaf(f: &Fact) -> Node {
    Node::Quantity(Literal {
        number: f.number,
        object: Some(f.item),
        owner: Some(f.owner),
        role: Role::Measure,
        unit: None,
    })
}

// Regress the target by one event, solve the remaining subgoal, then emit
// its consumer. Only prove() enters here, with a bound on recursion depth.
fn synthesize(facts: &[Fact], inverse: bool, nodes: &mut Vec<Node>) -> Result<usize, Refusal> {
    let (event, rest) = if inverse {
        facts.split_first()
    } else {
        facts.split_last()
    }
    .ok_or(Refusal::Missing)?;
    if rest.is_empty() {
        nodes.push(leaf(event));
    } else {
        let op = match (event.edge, inverse) {
            (Edge::Inflow, false) | (Edge::Outflow, true) => Operator::Add,
            (Edge::Outflow, false) | (Edge::Inflow, true) => Operator::Sub,
            _ => return Err(Refusal::Conflict),
        };
        let left = synthesize(rest, inverse, nodes)?;
        let right = nodes.len();
        nodes.push(leaf(event));
        nodes.push(Node::Binary { op, left, right });
    }
    Ok(nodes.len() - 1)
}

fn ir_error(e: IrError) -> Refusal {
    match e {
        IrError::Source => Refusal::Source,
        IrError::Arithmetic => Refusal::Domain,
        IrError::Dimension | IrError::Role => Refusal::Dimension,
        _ => Refusal::Proof,
    }
}

// Independently walk the proposed tree from its anchor. No freedom to
// substitute an equally valued source, reorder transfers or change a sign.
fn verify(
    q: &str,
    p: &str,
    form: Form,
    facts: &[Fact],
    g: &NumericIrGraph,
) -> Result<Vec<Leaf>, Refusal> {
    let (forward, anchor) = match form {
        Form::Forward => (true, Edge::Opening),
        Form::Inverse => (false, Edge::Closing),
        Form::Unsupported => return Err(Refusal::Unsupported),
    };
    if facts.is_empty()
        || g.profile != Profile::TypedReference
        || g.french
        || g.nodes.len() != 2 * facts.len() - 1
        || g.root != g.nodes.len() - 1
    {
        return Err(Refusal::Proof);
    }
    if facts
        .windows(2)
        .any(|s| s[0].number.end > s[1].number.start || s[0].index >= s[1].index)
    {
        return Err(Refusal::Source);
    }
    let label = |s: Span| tag(s.text(q, p).map_err(ir_error)?).map_err(ir_error);
    let owner = label(facts[0].owner)?;
    let item = label(facts[0].item)?;
    let mut leaves = Vec::with_capacity(facts.len());
    for k in 0..facts.len() {
        let f = &facts[if forward { k } else { facts.len() - 1 - k }];
        let node = (2 * k).saturating_sub(1);
        let Node::Quantity(lit) = &g.nodes[node] else {
            return Err(Refusal::Proof);
        };
        if lit.number != f.number
            || lit.owner != Some(f.owner)
            || lit.object != Some(f.item)
            || lit.unit.is_some()
            || lit.role != Role::Measure
        {
            return Err(Refusal::Proof);
        }
        if [f.number, f.item, f.owner]
            .iter()
            .any(|s| s.source != Source::Passage)
            || label(f.owner)? != owner
        {
            return Err(Refusal::Source);
        }
        if label(f.item)? != item {
            return Err(Refusal::Dimension);
        }
        if k == 0 {
            if f.edge != anchor {
                return Err(Refusal::Missing);
            }
        } else {
            let Node::Binary { op, left, right } = g.nodes[node + 1] else {
                return Err(Refusal::Proof);
            };
            let incoming = match op {
                Operator::Add => forward,
                Operator::Sub => !forward,
                _ => return Err(Refusal::Proof),
            };
            let required = if incoming {
                Edge::Inflow
            } else {
                Edge::Outflow
            };
            if left != node - 1 || right != node || f.edge != required {
                return Err(Refusal::Proof);
            }
        }
        let raw = whole_numeric_span(f.number, q, p).map_err(ir_error)?;
        if !raw.bytes().all(|b| b.is_ascii_digit()) || N::parse(raw, false).is_none() {
            return Err(Refusal::Domain);
        }
        let span = |s: Span| [s.start, s.end];
        leaves.push(Leaf {
            node,
            observation: f.index,
            edge: f.edge,
            number: span(f.number),
            item: span(f.item),
            owner: span(f.owner),
            value: raw.parse::<u64>().map_err(|_| Refusal::Domain)?.to_string(),
        });
    }
    Ok(leaves)
}

fn native_error(error: NativeProgramError) -> Refusal {
    match error {
        NativeProgramError::Budget | NativeProgramError::Allocation => Refusal::Budget,
        _ => Refusal::Proof,
    }
}

pub(super) fn prove(
    q: &str,
    p: &str,
    form: Form,
    facts: &[Fact],
    budget: usize,
    proof: &mut Proof,
) -> Result<String, Refusal> {
    *proof = Proof::default();
    source_bounds(q, p).map_err(ir_error)?;
    if form == Form::Unsupported {
        return Err(Refusal::Unsupported);
    }
    if facts.len() < 2 {
        return Err(Refusal::Missing);
    }
    if facts.len() > MAX_NODES.div_ceil(2) {
        return Err(Refusal::Budget);
    }
    let mut nodes = Vec::with_capacity(2 * facts.len() - 1);
    let root = synthesize(facts, form == Form::Inverse, &mut nodes)?;
    let g = NumericIrGraph {
        profile: Profile::TypedReference,
        french: false,
        nodes,
        root,
    };
    proof.leaves = verify(q, p, form, facts, &g)?;
    proof.ir_sha256 = Some(Digest::of(&g.canonical_bytes(q, p).map_err(ir_error)?).to_hex());
    evaluate_verified(q, p, &g, budget, proof)
}

// Shared only by checked, single-object, left-fold stock programs.
fn evaluate_verified(
    q: &str,
    p: &str,
    g: &NumericIrGraph,
    budget: usize,
    proof: &mut Proof,
) -> Result<String, Refusal> {
    let reference = g.evaluate(q, p).map_err(ir_error)?;
    // Reject even transient negative stock before native evaluation. A
    // later deposit cannot legitimize an earlier impossible withdrawal.
    if reference
        .trace
        .iter()
        .any(|t| t.exact_base_value.starts_with('-'))
    {
        return Err(Refusal::Domain);
    }
    let mut values = Vec::<u64>::with_capacity(g.nodes.len());
    let mut sources = proof.leaves.iter();
    for (node, instruction) in g.nodes.iter().enumerate() {
        let expected = &reference.trace[node].exact_base_value;
        let Node::Binary { op, left, right } = *instruction else {
            let src = sources.next().ok_or(Refusal::Proof)?;
            if src.node != node || &src.value != expected {
                return Err(Refusal::Proof);
            }
            values.push(src.value.parse().map_err(|_| Refusal::Proof)?);
            continue;
        };
        let (a, b) = (values[left], values[right]);
        let (kind, name) = match op {
            Operator::Add => (Op::Add, "add"),
            Operator::Sub => (Op::Sub, "sub"),
            _ => return Err(Refusal::Proof),
        };
        // The typed cap fits in one limb. Reserve an extra bit for sums.
        let bits = (u64::BITS - (a | b).leading_zeros()).max(1);
        let width = bits as usize + usize::from(kind == Op::Add);
        let limits = NativeProgramLimits {
            max_inputs: 2 * width + 1,
            max_operations: budget.checked_sub(proof.gates).ok_or(Refusal::Budget)?,
            max_program_payload_bytes: 8 << 20,
            max_scratch_words: 32768,
        };
        let begin = Instant::now();
        let build = IntegerProgram::new(width, kind, CarryPlan::Ripple, limits);
        proof.compile_ns += begin.elapsed().as_nanos();
        let mut circuit = build.map_err(native_error)?;
        let word = |x| {
            let mut w = Words::default();
            w[0] = x;
            w
        };
        let mut out = [ResultWord::default()];
        let begin = Instant::now();
        let run = circuit.run(&[(word(a), word(b))], &mut out);
        proof.native_ns += begin.elapsed().as_nanos();
        let receipt = run.map_err(native_error)?;
        let gates = receipt.truth2_nodes + receipt.wide_nodes;
        proof.gates += gates;
        proof.truth2 += receipt.truth2_nodes;
        proof.wide += receipt.wide_nodes;
        let result = out[0].words[0];
        let value = result.to_string();
        let native_parity = !out[0].carry_or_borrow
            && out[0].zero == (result == 0)
            && &value == expected
            && gates == circuit.operations()
            && proof.gates <= budget;
        proof.steps.push(Step {
            node,
            left,
            right,
            op: name,
            width,
            truth2: receipt.truth2_nodes,
            wide: receipt.wide_nodes,
            gates,
            value,
            native_parity,
        });
        if !native_parity {
            return Err(Refusal::Proof);
        }
        values.push(result);
    }
    Ok(values[g.root].to_string())
}

/// Build only the reduced expression certified by the transfer witness.
/// Positive terms precede debits. Actual solvency in document order was
/// separately checked on every account, even for cancelled transfers.
pub(super) fn sum_transfers(
    q: &str,
    p: &str,
    terms: &[Fact],
    budget: usize,
    proof: &mut Proof,
) -> Result<String, Refusal> {
    if terms.is_empty() || terms.len() > MAX_NODES.div_ceil(2) {
        return Err(Refusal::Budget);
    }
    let mut nodes = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    let offsets = |s: Span| [s.start, s.end];
    for f in terms {
        let node = nodes.len();
        if !seen.insert(f.index) || f.number.source != Source::Passage {
            return Err(Refusal::Proof);
        }
        let value = whole_numeric_span(f.number, q, p)
            .map_err(ir_error)?
            .to_owned();
        nodes.push(leaf(f));
        proof.leaves.push(Leaf {
            node,
            observation: f.index,
            edge: f.edge,
            value,
            number: offsets(f.number),
            item: offsets(f.item),
            owner: offsets(f.owner),
        });
        let op = match f.edge {
            Edge::Opening | Edge::Closing | Edge::Inflow => Operator::Add,
            Edge::Outflow if node > 0 => Operator::Sub,
            _ => return Err(Refusal::Proof),
        };
        if node > 0 {
            nodes.push(Node::Binary {
                op,
                left: node - 1,
                right: node,
            });
        }
    }
    let g = NumericIrGraph {
        profile: Profile::TypedReference,
        french: false,
        root: nodes.len() - 1,
        nodes,
    };
    proof.ir_sha256 = Some(Digest::of(&g.canonical_bytes(q, p).map_err(ir_error)?).to_hex());
    evaluate_verified(q, p, &g, budget, proof)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Edge::{Closing, Inflow, Opening, Outflow};

    fn sample(values: [&str; 3], roles: [Edge; 3]) -> (String, Vec<Fact>) {
        let mut p = String::new();
        let mut facts = vec![];
        for (i, (v, edge)) in values.into_iter().zip(roles).enumerate() {
            let at = p.len();
            p.push_str(&format!("Ada {v} books. "));
            let span = |start, size| Span {
                source: Source::Passage,
                start,
                end: start + size,
            };
            facts.push(Fact {
                number: span(at + 4, v.len()),
                owner: span(at, 3),
                item: span(at + 5 + v.len(), 5),
                edge,
                index: 2 * i,
            });
        }
        (p, facts)
    }

    #[test]
    fn inverse_undoes_last_change_first_and_never_uses_scalar_fallback() {
        let (p, f) = sample(["8", "3", "7"], [Inflow, Outflow, Closing]);
        let mut proof = Proof::default();
        let run = |n, b: &mut Proof| prove("Before?", &p, Form::Inverse, &f, n, b);
        assert_eq!(run(9999, &mut proof).unwrap(), "2");
        assert_eq!(proof.leaves[0].observation, 4);
        assert_eq!(proof.leaves[2].observation, 0);
        assert_eq!(proof.steps[0].value, "10");
        assert_eq!(proof.steps[0].op, "add");
        assert_eq!(proof.steps[1].op, "sub");
        assert_eq!(proof.steps[1].width, 4);
        assert!(proof.steps.iter().all(|s| s.native_parity));
        let cost = proof.truth2 + proof.wide;
        assert_eq!(cost, proof.steps.iter().map(|s| s.gates).sum::<usize>());
        assert_eq!(run(cost, &mut proof).unwrap(), "2");
        assert_eq!(run(cost - 1, &mut proof), Err(Refusal::Budget));
        assert_eq!(proof.steps.len(), 1);
        assert_eq!(proof.gates, proof.steps[0].gates);
        assert_eq!(run(0, &mut proof), Err(Refusal::Budget));
        assert!(proof.steps.is_empty());
    }

    #[test]
    fn transient_negatives_in_both_directions_and_ir_overflow_are_rejected() {
        for (form, nums, edges) in [
            (Form::Forward, ["3", "5", "7"], [Opening, Outflow, Inflow]),
            (Form::Inverse, ["7", "5", "3"], [Outflow, Inflow, Closing]),
            (
                Form::Forward,
                ["1000000000000000000", "1", "1"],
                [Opening, Inflow, Outflow],
            ),
        ] {
            let (p, facts) = sample(nums, edges);
            let mut proof = Proof::default();
            assert_eq!(
                prove("Stock?", &p, form, &facts, 9999, &mut proof),
                Err(Refusal::Domain)
            );
            assert!(proof.steps.is_empty());
        }
    }

    #[test]
    fn independent_composition_rejects_even_answer_preserving_tampering() {
        let (p, facts) = sample(["5", "0", "0"], [Opening, Inflow, Outflow]);
        let mut nodes = vec![];
        let root = synthesize(&facts, false, &mut nodes).unwrap();
        let mut g = NumericIrGraph {
            profile: Profile::TypedReference,
            french: false,
            nodes,
            root,
        };
        let check = |g: &NumericIrGraph| {
            assert_eq!(g.evaluate("After?", &p).unwrap().value, "5");
            verify("After?", &p, Form::Forward, &facts, g)
        };
        check(&g).unwrap();
        g.nodes.swap(1, 3);
        assert_eq!(check(&g).unwrap_err(), Refusal::Proof);
        g.nodes.swap(1, 3);
        g.nodes[root] = Node::Binary {
            op: Operator::Add,
            left: 2,
            right: 3,
        };
        assert_eq!(check(&g).unwrap_err(), Refusal::Proof);
    }
}

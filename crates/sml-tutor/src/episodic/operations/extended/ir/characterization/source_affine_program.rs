//! Bounded source-parametric affine elimination for the closed reader fragment.
//! No source-dependent numerical coefficient is stored as a literal node.
use super::{
    super::super::problem::{proof_wire, Certificate, Evidence, Problem, ProblemError},
    super::{delta_sign, quantity, ratio, words},
    N,
};
use serde::Serialize;

const MAX_NODES: usize = 4096;
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CueKind {
    Quantity,
    Ratio,
    SignedDelta,
    PercentFactor,
    PartitiveFraction,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Formula {
    Zero,
    One,
    MinusOne,
    Source {
        evidence: Evidence,
        cue: CueKind,
        negate: bool,
    },
}
type Result<T> = std::result::Result<T, ProblemError>;
impl Formula {
    fn evaluate(self, q: &str, p: &str) -> Result<N> {
        match self {
            Self::Zero => Ok(N::ZERO),
            Self::One => Ok(N::ONE),
            Self::MinusOne => Ok(N::int(-1)),
            Self::Source {
                evidence: e,
                cue,
                negate,
            } => {
                let text = if e.question { q } else { p };
                let raw = text.get(e.start..e.end).ok_or(ProblemError::Source)?;
                if cue == CueKind::PartitiveFraction {
                    let v = super::super::super::partitive_witness::quantifier_evidence(raw)
                        .ok_or(ProblemError::Source)?;
                    return if negate {
                        N::ZERO.sub(v).ok_or(ProblemError::Arithmetic)
                    } else {
                        Ok(v)
                    };
                }
                let t = words(raw, e.start).ok_or(ProblemError::Source)?;
                let value = match cue {
                    CueKind::Quantity if t.len() == 1 => quantity(t[0]),
                    CueKind::Ratio => ratio(&t).and_then(|(v, n)| (n == t.len()).then_some(v)),
                    CueKind::SignedDelta if t.len() == 2 => {
                        quantity(t[0]).and_then(|v| v.mul(delta_sign(t[1].s)?))
                    }
                    CueKind::PercentFactor if t.len() == 2 => t[0]
                        .s
                        .strip_suffix('%')
                        .and_then(|x| N::parse(x, false))
                        .and_then(|v| N::ONE.add(v.div(N::int(100))?.mul(delta_sign(t[1].s)?)?)),
                    _ => None,
                }
                .ok_or(ProblemError::Source)?;
                if negate {
                    N::ZERO.sub(value).ok_or(ProblemError::Arithmetic)
                } else {
                    Ok(value)
                }
            }
        }
    }
}
#[derive(Clone, Debug)]
pub struct SourceRow {
    pub terms: Vec<(usize, Formula)>,
    pub constant: Formula,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Op {
    Sub,
    Mul,
    Div,
}
fn operation(op: Op, a: N, b: N) -> Option<N> {
    match op {
        Op::Sub => a.sub(b),
        Op::Mul => a.mul(b),
        Op::Div => a.div(b),
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Node {
    Leaf { formula: Formula },
    Binary { op: Op, left: usize, right: usize },
}
#[derive(Debug, Serialize)]
pub struct SourceProgram {
    nodes: Vec<Node>,
    values: Vec<String>,
    source_rows: Vec<Vec<usize>>,
    root: usize,
    admissible: bool,
}
struct Builder<'a> {
    q: &'a str,
    p: &'a str,
    nodes: Vec<Node>,
    values: Vec<N>,
}
impl Builder<'_> {
    fn push(&mut self, node: Node, value: N) -> Result<usize> {
        if self.nodes.len() >= MAX_NODES {
            return Err(ProblemError::Shape);
        }
        let i = self.nodes.len();
        self.nodes.push(node);
        self.values.push(value);
        Ok(i)
    }
    fn leaf(&mut self, f: Formula) -> Result<usize> {
        let node = Node::Leaf { formula: f };
        if let Some(i) = self.nodes.iter().position(|&n| n == node) {
            return Ok(i);
        }
        self.push(node, f.evaluate(self.q, self.p)?)
    }
    fn op(&mut self, op: Op, l: usize, r: usize) -> Result<usize> {
        let v = operation(op, self.values[l], self.values[r]).ok_or(ProblemError::Arithmetic)?;
        self.push(
            Node::Binary {
                op,
                left: l,
                right: r,
            },
            v,
        )
    }
}
impl SourceProgram {
    /// Independent replay of every node and row source, followed by the
    /// existing exact equation/feasibility certificate check.
    pub fn verify(&self, q: &str, p: &str, model: &Problem, proof: &Certificate) -> Result<()> {
        model.verify(q, p, proof)?;
        if self.admissible
            || self.nodes.len() > MAX_NODES
            || self.nodes.len() != self.values.len()
            || self.source_rows.len() != model.relations.len()
        {
            return Err(ProblemError::Certificate);
        }
        let mut v = vec![];
        for (i, node) in self.nodes.iter().enumerate() {
            let x = match *node {
                Node::Leaf { formula } => formula.evaluate(q, p)?,
                Node::Binary { op, left, right } if left < i && right < i => {
                    operation(op, v[left], v[right]).ok_or(ProblemError::Arithmetic)?
                }
                _ => return Err(ProblemError::Certificate),
            };
            if N::parse(&self.values[i], false) != Some(x) {
                return Err(ProblemError::Certificate);
            }
            v.push(x);
        }
        let n = model.variables.len();
        for (ids, row) in self.source_rows.iter().zip(&model.relations) {
            if ids.len() != n + 1 {
                return Err(ProblemError::Shape);
            }
            for (j, &i) in ids.iter().enumerate() {
                let Some(Node::Leaf { formula }) = self.nodes.get(i) else {
                    return Err(ProblemError::Certificate);
                };
                if let Formula::Source { evidence, .. } = formula {
                    if !row.evidence.contains(evidence) {
                        return Err(ProblemError::Certificate);
                    }
                }
                let expected = if j == n {
                    N::parse(&row.constant, false)
                } else {
                    row.terms
                        .iter()
                        .find(|t| t.variable == j)
                        .map_or(Some(N::ZERO), |t| N::parse(&t.coefficient, false))
                };
                if v.get(i).copied() != expected {
                    return Err(ProblemError::Certificate);
                }
            }
        }
        // Independently consume the exact elimination trace, not just its
        // scalar result. Equal-valued alternative roots are not equivalent.
        let mut matrix = self.source_rows.clone();
        let mut cursor = self
            .nodes
            .iter()
            .position(|node| matches!(node, Node::Binary { .. }))
            .ok_or(ProblemError::Certificate)?;
        let mut consume = |op, left, right| -> Result<usize> {
            if self.nodes.get(cursor) != Some(&Node::Binary { op, left, right }) {
                return Err(ProblemError::Certificate);
            }
            let index = cursor;
            cursor += 1;
            Ok(index)
        };
        let mut rank = 0;
        let mut pivots = vec![None; n];
        for (col, slot) in pivots.iter_mut().enumerate() {
            let Some(pivot) = (rank..matrix.len()).find(|&r| v[matrix[r][col]] != N::ZERO) else {
                continue;
            };
            matrix.swap(rank, pivot);
            let d = matrix[rank][col];
            for index in &mut matrix[rank] {
                *index = consume(Op::Div, *index, d)?;
            }
            let pivot_row = matrix[rank].clone();
            for (r, row) in matrix.iter_mut().enumerate() {
                if r == rank {
                    continue;
                }
                let f = row[col];
                if v[f] == N::ZERO {
                    continue;
                }
                for (x, &y) in row.iter_mut().zip(&pivot_row) {
                    let product = consume(Op::Mul, f, y)?;
                    *x = consume(Op::Sub, *x, product)?;
                }
            }
            *slot = Some(rank);
            rank += 1;
        }
        let r = pivots
            .get(model.target)
            .copied()
            .flatten()
            .ok_or(ProblemError::Certificate)?;
        if cursor != self.nodes.len()
            || matrix[r][n] != self.root
            || matrix[r][..n]
                .iter()
                .enumerate()
                .any(|(i, &x)| v[x] != if i == model.target { N::ONE } else { N::ZERO })
        {
            return Err(ProblemError::Certificate);
        }
        if v.get(self.root).copied() != N::parse(&proof.value, false) {
            return Err(ProblemError::Certificate);
        }
        Ok(())
    }
}
/// Generate symbolic Gauss-Jordan row operations; pivot choice is specific to
/// the exact source and independently verified proof. A changed input must
/// receive a new binding and certificate before any answer can be used.
pub fn emit(
    q: &str,
    p: &str,
    model: &Problem,
    proof: &Certificate,
    rows: &[SourceRow],
) -> Result<SourceProgram> {
    model.verify(q, p, proof)?;
    let n = model.variables.len();
    if n == 0 || n > 8 || rows.is_empty() || rows.len() > 16 || rows.len() != model.relations.len()
    {
        return Err(ProblemError::Shape);
    }
    let mut b = Builder {
        q,
        p,
        nodes: vec![],
        values: vec![],
    };
    let zero = b.leaf(Formula::Zero)?;
    let mut matrix = vec![];
    for row in rows {
        let mut m = vec![zero; n + 1];
        let mut seen = vec![false; n];
        for &(i, f) in &row.terms {
            if i >= n || seen[i] {
                return Err(ProblemError::Shape);
            }
            seen[i] = true;
            m[i] = b.leaf(f)?;
        }
        m[n] = b.leaf(row.constant)?;
        matrix.push(m);
    }
    let source_rows = matrix.clone();
    let mut pivots = vec![None; n];
    let mut rank = 0;
    for (col, pivot_slot) in pivots.iter_mut().enumerate() {
        let Some(pivot) = (rank..matrix.len()).find(|&r| b.values[matrix[r][col]] != N::ZERO)
        else {
            continue;
        };
        matrix.swap(rank, pivot);
        let divisor = matrix[rank][col];
        for cell in &mut matrix[rank] {
            *cell = b.op(Op::Div, *cell, divisor)?;
        }
        let pivot_row = matrix[rank].clone();
        for (r, row) in matrix.iter_mut().enumerate() {
            if r == rank {
                continue;
            }
            let factor = row[col];
            if b.values[factor] == N::ZERO {
                continue;
            }
            for (x, &y) in row.iter_mut().zip(&pivot_row) {
                let product = b.op(Op::Mul, factor, y)?;
                *x = b.op(Op::Sub, *x, product)?;
            }
        }
        *pivot_slot = Some(rank);
        rank += 1;
    }
    let r = pivots
        .get(model.target)
        .copied()
        .flatten()
        .ok_or(ProblemError::Underdetermined)?;
    if matrix[r][..n]
        .iter()
        .enumerate()
        .any(|(i, &v)| b.values[v] != if i == model.target { N::ONE } else { N::ZERO })
    {
        return Err(ProblemError::Underdetermined);
    }
    let out = SourceProgram {
        nodes: b.nodes,
        values: b.values.into_iter().map(proof_wire).collect(),
        source_rows,
        root: matrix[r][n],
        admissible: false,
    };
    for (source, ids) in rows.iter().zip(&out.source_rows) {
        let mut expected = vec![Formula::Zero; n + 1];
        for &(j, f) in &source.terms {
            expected[j] = f;
        }
        expected[n] = source.constant;
        for (&i, f) in ids.iter().zip(expected) {
            if out.nodes.get(i) != Some(&Node::Leaf { formula: f }) {
                return Err(ProblemError::Certificate);
            }
        }
    }
    out.verify(q, p, model, proof)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn equal_value_is_not_equal_source_program() {
        let q = "How many washers does Ada have?";
        let p = "Ada has 3 washers. Bea has 3 washers.";
        let mut r = super::super::inspect(q, p);
        let mut prog = r.source_program.take().unwrap();
        let model = r.problem.as_ref().unwrap();
        let proof = r.certificate.as_ref().unwrap();
        let root = prog.root;
        let equal_leaf = prog
            .nodes
            .iter()
            .enumerate()
            .find(|(i, a)| matches!(a, Node::Leaf { .. }) && prog.values[*i] == proof.value)
            .unwrap()
            .0;
        assert_ne!(equal_leaf, root);
        prog.root = equal_leaf;
        assert!(prog.verify(q, p, model, proof).is_err());
        prog.root = root;
        let a = prog.source_rows[0].len() - 1;
        let first = prog.source_rows[0][a];
        let second = prog.source_rows[1][a];
        assert_ne!(first, second);
        prog.source_rows[0][a] = second;
        assert!(prog.verify(q, p, model, proof).is_err());
    }
}

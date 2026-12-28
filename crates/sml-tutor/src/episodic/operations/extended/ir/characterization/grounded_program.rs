//! Source-grounded typed expression program. Arithmetic/identity proof only;
//! does not assert that a proposed program corresponds to natural language.
use super::super::super::number::N;
use super::super::{source_bounds, Atom, Dim};
use super::grounded_problem::{Dimension, GroundedScalar};
use super::problem::ProblemError;
use serde::{Deserialize, Serialize};
use sml_core::tutor::hash::Digest;
const MAX_NODES: usize = 64;
type Result<T> = std::result::Result<T, ProblemError>;
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Op {
    Add,
    Sub,
    Mul,
    Div,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ProgramNode {
    Source { scalar: GroundedScalar },
    Binary { op: Op, left: usize, right: usize },
    Neg { input: usize },
}
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GroundedProgram {
    pub french: bool,
    pub nodes: Vec<ProgramNode>,
    pub root: usize,
}
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProgramValue {
    pub value: String,
    pub dimension: Vec<(String, i8)>,
}
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProgramCertificate {
    pub question_sha256: String,
    pub passage_sha256: String,
    pub program_sha256: String,
    pub values: Vec<ProgramValue>,
}
fn dim(d: Dimension) -> Dim {
    match d {
        Dimension::Scalar => Dim::default(),
        Dimension::Unit(k) => Dim::single(Atom::Unit(k)),
        Dimension::Count(k) => Dim::single(Atom::Count(k)),
        Dimension::RateUnit(a, b) => Dim(std::collections::BTreeMap::from([
            (Atom::Unit(a), 1),
            (Atom::Unit(b), -1),
        ])),
        Dimension::RateCount(a, b) => Dim(std::collections::BTreeMap::from([
            (Atom::Unit(a), 1),
            (Atom::Count(b), -1),
        ])),
    }
}
fn dimension(op: Op, a: &Dim, b: &Dim) -> Result<Dim> {
    match op {
        Op::Add | Op::Sub => {
            if a == b {
                Ok(a.clone())
            } else {
                Err(ProblemError::Dimension)
            }
        }
        Op::Mul => a.combine(b, 1).map_err(|_| ProblemError::Dimension),
        Op::Div => a.combine(b, -1).map_err(|_| ProblemError::Dimension),
    }
}
fn parse_exact(v: &str) -> Result<N> {
    N::parse(v, false).ok_or(ProblemError::Arithmetic)
}
fn wire(n: N) -> String {
    let (a, b) = n.rational_pair();
    if b == 1 {
        a.to_string()
    } else {
        format!("{a}/{b}")
    }
}
impl GroundedProgram {
    fn shape(&self, q: &str, p: &str) -> Result<()> {
        source_bounds(q, p).map_err(|_| ProblemError::Source)?;
        if self.nodes.is_empty() || self.nodes.len() > MAX_NODES || self.root >= self.nodes.len() {
            return Err(ProblemError::Shape);
        }
        let mut reach = vec![false; self.nodes.len()];
        reach[self.root] = true;
        for (i, node) in self.nodes.iter().enumerate().rev() {
            let inputs = match node {
                ProgramNode::Source { .. } => vec![],
                ProgramNode::Neg { input } => vec![*input],
                ProgramNode::Binary { left, right, .. } => vec![*left, *right],
            };
            if inputs.iter().any(|&j| j >= i) {
                return Err(ProblemError::Shape);
            }
            if reach[i] {
                for j in inputs {
                    reach[j] = true;
                }
            }
        }
        if reach.iter().any(|&x| !x) {
            return Err(ProblemError::Shape);
        }
        Ok(())
    }
    fn identity(&self) -> Result<String> {
        Ok(Digest::of(&serde_json::to_vec(self).map_err(|_| ProblemError::Shape)?).to_hex())
    }
    pub fn solve(&self, q: &str, p: &str) -> Result<ProgramCertificate> {
        self.shape(q, p)?;
        let mut v = Vec::<(N, Dim)>::with_capacity(self.nodes.len());
        for node in &self.nodes {
            let r = match *node {
                ProgramNode::Source { scalar } => {
                    let (n, d) = scalar.resolve(q, p, self.french)?;
                    (n, dim(d))
                }
                ProgramNode::Neg { input } => (v[input].0.neg(), v[input].1.clone()),
                ProgramNode::Binary { op, left, right } => {
                    let (a, ad) = &v[left];
                    let (b, bd) = &v[right];
                    let d = dimension(op, ad, bd)?;
                    let r = match op {
                        Op::Add => a.add(*b),
                        Op::Sub => a.sub(*b),
                        Op::Mul => a.mul(*b),
                        Op::Div => a.div(*b),
                    }
                    .ok_or(ProblemError::Arithmetic)?;
                    (r, d)
                }
            };
            v.push(r);
        }
        let values = v
            .iter()
            .map(|(n, d)| ProgramValue {
                value: wire(*n),
                dimension: d.display(),
            })
            .collect();
        Ok(ProgramCertificate {
            question_sha256: Digest::of(q.as_bytes()).to_hex(),
            passage_sha256: Digest::of(p.as_bytes()).to_hex(),
            program_sha256: self.identity()?,
            values,
        })
    }
    /// Direct local equation checking over the submitted values, not a second beam
    /// search. Dimension/identity and source checks are independently replayed.
    pub fn verify(&self, q: &str, p: &str, c: &ProgramCertificate) -> Result<()> {
        self.shape(q, p)?;
        if c.question_sha256 != Digest::of(q.as_bytes()).to_hex()
            || c.passage_sha256 != Digest::of(p.as_bytes()).to_hex()
            || c.program_sha256 != self.identity()?
            || c.values.len() != self.nodes.len()
        {
            return Err(ProblemError::Certificate);
        }
        let mut checked = Vec::<(N, Dim)>::new();
        for (i, node) in self.nodes.iter().enumerate() {
            let actual = parse_exact(&c.values[i].value)?;
            let (valid, d) = match *node {
                ProgramNode::Source { scalar } => {
                    let (n, d) = scalar.resolve(q, p, self.french)?;
                    (n == actual, dim(d))
                }
                ProgramNode::Neg { input } => {
                    (actual.neg() == checked[input].0, checked[input].1.clone())
                }
                ProgramNode::Binary { op, left, right } => {
                    let (a, ad) = &checked[left];
                    let (b, bd) = &checked[right];
                    let d = dimension(op, ad, bd)?;
                    // Exact equations in the forward direction. A verifier never reuses a reported
                    // result without recomputing the local arithmetic from already checked inputs.
                    let expected = match op {
                        Op::Add => a.add(*b),
                        Op::Sub => a.sub(*b),
                        Op::Mul => a.mul(*b),
                        Op::Div => a.div(*b),
                    };
                    (expected == Some(actual), d)
                }
            };
            if !valid || d.display() != c.values[i].dimension {
                return Err(ProblemError::Certificate);
            }
            checked.push((actual, d));
        }
        Ok(())
    }
}

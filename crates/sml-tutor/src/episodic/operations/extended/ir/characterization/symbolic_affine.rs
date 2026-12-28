//! Bounded source-preserving affine lowering via Cramer's rule. This is
//! algebraic code generation for a supplied, certified square hypothesis,
//! not a semantic parser or a general solver. The source-dependent matrix
//! coefficients remain program leaves rather than frozen numerical weights.
use super::super::super::number::N;
use super::affine_projection::ExecutableProjection;
use super::grounded_problem::{GroundedCertificate, GroundedProblem, GroundedScalar, ScalarSource};
use super::grounded_program::{GroundedProgram, Op, ProgramNode};
use super::problem::ProblemError;
type Result<T> = std::result::Result<T, ProblemError>;
type Matrix = Vec<Vec<Option<GroundedScalar>>>;

fn permutations(n: usize) -> &'static [&'static [usize]] {
    match n {
        1 => &[&[0]],
        2 => &[&[0, 1], &[1, 0]],
        3 => &[
            &[0, 1, 2],
            &[0, 2, 1],
            &[1, 0, 2],
            &[1, 2, 0],
            &[2, 0, 1],
            &[2, 1, 0],
        ],
        _ => &[],
    }
}
fn odd(p: &[usize]) -> bool {
    let mut parity = false;
    for (i, &v) in p.iter().enumerate() {
        for &w in &p[i + 1..] {
            parity ^= w < v;
        }
    }
    parity
}
fn leaf(nodes: &mut Vec<ProgramNode>, scalar: GroundedScalar) -> usize {
    let node = ProgramNode::Source { scalar };
    if let Some(i) = nodes.iter().position(|v| *v == node) {
        return i;
    }
    let i = nodes.len();
    nodes.push(node);
    i
}
fn bin(nodes: &mut Vec<ProgramNode>, op: Op, left: usize, right: usize) -> usize {
    let i = nodes.len();
    nodes.push(ProgramNode::Binary { op, left, right });
    i
}
fn negate(nodes: &mut Vec<ProgramNode>, input: usize) -> usize {
    let i = nodes.len();
    nodes.push(ProgramNode::Neg { input });
    i
}
fn structural_zero(s: GroundedScalar) -> bool {
    matches!(s.source, ScalarSource::Zero {})
}
fn det(m: &Matrix, nodes: &mut Vec<ProgramNode>) -> Option<usize> {
    let mut sum = None;
    for perm in permutations(m.len()) {
        // Missing and structurally zero coefficients can annihilate a whole
        // product; a source value which happens to be zero must stay visible.
        let factors = perm
            .iter()
            .enumerate()
            .map(|(i, &j)| m[i][j])
            .collect::<Option<Vec<_>>>();
        let Some(factors) = factors else { continue };
        if factors.iter().copied().any(structural_zero) {
            continue;
        }
        let mut product = None;
        let mut sign = odd(perm);
        for v in factors {
            // Avoid adding unnecessary dimensionless leaves, but keep every
            // nonstructural coefficient or RHS exactly as sourced.
            if matches!(v.source, ScalarSource::One {} | ScalarSource::MinusOne {}) {
                sign ^= v.negate ^ matches!(v.source, ScalarSource::MinusOne {});
                continue;
            }
            let x = leaf(nodes, v);
            product = Some(match product {
                None => x,
                Some(a) => bin(nodes, Op::Mul, a, x),
            });
        }
        let x = product.unwrap_or_else(|| {
            leaf(
                nodes,
                GroundedScalar {
                    source: ScalarSource::One {},
                    negate: false,
                },
            )
        });
        sum = Some(match sum {
            None if sign => negate(nodes, x),
            None => x,
            Some(a) => bin(nodes, if sign { Op::Sub } else { Op::Add }, a, x),
        });
    }
    sum
}

/// Every equation is included, and the original certificate remains the
/// feasibility guard. The first implementation only accepts 1–3 variables,
/// exactly as many equations, and a single canonical dimension. Unsupported
/// shapes stay unresolved rather than being approximated.
pub fn emit(
    h: &GroundedProblem,
    q: &str,
    p: &str,
    proof: &GroundedCertificate,
) -> Result<ExecutableProjection> {
    h.verify(q, p, proof)?;
    let n = h.variables.len();
    if !(1..=3).contains(&n) || h.relations.len() != n {
        return Err(ProblemError::Shape);
    }
    let dimension = &h.variables[h.target].dimension;
    if h.variables.iter().any(|v| &v.dimension != dimension) {
        return Err(ProblemError::Dimension);
    }
    let mut a = vec![vec![None; n]; n];
    for (i, r) in h.relations.iter().enumerate() {
        for t in &r.terms {
            let entry = a[i].get_mut(t.variable).ok_or(ProblemError::Shape)?;
            if entry.replace(t.coefficient).is_some() {
                return Err(ProblemError::Shape);
            }
        }
    }
    let mut b = a.clone();
    for (i, r) in h.relations.iter().enumerate() {
        b[i][h.target] = Some(r.constant);
    }
    let mut nodes = vec![];
    let numerator = match det(&b, &mut nodes) {
        Some(v) => v,
        None if dimension == "scalar" => leaf(
            &mut nodes,
            GroundedScalar {
                source: ScalarSource::Zero {},
                negate: false,
            },
        ),
        None => return Err(ProblemError::Dimension),
    };
    let denominator = det(&a, &mut nodes).ok_or(ProblemError::Underdetermined)?;
    let root = bin(&mut nodes, Op::Div, numerator, denominator);
    let program = GroundedProgram {
        french: h.french,
        nodes,
        root,
    };
    let certificate = program.solve(q, p)?; // Includes exact, nonzero denominator and typed arithmetic.
    program.verify(q, p, &certificate)?;
    let v = &certificate.values[root];
    let expected_dimension = if dimension == "scalar" {
        vec![]
    } else {
        vec![(dimension.clone(), 1)]
    };
    if v.dimension != expected_dimension {
        return Err(ProblemError::Dimension);
    }
    if N::parse(&v.value, false).ok_or(ProblemError::Arithmetic)?
        != N::parse(&proof.arithmetic.value, false).ok_or(ProblemError::Arithmetic)?
    {
        return Err(ProblemError::Certificate);
    }
    Ok(ExecutableProjection {
        program,
        certificate,
        admissible: false,
    })
}

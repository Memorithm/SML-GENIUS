//! Extract a source-indexed affine expression from a verified grounded proof.
//! Only structural coefficients are allowed on the LHS: otherwise lambda may
//! depend on the very source values we intend to vary. This is a conditional
//! algebraic expression, never a proof of textual meaning or domain robustness.
use super::super::super::number::N;
use super::grounded_problem::{GroundedCertificate, GroundedProblem, GroundedScalar, ScalarSource};
use super::problem::ProblemError;
use serde::Serialize;
use std::collections::BTreeMap;
type Result<T> = std::result::Result<T, ProblemError>;

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct SourceWeight {
    pub source: ScalarSource,
    pub coefficient: String,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Projection {
    pub hypothesis_sha256: String,
    pub dimension: String,
    pub intercept: String,
    /// Cancelled occurrences remain visible. Distinct equal-valued spans do not merge.
    pub weights: Vec<SourceWeight>,
    pub contributing_relations: Vec<usize>,
    /// All nonstructural RHS sources remain in the feasibility guard, even when
    /// their output coefficient is zero or an equation is redundant. No claim
    /// that every guard source is mathematically necessary.
    pub guard_sources: Vec<ScalarSource>,
    pub value: String,
    pub semantic_verified: bool,
    pub admissible: bool,
}
fn structural(s: ScalarSource) -> bool {
    matches!(
        s,
        ScalarSource::Zero {} | ScalarSource::One {} | ScalarSource::MinusOne {}
    )
}
fn parse(s: &str) -> Result<N> {
    N::parse(s, false).ok_or(ProblemError::Arithmetic)
}
fn add(a: N, b: N) -> Result<N> {
    a.add(b).ok_or(ProblemError::Arithmetic)
}
fn mul(a: N, b: N) -> Result<N> {
    a.mul(b).ok_or(ProblemError::Arithmetic)
}
fn key(s: ScalarSource) -> Result<String> {
    serde_json::to_string(&s).map_err(|_| ProblemError::Shape)
}

/// Proof identity and consistency are verified before projecting. The receipt
/// describes the exact source-typed expression in the supplied affine theory.
pub fn derive(
    h: &GroundedProblem,
    q: &str,
    p: &str,
    cert: &GroundedCertificate,
) -> Result<Projection> {
    h.verify(q, p, cert)?;
    if h.relations
        .iter()
        .flat_map(|r| &r.terms)
        .any(|t| !structural(t.coefficient.source))
    {
        return Err(ProblemError::Shape);
    }
    let mut intercept = N::ZERO;
    let mut weights: BTreeMap<String, (ScalarSource, N)> = BTreeMap::new();
    let mut contributing_relations = vec![];
    for (i, (r, m)) in h
        .relations
        .iter()
        .zip(&cert.arithmetic.multipliers)
        .enumerate()
    {
        let lambda = parse(m)?;
        if lambda == N::ZERO {
            continue;
        }
        contributing_relations.push(i);
        let rhs = r.constant;
        if structural(rhs.source) {
            intercept = add(intercept, mul(lambda, rhs.resolve(q, p, h.french)?.0)?)?;
        } else {
            let coeff = if rhs.negate { lambda.neg() } else { lambda };
            let pair = weights
                .entry(key(rhs.source)?)
                .or_insert((rhs.source, N::ZERO));
            pair.1 = add(pair.1, coeff)?;
        }
    }
    let mut value = intercept;
    for (s, w) in weights.values() {
        value = add(
            value,
            mul(
                *w,
                GroundedScalar {
                    source: *s,
                    negate: false,
                }
                .resolve(q, p, h.french)?
                .0,
            )?,
        )?;
    }
    if value != parse(&cert.arithmetic.value)? {
        return Err(ProblemError::Certificate);
    }
    let guard_sources = h
        .relations
        .iter()
        .filter(|r| !structural(r.constant.source))
        .map(|r| Ok((key(r.constant.source)?, r.constant.source)))
        .collect::<Result<BTreeMap<_, _>>>()?
        .into_values()
        .collect();
    Ok(Projection {
        hypothesis_sha256: cert.hypothesis_sha256.clone(),
        dimension: h.variables[h.target].dimension.clone(),
        intercept: super::problem::proof_wire(intercept),
        weights: weights
            .into_values()
            .map(|(source, w)| SourceWeight {
                source,
                coefficient: super::problem::proof_wire(w),
            })
            .collect(),
        contributing_relations,
        guard_sources,
        value: super::problem::proof_wire(value),
        semantic_verified: false,
        admissible: false,
    })
}

/// Independent regrouping: scan the original proof rows for each asserted
/// leaf, check exact source identities, coefficients, all contributing row
/// indices, and reconstructed value. A forged equal-valued source fails.
pub fn verify(
    h: &GroundedProblem,
    q: &str,
    p: &str,
    cert: &GroundedCertificate,
    projection: &Projection,
) -> Result<()> {
    h.verify(q, p, cert)?;
    if h.relations
        .iter()
        .flat_map(|r| &r.terms)
        .any(|t| !structural(t.coefficient.source))
    {
        return Err(ProblemError::Shape);
    }
    if projection.hypothesis_sha256 != cert.hypothesis_sha256
        || projection.dimension != h.variables[h.target].dimension
        || projection.semantic_verified
        || projection.admissible
        || projection.weights.len() > h.relations.len()
    {
        return Err(ProblemError::Certificate);
    }
    let mut contributing = vec![];
    let mut required = std::collections::BTreeSet::new();
    let mut intercept = N::ZERO;
    for (i, (r, m)) in h
        .relations
        .iter()
        .zip(&cert.arithmetic.multipliers)
        .enumerate()
    {
        let lambda = parse(m)?;
        if lambda == N::ZERO {
            continue;
        }
        contributing.push(i);
        if structural(r.constant.source) {
            intercept = add(
                intercept,
                mul(lambda, r.constant.resolve(q, p, h.french)?.0)?,
            )?;
        } else {
            required.insert(key(r.constant.source)?);
        }
    }
    if contributing != projection.contributing_relations
        || intercept != parse(&projection.intercept)?
    {
        return Err(ProblemError::Certificate);
    }
    let mut guard_expected = std::collections::BTreeSet::new();
    for r in &h.relations {
        if !structural(r.constant.source) {
            guard_expected.insert(key(r.constant.source)?);
        }
    }
    let mut prior_guard = None;
    for g in &projection.guard_sources {
        let k = key(*g)?;
        if prior_guard.as_ref().is_some_and(|last: &String| last >= &k)
            || !guard_expected.remove(&k)
        {
            return Err(ProblemError::Certificate);
        }
        prior_guard = Some(k);
    }
    if !guard_expected.is_empty() {
        return Err(ProblemError::Certificate);
    }
    let mut previous_key = None;
    let mut value = intercept;
    for w in &projection.weights {
        let k = key(w.source)?;
        if previous_key
            .as_ref()
            .is_some_and(|last: &String| last >= &k)
            || !required.remove(&k)
        {
            return Err(ProblemError::Certificate);
        }
        previous_key = Some(k);
        let mut expected = N::ZERO;
        for (r, m) in h.relations.iter().zip(&cert.arithmetic.multipliers) {
            if r.constant.source == w.source {
                let a = parse(m)?;
                expected = add(expected, if r.constant.negate { a.neg() } else { a })?;
            }
        }
        if expected != parse(&w.coefficient)? {
            return Err(ProblemError::Certificate);
        }
        value = add(
            value,
            mul(
                expected,
                GroundedScalar {
                    source: w.source,
                    negate: false,
                }
                .resolve(q, p, h.french)?
                .0,
            )?,
        )?;
    }
    if !required.is_empty()
        || value != parse(&projection.value)?
        || value != parse(&cert.arithmetic.value)?
    {
        return Err(ProblemError::Certificate);
    }
    Ok(())
}

/// Executable typed DAG extracted from a signed source projection; all
/// feasibility rows are still guarded by the separate grounded certificate.
/// The result is not a semantic receipt or an admission decision.
#[derive(Debug, Serialize)]
pub struct ExecutableProjection {
    pub program: super::grounded_program::GroundedProgram,
    pub certificate: super::grounded_program::ProgramCertificate,
    pub admissible: bool,
}
pub fn emit(
    h: &GroundedProblem,
    q: &str,
    p: &str,
    cert: &GroundedCertificate,
    projection: &Projection,
) -> Result<ExecutableProjection> {
    use super::grounded_program::{GroundedProgram, Op, ProgramNode};
    verify(h, q, p, cert, projection)?;
    if parse(&projection.intercept)? != N::ZERO {
        return Err(ProblemError::Shape);
    }
    let mut nodes = vec![];
    let mut root = None;
    for w in &projection.weights {
        let weight = parse(&w.coefficient)?;
        if weight == N::ZERO {
            continue;
        }
        if weight != N::ONE && weight != N::ONE.neg() {
            return Err(ProblemError::Shape);
        }
        let idx = nodes.len();
        nodes.push(ProgramNode::Source {
            scalar: GroundedScalar {
                source: w.source,
                negate: weight == N::ONE.neg(),
            },
        });
        root = Some(if let Some(prev) = root {
            let result = nodes.len();
            nodes.push(ProgramNode::Binary {
                op: Op::Add,
                left: prev,
                right: idx,
            });
            result
        } else {
            idx
        });
    }
    let root = match root {
        Some(x) => x,
        None if projection.dimension == "scalar" => {
            nodes.push(ProgramNode::Source {
                scalar: GroundedScalar {
                    source: ScalarSource::Zero {},
                    negate: false,
                },
            });
            0
        }
        None => return Err(ProblemError::Dimension),
    };
    let program = GroundedProgram {
        french: h.french,
        nodes,
        root,
    };
    let certificate = program.solve(q, p)?;
    program.verify(q, p, &certificate)?;
    let result = &certificate.values[root];
    let dimension_ok = if projection.dimension == "scalar" {
        result.dimension.is_empty()
    } else {
        result.dimension == [(projection.dimension.clone(), 1)]
    };
    if !dimension_ok {
        return Err(ProblemError::Dimension);
    }
    if parse(&result.value)? != parse(&projection.value)? {
        return Err(ProblemError::Certificate);
    }
    Ok(ExecutableProjection {
        program,
        certificate,
        admissible: false,
    })
}

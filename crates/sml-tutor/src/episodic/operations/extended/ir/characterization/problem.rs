//! Bounded goal-directed linear constraints over exact rationals.
//!
//! This is an algebraic certificate for a proposed problem, not a proof that
//! the proposal is what the prose means. The independent semantic binder must
//! validate every relation before an answer can enter the reader.
use super::super::super::number::N;
use serde::{Deserialize, Serialize};
use sml_core::tutor::hash::Digest;

const MAX_VARIABLES: usize = 32;
const MAX_RELATIONS: usize = 64;
const MAX_TEXT: usize = 16_384;
const MAX_TEXT_FIELD: usize = 96;
type Result<T> = std::result::Result<T, ProblemError>;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProblemError {
    Shape,
    Source,
    Dimension,
    Arithmetic,
    Inconsistent,
    Underdetermined,
    Domain,
    Certificate,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Domain {
    Rational,
    NonnegativeInteger,
}

/// A position in the immutable input. Its validity is structural only.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Evidence {
    pub question: bool,
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Variable {
    pub identity: String,
    /// Canonical unit label, supplied by the preceding binder.
    pub dimension: String,
    pub domain: Domain,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Term {
    pub variable: usize,
    /// Dimensionless, exact rational coefficient.
    pub coefficient: String,
}

/// sum(coefficient_i * variable_i) = constant, in a single dimension.
/// General dimension-changing products and integer search are not supported.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Relation {
    pub terms: Vec<Term>,
    pub constant: String,
    pub evidence: Vec<Evidence>,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Problem {
    pub variables: Vec<Variable>,
    pub relations: Vec<Relation>,
    pub target: usize,
    pub target_evidence: Evidence,
}

/// Multipliers combine the original equations into exactly target = value.
/// A separate satisfying assignment proves the supplied system is consistent.
/// Both are checked by direct substitution, not by running elimination again.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Certificate {
    pub question_sha256: String,
    pub passage_sha256: String,
    pub problem_sha256: String,
    pub value: String,
    pub assignment: Vec<String>,
    pub multipliers: Vec<String>,
}

/// A satisfying assignment for the exact supplied system, not a semantic proof.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub struct ModelWitness {
    pub question_sha256: String,
    pub passage_sha256: String,
    pub problem_sha256: String,
    pub assignment: Vec<String>,
    pub target_value: String,
}
/// A linear combination of equations deriving 0 = nonzero.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub struct ContradictionWitness {
    pub question_sha256: String,
    pub passage_sha256: String,
    pub problem_sha256: String,
    pub multipliers: Vec<String>,
}
/// Exact forced value violating a declared nonnegative integer domain.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub struct DomainContradictionWitness {
    pub question_sha256: String,
    pub passage_sha256: String,
    pub problem_sha256: String,
    pub variable: usize,
    pub value: String,
    pub multipliers: Vec<String>,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ModelStudy {
    UniqueWithinSystem {
        proof: Certificate,
    },
    DistinctModels {
        first: ModelWitness,
        second: ModelWitness,
    },
    InconsistentSystem {
        proof: ContradictionWitness,
    },
    InconsistentDomain {
        proof: DomainContradictionWitness,
    },
    Incomplete {
        checked_models: usize,
    },
}
struct Reduced {
    rows: Vec<Vec<N>>,
    provenance: Vec<Vec<N>>,
    pivots: Vec<Option<usize>>,
}
/// Preserve ordinary readable values when they round-trip. Longer decimal
/// expansions are encoded as exact reduced fractions; do not change B16's
/// display formatter or its accepted reader output.
pub(super) fn proof_wire(n: N) -> String {
    let rendered = n.render();
    if N::parse(&rendered, false) == Some(n) {
        rendered
    } else {
        let (a, b) = n.rational_pair();
        format!("{a}/{b}")
    }
}
fn parse(s: &str) -> Result<N> {
    N::parse(s, false).ok_or(ProblemError::Arithmetic)
}

fn evidence(e: Evidence, q: &str, p: &str) -> Result<()> {
    let source = if e.question { q } else { p };
    source
        .get(e.start..e.end)
        .filter(|s| !s.trim().is_empty())
        .map(|_| ())
        .ok_or(ProblemError::Source)
}

fn label(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= MAX_TEXT_FIELD && !s.chars().any(char::is_control)
}

impl Problem {
    fn identity(&self, q: &str, p: &str) -> Result<(String, String, String)> {
        let encoded = serde_json::to_vec(self).map_err(|_| ProblemError::Shape)?;
        Ok((
            Digest::of(q.as_bytes()).to_hex(),
            Digest::of(p.as_bytes()).to_hex(),
            Digest::of(&encoded).to_hex(),
        ))
    }

    fn matrix(&self, q: &str, p: &str) -> Result<Vec<Vec<N>>> {
        let n = self.variables.len();
        if n == 0
            || n > MAX_VARIABLES
            || self.target >= n
            || self.relations.is_empty()
            || self.relations.len() > MAX_RELATIONS
        {
            return Err(ProblemError::Shape);
        }
        if q.is_empty() || q.len() > 2048 || p.is_empty() || p.len() > MAX_TEXT {
            return Err(ProblemError::Source);
        }
        if !self.target_evidence.question {
            return Err(ProblemError::Source);
        }
        evidence(self.target_evidence, q, p)?;
        let mut identities = std::collections::BTreeSet::new();
        for v in &self.variables {
            if !label(&v.identity) || !label(&v.dimension) || !identities.insert(&v.identity) {
                return Err(ProblemError::Shape);
            }
        }
        let mut matrix = Vec::with_capacity(self.relations.len());
        for relation in &self.relations {
            if relation.terms.is_empty()
                || relation.terms.len() > n
                || relation.evidence.is_empty()
                || relation.evidence.len() > 16
            {
                return Err(ProblemError::Shape);
            }
            for &e in &relation.evidence {
                evidence(e, q, p)?;
            }
            let mut row = vec![N::ZERO; n + 1];
            let mut dimension = None;
            for term in &relation.terms {
                let v = self
                    .variables
                    .get(term.variable)
                    .ok_or(ProblemError::Shape)?;
                if dimension.is_some_and(|d| d != &v.dimension) {
                    return Err(ProblemError::Dimension);
                }
                dimension = Some(&v.dimension);
                let x = parse(&term.coefficient)?;
                if x == N::ZERO || row[term.variable] != N::ZERO {
                    return Err(ProblemError::Shape);
                }
                row[term.variable] = x;
            }
            row[n] = parse(&relation.constant)?;
            matrix.push(row);
        }
        Ok(matrix)
    }

    /// RREF with row provenance. Uniqueness concerns the requested variable,
    /// not the entire system. Free variables are zero in the witness; if that
    /// choice violates a domain we abstain rather than claim infeasibility.
    fn reduce(&self, q: &str, p: &str) -> Result<Reduced> {
        let mut rows = self.matrix(q, p)?;
        let n = self.variables.len();
        let m = rows.len();
        let mut provenance = vec![vec![N::ZERO; m]; m];
        for (i, row) in provenance.iter_mut().enumerate() {
            row[i] = N::ONE;
        }
        let mut pivots = vec![None; n];
        let mut k = 0;
        for (col, pivot) in pivots.iter_mut().enumerate() {
            let Some(i) = (k..m).find(|&i| rows[i][col] != N::ZERO) else {
                continue;
            };
            rows.swap(k, i);
            provenance.swap(k, i);
            let d = rows[k][col];
            for v in rows[k].iter_mut().chain(provenance[k].iter_mut()) {
                *v = v.div(d).ok_or(ProblemError::Arithmetic)?;
            }
            let pivot_row = rows[k].clone();
            let pivot_proof = provenance[k].clone();
            for (i, (row, proof)) in rows.iter_mut().zip(&mut provenance).enumerate() {
                if i == k || row[col] == N::ZERO {
                    continue;
                }
                let factor = row[col];
                for (v, &a) in row
                    .iter_mut()
                    .zip(&pivot_row)
                    .chain(proof.iter_mut().zip(&pivot_proof))
                {
                    *v = v
                        .sub(factor.mul(a).ok_or(ProblemError::Arithmetic)?)
                        .ok_or(ProblemError::Arithmetic)?;
                }
            }
            *pivot = Some(k);
            k += 1;
        }
        Ok(Reduced {
            rows,
            provenance,
            pivots,
        })
    }
    pub fn solve(&self, q: &str, p: &str) -> Result<Certificate> {
        let Reduced {
            rows,
            provenance,
            pivots,
        } = self.reduce(q, p)?;
        let n = self.variables.len();
        if rows
            .iter()
            .any(|r| r[..n].iter().all(|&x| x == N::ZERO) && r[n] != N::ZERO)
        {
            return Err(ProblemError::Inconsistent);
        }
        let r = pivots[self.target].ok_or(ProblemError::Underdetermined)?;
        if rows[r][..n]
            .iter()
            .enumerate()
            .any(|(i, &v)| i != self.target && v != N::ZERO)
        {
            return Err(ProblemError::Underdetermined);
        }
        let assignment = pivots
            .iter()
            .map(|p| proof_wire(p.map_or(N::ZERO, |i| rows[i][n])))
            .collect();
        let (question_sha256, passage_sha256, problem_sha256) = self.identity(q, p)?;
        let cert = Certificate {
            question_sha256,
            passage_sha256,
            problem_sha256,
            value: proof_wire(rows[r][n]),
            assignment,
            multipliers: provenance[r].iter().map(|v| proof_wire(*v)).collect(),
        };
        self.verify(q, p, &cert)?;
        Ok(cert)
    }

    /// Independent certificate check: direct affine combination and assignment.
    /// No row elimination or selection policy is used by this verifier.
    pub fn verify(&self, q: &str, p: &str, cert: &Certificate) -> Result<()> {
        let rows = self.matrix(q, p)?;
        let identity = self.identity(q, p)?;
        if (
            &cert.question_sha256,
            &cert.passage_sha256,
            &cert.problem_sha256,
        ) != (&identity.0, &identity.1, &identity.2)
        {
            return Err(ProblemError::Certificate);
        }
        let n = self.variables.len();
        if cert.assignment.len() != n || cert.multipliers.len() != rows.len() {
            return Err(ProblemError::Certificate);
        }
        let values = cert
            .assignment
            .iter()
            .map(|s| parse(s))
            .collect::<Result<Vec<_>>>()?;
        let weights = cert
            .multipliers
            .iter()
            .map(|s| parse(s))
            .collect::<Result<Vec<_>>>()?;
        let value = parse(&cert.value)?;
        for (&v, var) in values.iter().zip(&self.variables) {
            if var.domain == Domain::NonnegativeInteger && (!v.whole() || v < N::ZERO) {
                return Err(ProblemError::Domain);
            }
        }
        if values[self.target] != value {
            return Err(ProblemError::Certificate);
        }
        for r in &rows {
            let mut sum = N::ZERO;
            for (&a, &b) in r[..n].iter().zip(&values) {
                sum = sum
                    .add(a.mul(b).ok_or(ProblemError::Arithmetic)?)
                    .ok_or(ProblemError::Arithmetic)?;
            }
            if sum != r[n] {
                return Err(ProblemError::Certificate);
            }
        }
        let mut combination = vec![N::ZERO; n + 1];
        let target_dim = &self.variables[self.target].dimension;
        for ((r, &w), relation) in rows.iter().zip(&weights).zip(&self.relations) {
            if w != N::ZERO && &self.variables[relation.terms[0].variable].dimension != target_dim {
                return Err(ProblemError::Dimension);
            }
            for (v, &a) in combination.iter_mut().zip(r) {
                *v = v
                    .add(a.mul(w).ok_or(ProblemError::Arithmetic)?)
                    .ok_or(ProblemError::Arithmetic)?;
            }
        }
        for (i, &v) in combination[..n].iter().enumerate() {
            if v != if i == self.target { N::ONE } else { N::ZERO } {
                return Err(ProblemError::Certificate);
            }
        }
        if combination[n] != value {
            return Err(ProblemError::Certificate);
        }
        Ok(())
    }
}

impl Problem {
    /// Check a model by direct substitution, not by using the solver's pivots.
    pub fn verify_model(&self, q: &str, p: &str, witness: &ModelWitness) -> Result<()> {
        let (a, b, c) = self.identity(q, p)?;
        if (a, b, c)
            != (
                witness.question_sha256.clone(),
                witness.passage_sha256.clone(),
                witness.problem_sha256.clone(),
            )
            || witness.assignment.len() != self.variables.len()
        {
            return Err(ProblemError::Certificate);
        }
        let rows = self.matrix(q, p)?;
        let values = witness
            .assignment
            .iter()
            .map(|s| parse(s))
            .collect::<Result<Vec<_>>>()?;
        if values[self.target] != parse(&witness.target_value)? {
            return Err(ProblemError::Certificate);
        }
        for (&v, var) in values.iter().zip(&self.variables) {
            if var.domain == Domain::NonnegativeInteger && (!v.whole() || v < N::ZERO) {
                return Err(ProblemError::Domain);
            }
        }
        for row in rows {
            let mut sum = N::ZERO;
            for (&a, &b) in row.iter().zip(&values) {
                sum = sum
                    .add(a.mul(b).ok_or(ProblemError::Arithmetic)?)
                    .ok_or(ProblemError::Arithmetic)?;
            }
            if sum != row[values.len()] {
                return Err(ProblemError::Certificate);
            }
        }
        Ok(())
    }
    /// Infeasibility must be proven, not inferred from search exhaustion.
    pub fn verify_contradiction(&self, q: &str, p: &str, w: &ContradictionWitness) -> Result<()> {
        let (a, b, c) = self.identity(q, p)?;
        if (a, b, c)
            != (
                w.question_sha256.clone(),
                w.passage_sha256.clone(),
                w.problem_sha256.clone(),
            )
        {
            return Err(ProblemError::Certificate);
        }
        let rows = self.matrix(q, p)?;
        if w.multipliers.len() != rows.len() {
            return Err(ProblemError::Certificate);
        }
        let n = self.variables.len();
        let mut sum = vec![N::ZERO; n + 1];
        let mut dimension = None;
        for ((row, raw), relation) in rows.iter().zip(&w.multipliers).zip(&self.relations) {
            let weight = parse(raw)?;
            if weight != N::ZERO {
                let d = &self.variables[relation.terms[0].variable].dimension;
                if dimension.is_some_and(|x| x != d) {
                    return Err(ProblemError::Dimension);
                }
                dimension = Some(d);
            }
            for (total, &v) in sum.iter_mut().zip(row) {
                *total = total
                    .add(v.mul(weight).ok_or(ProblemError::Arithmetic)?)
                    .ok_or(ProblemError::Arithmetic)?;
            }
        }
        if sum[..n].iter().any(|&v| v != N::ZERO) || sum[n] == N::ZERO {
            return Err(ProblemError::Certificate);
        }
        Ok(())
    }
    /// Reconstruct the forced value and check its declared domain independently.
    pub fn verify_domain_contradiction(
        &self,
        q: &str,
        p: &str,
        w: &DomainContradictionWitness,
    ) -> Result<()> {
        let rows = self.matrix(q, p)?;
        let (a, b, c) = self.identity(q, p)?;
        if (a, b, c)
            != (
                w.question_sha256.clone(),
                w.passage_sha256.clone(),
                w.problem_sha256.clone(),
            )
            || w.multipliers.len() != rows.len()
        {
            return Err(ProblemError::Certificate);
        }
        let variable = self.variables.get(w.variable).ok_or(ProblemError::Shape)?;
        let value = parse(&w.value)?;
        if variable.domain != Domain::NonnegativeInteger || (value >= N::ZERO && value.whole()) {
            return Err(ProblemError::Domain);
        }
        let n = self.variables.len();
        let mut sum = vec![N::ZERO; n + 1];
        for ((row, raw), relation) in rows.iter().zip(&w.multipliers).zip(&self.relations) {
            let weight = parse(raw)?;
            if weight != N::ZERO
                && self.variables[relation.terms[0].variable].dimension != variable.dimension
            {
                return Err(ProblemError::Dimension);
            }
            for (total, &v) in sum.iter_mut().zip(row) {
                *total = total
                    .add(v.mul(weight).ok_or(ProblemError::Arithmetic)?)
                    .ok_or(ProblemError::Arithmetic)?;
            }
        }
        if sum[n] != value
            || sum[..n]
                .iter()
                .enumerate()
                .any(|(i, &v)| v != if i == w.variable { N::ONE } else { N::ZERO })
        {
            return Err(ProblemError::Certificate);
        }
        Ok(())
    }
    /// Bounded model search. Distinct models prove target ambiguity only within
    /// this proposed affine system. Incomplete never asserts impossibility.
    pub fn study_models(&self, q: &str, p: &str, budget: usize) -> Result<ModelStudy> {
        let Reduced {
            rows,
            provenance,
            pivots,
        } = self.reduce(q, p)?;
        let n = self.variables.len();
        let (question_sha256, passage_sha256, problem_sha256) = self.identity(q, p)?;
        if let Some(i) = rows
            .iter()
            .position(|r| r[..n].iter().all(|&x| x == N::ZERO) && r[n] != N::ZERO)
        {
            let proof = ContradictionWitness {
                question_sha256,
                passage_sha256,
                problem_sha256,
                multipliers: provenance[i].iter().map(|v| proof_wire(*v)).collect(),
            };
            self.verify_contradiction(q, p, &proof)?;
            return Ok(ModelStudy::InconsistentSystem { proof });
        }
        for (variable, pivot) in pivots.iter().enumerate() {
            let Some(r) = *pivot else { continue };
            let value = rows[r][n];
            if self.variables[variable].domain == Domain::NonnegativeInteger
                && (value < N::ZERO || !value.whole())
                && rows[r][..n]
                    .iter()
                    .enumerate()
                    .all(|(i, &v)| v == if i == variable { N::ONE } else { N::ZERO })
            {
                let proof = DomainContradictionWitness {
                    question_sha256,
                    passage_sha256,
                    problem_sha256,
                    variable,
                    value: proof_wire(value),
                    multipliers: provenance[r].iter().map(|v| proof_wire(*v)).collect(),
                };
                self.verify_domain_contradiction(q, p, &proof)?;
                return Ok(ModelStudy::InconsistentDomain { proof });
            }
        }
        if let Ok(proof) = self.solve(q, p) {
            return Ok(ModelStudy::UniqueWithinSystem { proof });
        }
        let free: Vec<_> = pivots
            .iter()
            .enumerate()
            .filter_map(|(i, p)| p.is_none().then_some(i))
            .collect();
        let mut first: Option<ModelWitness> = None;
        let mut checked_models = 0;
        // Preserve the single-axis witness search, then test paired directions
        // in the rational nullspace. Bounded by the same model budget; failure
        // to find a valid pair still proves nothing.
        let singles = free.iter().flat_map(|&i| {
            [-2, -1, 1, 2, 4, 8]
                .into_iter()
                .map(move |v| [Some((i, v)), None])
        });
        let pairs = free.iter().enumerate().flat_map(|(a, &i)| {
            free[a + 1..].iter().flat_map(move |&j| {
                [(1, 1), (-1, -1), (1, -1), (-1, 1), (2, 2), (4, 4), (8, 8)]
                    .into_iter()
                    .map(move |(u, v)| [Some((i, u)), Some((j, v))])
            })
        });
        let combinations = std::iter::once([None, None]).chain(singles).chain(pairs);
        for change in combinations.take(budget.min(193)) {
            checked_models += 1;
            let mut values = vec![N::ZERO; n];
            for (i, v) in change.into_iter().flatten() {
                values[i] = N::int(v);
            }
            for (i, pivot) in pivots.iter().enumerate() {
                if let Some(r) = *pivot {
                    let mut val = rows[r][n];
                    for &j in &free {
                        val = val
                            .sub(rows[r][j].mul(values[j]).ok_or(ProblemError::Arithmetic)?)
                            .ok_or(ProblemError::Arithmetic)?;
                    }
                    values[i] = val;
                }
            }
            let witness = ModelWitness {
                question_sha256: question_sha256.clone(),
                passage_sha256: passage_sha256.clone(),
                problem_sha256: problem_sha256.clone(),
                assignment: values.iter().map(|v| proof_wire(*v)).collect(),
                target_value: proof_wire(values[self.target]),
            };
            match self.verify_model(q, p, &witness) {
                Ok(()) => {}
                Err(ProblemError::Domain) => continue,
                Err(e) => return Err(e),
            }
            // A valid model can establish consistency even when the original
            // zero-free-variable witness violates a domain. A unit target row
            // independently proves uniqueness over every satisfying assignment.
            if let Some(r) = pivots[self.target] {
                if rows[r][..n]
                    .iter()
                    .enumerate()
                    .all(|(i, &v)| v == if i == self.target { N::ONE } else { N::ZERO })
                {
                    let proof = Certificate {
                        question_sha256: question_sha256.clone(),
                        passage_sha256: passage_sha256.clone(),
                        problem_sha256: problem_sha256.clone(),
                        value: witness.target_value,
                        assignment: witness.assignment,
                        multipliers: provenance[r].iter().map(|v| proof_wire(*v)).collect(),
                    };
                    self.verify(q, p, &proof)?;
                    return Ok(ModelStudy::UniqueWithinSystem { proof });
                }
            }
            if let Some(prev) = &first {
                if prev.target_value != witness.target_value {
                    return Ok(ModelStudy::DistinctModels {
                        first: prev.clone(),
                        second: witness,
                    });
                }
            } else {
                first = Some(witness)
            }
        }
        Ok(ModelStudy::Incomplete { checked_models })
    }
}

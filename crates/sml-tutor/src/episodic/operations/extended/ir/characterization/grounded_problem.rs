//! Numeric provenance for affine hypotheses. Values are reconstructed from
//! source spans, explicit mathematical words and the existing unit table.
//! This is not a semantic parser or proof of the asserted relation/target.
use super::super::super::{number::N, units::Unit};
use super::super::{tag, whole_numeric_span, Source, Span};
use super::problem::{Certificate, Evidence, Problem, ProblemError, Relation, Term, Variable};
use serde::{Deserialize, Serialize};
use sml_core::tutor::hash::Digest;

type Result<T> = std::result::Result<T, ProblemError>;
const MAX_VARIABLES: usize = 32;
const MAX_RELATIONS: usize = 64;

/// Only structural constants are provided as literal enum values. Other
/// values must be reconstructed from their named source occurrence.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ScalarSource {
    Zero {},
    One {},
    MinusOne {},
    Number {
        number: Evidence,
    },
    NumberWord {
        word: Evidence,
    },
    RatioWord {
        word: Evidence,
    },
    Percent {
        number: Evidence,
        marker: Evidence,
    },
    /// Unit conversion is exact using the existing canonical unit table.
    UnitRatio {
        from: Evidence,
        to: Evidence,
    },
    Measure {
        number: Evidence,
        unit: Evidence,
    },
    Count {
        number: Evidence,
        object: Evidence,
    },
    Rate {
        number: Evidence,
        unit: Evidence,
        marker: Evidence,
        denominator: Evidence,
    },
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GroundedScalar {
    pub source: ScalarSource,
    /// Sign proposed by the relation compiler, not a semantic proof.
    pub negate: bool,
}
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GroundedTerm {
    pub variable: usize,
    pub coefficient: GroundedScalar,
}
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GroundedRelation {
    pub terms: Vec<GroundedTerm>,
    pub constant: GroundedScalar,
    pub evidence: Vec<Evidence>,
}
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GroundedProblem {
    pub french: bool,
    pub variables: Vec<Variable>,
    pub relations: Vec<GroundedRelation>,
    pub target: usize,
    pub target_evidence: Evidence,
}

/// Source and relation identities prevent a valid arithmetic receipt from
/// being silently attached to a different scalar provenance hypothesis.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GroundedCertificate {
    pub hypothesis_sha256: String,
    pub arithmetic: Certificate,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Dimension {
    Scalar,
    Unit(&'static str),
    Count(String),
    RateUnit(&'static str, &'static str),
    RateCount(&'static str, String),
}
impl Dimension {
    pub(super) fn label(&self) -> String {
        match self {
            Self::Scalar => "scalar".to_owned(),
            Self::Unit(kind) => (*kind).to_owned(),
            Self::Count(noun) => format!("count:{noun}"),
            Self::RateUnit(a, b) => format!("rate:{a}/{b}"),
            Self::RateCount(a, b) => format!("rate:{a}/count:{b}"),
        }
    }
}

fn span(e: Evidence) -> Span {
    Span {
        source: if e.question {
            Source::Question
        } else {
            Source::Passage
        },
        start: e.start,
        end: e.end,
    }
}
fn text<'a>(e: Evidence, q: &'a str, p: &'a str) -> Result<&'a str> {
    let source = if e.question { q } else { p };
    source
        .get(e.start..e.end)
        .filter(|v| !v.trim().is_empty())
        .ok_or(ProblemError::Source)
}
fn number(e: Evidence, q: &str, p: &str, french: bool) -> Result<N> {
    let raw = whole_numeric_span(span(e), q, p).map_err(|_| ProblemError::Source)?;
    N::parse(raw, french).ok_or(ProblemError::Source)
}
/// A token boundary, not a semantic relation check.
fn whole_word(e: Evidence, q: &str, p: &str) -> Result<String> {
    let v = text(e, q, p)?;
    let source = if e.question { q } else { p };
    let prior = source
        .get(..e.start)
        .ok_or(ProblemError::Source)?
        .chars()
        .next_back();
    let next = source
        .get(e.end..)
        .ok_or(ProblemError::Source)?
        .chars()
        .next();
    if prior.is_some_and(|c| c.is_alphabetic() || c.is_numeric())
        || next.is_some_and(|c| c.is_alphabetic() || c.is_numeric())
    {
        return Err(ProblemError::Source);
    }
    Ok(v.to_lowercase())
}
fn attached(a: Evidence, b: Evidence, q: &str, p: &str) -> Result<()> {
    text(a, q, p)?;
    text(b, q, p)?;
    if a.question != b.question {
        return Err(ProblemError::Source);
    }
    let source = if a.question { q } else { p };
    let gap = if a.end <= b.start {
        source.get(a.end..b.start)
    } else if b.end <= a.start {
        source.get(b.end..a.start)
    } else {
        None
    };
    if !gap.is_some_and(|s| s.chars().all(char::is_whitespace)) {
        return Err(ProblemError::Source);
    }
    Ok(())
}
fn number_word(w: &str) -> Option<N> {
    let n = match w {
        "zero" | "zéro" => 0,
        "one" | "un" | "une" => 1,
        "two" | "deux" => 2,
        "three" | "trois" => 3,
        "four" | "quatre" => 4,
        "five" | "cinq" => 5,
        "six" => 6,
        "seven" | "sept" => 7,
        "eight" | "huit" => 8,
        "nine" | "neuf" => 9,
        "ten" | "dix" => 10,
        "eleven" | "onze" => 11,
        "twelve" | "douze" => 12,
        "thirteen" | "treize" => 13,
        "fourteen" | "quatorze" => 14,
        "fifteen" | "quinze" => 15,
        "sixteen" | "seize" => 16,
        "seventeen" => 17,
        "eighteen" => 18,
        "nineteen" => 19,
        "twenty" | "vingt" => 20,
        _ => return None,
    };
    Some(N::int(n))
}
fn ratio_word(w: &str) -> Option<N> {
    match w {
        "twice" | "double" => Some(N::int(2)),
        "triple" => Some(N::int(3)),
        "half" | "moitié" => N::new(1, 2),
        "quarter" | "quart" => N::new(1, 4),
        "third" | "tiers" => N::new(1, 3),
        // Reuse the exact partitive lexical reader for compound source
        // quantifiers, not an inferred literal or guessed denominator.
        _ if w.contains('-')
            || w.contains(' ')
            || matches!(
                w,
                "fourth" | "fifth" | "sixth" | "seventh" | "eighth" | "ninth" | "tenth"
            ) =>
        {
            super::partitive_witness::quantifier_evidence(w)
        }
        _ => None,
    }
}
fn source_ratio(e: Evidence, q: &str, p: &str) -> Result<N> {
    let w = whole_word(e, q, p)?;
    let source = if e.question { q } else { p };
    // A subword of a hyphenated fraction is not the whole source ratio.
    if source.get(..e.start).and_then(|s| s.chars().next_back()) == Some('-')
        || source.get(e.end..).and_then(|s| s.chars().next()) == Some('-')
    {
        return Err(ProblemError::Source);
    }
    ratio_word(&w).ok_or(ProblemError::Source)
}
fn unit(e: Evidence, q: &str, p: &str) -> Result<Unit> {
    let v = text(e, q, p)?;
    let raw = if matches!(v, "$" | "€" | "£" | "¢") {
        v.to_owned()
    } else {
        whole_word(e, q, p)?
    };
    Unit::from(&raw).ok_or(ProblemError::Dimension)
}
fn number_or_word(e: Evidence, q: &str, p: &str, french: bool) -> Result<N> {
    number(e, q, p, french)
        .or_else(|_| number_word(&whole_word(e, q, p)?).ok_or(ProblemError::Source))
}

impl GroundedScalar {
    pub(super) fn resolve(self, q: &str, p: &str, french: bool) -> Result<(N, Dimension)> {
        let (value, dimension) = match self.source {
            ScalarSource::Zero {} => (N::ZERO, Dimension::Scalar),
            ScalarSource::One {} => (N::ONE, Dimension::Scalar),
            ScalarSource::MinusOne {} => (N::ONE.neg(), Dimension::Scalar),
            ScalarSource::Number { number: e } => (number(e, q, p, french)?, Dimension::Scalar),
            ScalarSource::NumberWord { word } => (
                number_word(&whole_word(word, q, p)?).ok_or(ProblemError::Source)?,
                Dimension::Scalar,
            ),
            ScalarSource::RatioWord { word } => (source_ratio(word, q, p)?, Dimension::Scalar),
            ScalarSource::Percent { number: e, marker } => {
                attached(e, marker, q, p)?;
                let marker_text = text(marker, q, p)?;
                if marker.start < e.end
                    || (marker_text != "%"
                        && !matches!(whole_word(marker, q, p)?.as_str(), "percent" | "pourcent"))
                {
                    return Err(ProblemError::Source);
                }
                (
                    number(e, q, p, french)?
                        .div(N::int(100))
                        .ok_or(ProblemError::Arithmetic)?,
                    Dimension::Scalar,
                )
            }
            ScalarSource::UnitRatio { from, to } => {
                let a = unit(from, q, p)?;
                let b = unit(to, q, p)?;
                (
                    a.convert(N::ONE, b).ok_or(ProblemError::Dimension)?,
                    Dimension::Scalar,
                )
            }
            ScalarSource::Measure { number: e, unit: u } => {
                attached(e, u, q, p)?;
                let k = unit(u, q, p)?;
                (
                    number_or_word(e, q, p, french)?
                        .mul(k.factor)
                        .ok_or(ProblemError::Arithmetic)?,
                    Dimension::Unit(k.kind),
                )
            }
            ScalarSource::Rate {
                number: e,
                unit: u,
                marker,
                denominator,
            } => {
                attached(e, u, q, p)?;
                let tail = if e.end > u.end { e } else { u };
                attached(tail, marker, q, p)?;
                attached(marker, denominator, q, p)?;
                if marker.start < tail.end || denominator.start < marker.end {
                    return Err(ProblemError::Source);
                }
                let mark = text(marker, q, p)?;
                if mark != "/" && !matches!(whole_word(marker, q, p)?.as_str(), "per" | "par") {
                    return Err(ProblemError::Source);
                }
                let numerator = unit(u, q, p)?;
                let base = number_or_word(e, q, p, french)?
                    .mul(numerator.factor)
                    .ok_or(ProblemError::Arithmetic)?;
                if let Ok(den) = unit(denominator, q, p) {
                    let n = base.div(den.factor).ok_or(ProblemError::Arithmetic)?;
                    if numerator.kind == den.kind {
                        (n, Dimension::Scalar)
                    } else {
                        (n, Dimension::RateUnit(numerator.kind, den.kind))
                    }
                } else {
                    let noun = whole_word(denominator, q, p)?;
                    super::witness::count_noun(&noun).map_err(|_| ProblemError::Dimension)?;
                    (base, Dimension::RateCount(numerator.kind, noun))
                }
            }
            ScalarSource::Count { number: e, object } => {
                attached(e, object, q, p)?;
                if object.start < e.end {
                    return Err(ProblemError::Source);
                }
                let noun = tag(&whole_word(object, q, p)?).map_err(|_| ProblemError::Source)?;
                (number_or_word(e, q, p, french)?, Dimension::Count(noun))
            }
        };
        Ok((if self.negate { value.neg() } else { value }, dimension))
    }
}
impl GroundedProblem {
    fn hypothesis_identity(&self) -> Result<String> {
        let raw = serde_json::to_vec(self).map_err(|_| ProblemError::Shape)?;
        Ok(Digest::of(&raw).to_hex())
    }
    /// Reconstructs every affine coefficient and RHS. A count noun or unit
    /// association is lexical, not proof of the entity, event or query role.
    pub fn compile(&self, q: &str, p: &str) -> Result<Problem> {
        if q.is_empty() || q.len() > 2048 || p.is_empty() || p.len() > 16_384 {
            return Err(ProblemError::Source);
        }
        if self.variables.is_empty()
            || self.variables.len() > MAX_VARIABLES
            || self.target >= self.variables.len()
            || self.relations.is_empty()
            || self.relations.len() > MAX_RELATIONS
        {
            return Err(ProblemError::Shape);
        }
        let mut relations = Vec::with_capacity(self.relations.len());
        for r in &self.relations {
            if r.terms.is_empty() || r.terms.len() > self.variables.len() {
                return Err(ProblemError::Shape);
            }
            let mut terms = Vec::with_capacity(r.terms.len());
            for t in &r.terms {
                let (v, d) = t.coefficient.resolve(q, p, self.french)?;
                if d != Dimension::Scalar {
                    return Err(ProblemError::Dimension);
                }
                terms.push(Term {
                    variable: t.variable,
                    coefficient: super::problem::proof_wire(v),
                });
            }
            let variable = self
                .variables
                .get(r.terms[0].variable)
                .ok_or(ProblemError::Shape)?;
            let (constant, dimension) = r.constant.resolve(q, p, self.french)?;
            let structural_zero = matches!(r.constant.source, ScalarSource::Zero {});
            if !structural_zero && variable.dimension != dimension.label() {
                return Err(ProblemError::Dimension);
            }
            relations.push(Relation {
                terms,
                constant: super::problem::proof_wire(constant),
                evidence: r.evidence.clone(),
            });
        }
        Ok(Problem {
            variables: self.variables.clone(),
            relations,
            target: self.target,
            target_evidence: self.target_evidence,
        })
    }
    pub fn solve(&self, q: &str, p: &str) -> Result<GroundedCertificate> {
        let problem = self.compile(q, p)?;
        let arithmetic = problem.solve(q, p)?;
        Ok(GroundedCertificate {
            hypothesis_sha256: self.hypothesis_identity()?,
            arithmetic,
        })
    }
    /// Bind an independently verified algebraic receipt (including one using
    /// a nonzero feasible assignment) to the exact source hypothesis.
    pub(super) fn bind_certificate(
        &self,
        q: &str,
        p: &str,
        arithmetic: Certificate,
    ) -> Result<GroundedCertificate> {
        let certificate = GroundedCertificate {
            hypothesis_sha256: self.hypothesis_identity()?,
            arithmetic,
        };
        self.verify(q, p, &certificate)?;
        Ok(certificate)
    }
    pub fn verify(&self, q: &str, p: &str, certificate: &GroundedCertificate) -> Result<()> {
        let problem = self.compile(q, p)?;
        if self.hypothesis_identity()? != certificate.hypothesis_sha256 {
            return Err(ProblemError::Certificate);
        }
        problem.verify(q, p, &certificate.arithmetic)
    }
}

/// A source-checked lexical fact candidate, not an asserted semantic fact.
/// The original observation and unresolved reason remain visible even when
/// no scalar can be reconstructed by the independently replayable R2 forms.
#[derive(Debug, Serialize)]
pub struct CandidateObservation {
    pub observation: super::Observation,
    pub candidate: Option<GroundedScalar>,
    pub canonical: Option<String>,
    pub dimension: Option<String>,
    pub unresolved: Option<&'static str>,
}

#[derive(Debug, Serialize)]
pub struct ScalarInventory {
    pub schema: &'static str,
    pub question_sha256: String,
    pub passage_sha256: String,
    pub french: bool,
    pub target: super::Target,
    pub candidates: Vec<CandidateObservation>,
    pub unparsed: Vec<Span>,
}

fn evidence(s: Span) -> Evidence {
    Evidence {
        question: s.source == Source::Question,
        start: s.start,
        end: s.end,
    }
}
fn adjacent_symbol(e: Evidence, q: &str, p: &str, suffix: bool) -> Option<Evidence> {
    let doc = if e.question { q } else { p };
    if suffix {
        let tail = doc.get(e.end..)?;
        let trimmed = tail.trim_start();
        let c = trimmed.chars().next()?;
        if matches!(c, '$' | '€' | '£' | '¢' | '%') {
            let start = e.end + tail.len() - trimmed.len();
            return Some(Evidence {
                start,
                end: start + c.len_utf8(),
                ..e
            });
        }
    } else {
        let head = doc.get(..e.start)?.trim_end();
        let c = head.chars().next_back()?;
        if matches!(c, '$' | '€' | '£' | '¢') {
            return Some(Evidence {
                start: head.len() - c.len_utf8(),
                end: head.len(),
                ..e
            });
        }
    }
    None
}

fn reconstruct_observation(
    o: &super::Observation,
    q: &str,
    p: &str,
    french: bool,
) -> Option<(GroundedScalar, N, Dimension)> {
    let e = evidence(o.number);
    let item = o.item.map(evidence);
    let goal = N::parse(&o.magnitude, french)?;
    let expected = match (o.unit_kind, &o.scale) {
        (Some(kind), Some(scale)) => (goal.mul(N::parse(scale, french)?)?, Dimension::Unit(kind)),
        (None, None) => (goal, Dimension::Scalar),
        _ => return None,
    };
    let mut proposals = Vec::new();
    if o.percent {
        for marker in adjacent_symbol(e, q, p, true).into_iter().chain(item) {
            proposals.push(ScalarSource::Percent { number: e, marker });
        }
    } else if o.unit_kind.is_some() {
        for unit in adjacent_symbol(e, q, p, false)
            .into_iter()
            .chain(adjacent_symbol(e, q, p, true))
            .chain(item)
        {
            proposals.push(ScalarSource::Measure { number: e, unit });
        }
    } else {
        proposals.extend([
            ScalarSource::Number { number: e },
            ScalarSource::NumberWord { word: e },
            ScalarSource::RatioWord { word: e },
        ]);
    }
    // Never use a matching magnitude from another source occurrence, infer a
    // conversion/direction, or coerce a dimensionless fallback into a unit.
    proposals.into_iter().find_map(|source| {
        let scalar = GroundedScalar {
            source,
            negate: false,
        };
        let (actual, dimension) = scalar.resolve(q, p, french).ok()?;
        (actual == expected.0 && dimension == expected.1).then_some((scalar, actual, dimension))
    })
}

/// Reuse the native observation path without dispatching a reader or solver.
/// The result can feed a relation-hypothesis constructor; it cannot admit an
/// answer. Missing evidence is represented, never silently filled.
pub fn inventory(q: &str, p: &str) -> std::result::Result<ScalarInventory, super::Refusal> {
    inventory_mode(q, p, false)
}
/// Research-only single-part source inventory; no text is moved, duplicated,
/// or synthesized to satisfy a downstream solver contract.
pub fn inventory_research(
    q: &str,
    p: &str,
) -> std::result::Result<ScalarInventory, super::Refusal> {
    inventory_mode(q, p, true)
}
fn inventory_mode(
    q: &str,
    p: &str,
    single_part: bool,
) -> std::result::Result<ScalarInventory, super::Refusal> {
    let (target, observed, unparsed) = if single_part {
        super::observe::extract_research(q, p)?
    } else {
        super::observe::extract(q, p)?
    };
    let french = super::super::super::localized(&q.to_lowercase());
    let candidates = observed
        .into_iter()
        .map(|observation| {
            let found = reconstruct_observation(&observation, q, p, french);
            let (candidate, canonical, dimension, unresolved) = match found {
                Some((scalar, value, dimension)) => (
                    Some(scalar),
                    Some(value.render()),
                    Some(dimension.label()),
                    None,
                ),
                None => (None, None, None, Some("unreconstructed_source")),
            };
            CandidateObservation {
                observation,
                candidate,
                canonical,
                dimension,
                unresolved,
            }
        })
        .collect();
    Ok(ScalarInventory {
        schema: "sml-numeric-scalar-inventory/v1",
        question_sha256: Digest::of(q.as_bytes()).to_hex(),
        passage_sha256: Digest::of(p.as_bytes()).to_hex(),
        french,
        target,
        candidates,
        unparsed,
    })
}

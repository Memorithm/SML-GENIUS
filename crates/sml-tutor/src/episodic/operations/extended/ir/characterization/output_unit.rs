//! Explicit interrogative output-unit contract, not semantic admission.
//! Only a unit immediately named in the question's quantity request is used;
//! incidental units elsewhere never determine the answer dimension.
use super::super::super::{number::N, units::Unit};
use super::super::{Source, Span};
use super::grounded_program::{GroundedProgram, ProgramCertificate};
use super::problem::ProblemError;
use crate::episodic::text::tokenize;
use serde::Serialize;
#[derive(Clone, Debug, Serialize)]
pub struct TargetUnit {
    pub span: Span,
    pub kind: &'static str,
    pub base_factor: String,
}
#[derive(Debug, Serialize)]
pub struct OutputReceipt {
    pub target: TargetUnit,
    pub program_sha256: String,
    pub question_sha256: String,
    pub passage_sha256: String,
    pub normalized_value: String,
    pub semantic_verified: bool,
}
/// A deliberately narrow source contract. No guessing from a unit elsewhere
/// in the question or from an arithmetic candidate's value.
pub fn target(q: &str) -> Option<TargetUnit> {
    let t = tokenize(q);
    let mut candidates = vec![];
    for i in 0..t.len() {
        let w = t[i].lower.as_str();
        let next = t.get(i + 1).map(|x| x.lower.as_str());
        let after = match (w, next) {
            ("how", Some("many" | "much")) => i + 2,
            ("combien", Some("de" | "d")) => i + 2,
            ("combien", _) => i + 1,
            _ => continue,
        };
        let Some(u) = t.get(after) else { continue };
        if u.lower.chars().count() < 2 {
            continue;
        }
        let Some(unit) = Unit::from(&u.lower) else {
            continue;
        };
        let span = Span {
            source: Source::Question,
            start: u.lo,
            end: u.hi,
        };
        if !candidates.iter().any(|a: &TargetUnit| a.span == span) {
            candidates.push(TargetUnit {
                span,
                kind: unit.kind,
                base_factor: unit.factor.render(),
            });
        }
    }
    (candidates.len() == 1).then(|| candidates.remove(0))
}
/// Verify exact arithmetic and dimensional compatibility, then convert to the
/// explicitly requested unit. A successful receipt proves only the output-unit
/// contract, not which source quantities or operations were semantically right.
pub fn verify(
    q: &str,
    p: &str,
    program: &GroundedProgram,
    certificate: &ProgramCertificate,
) -> Result<OutputReceipt, ProblemError> {
    program.verify(q, p, certificate)?;
    let t = target(q).ok_or(ProblemError::Source)?;
    let root = certificate
        .values
        .get(program.root)
        .ok_or(ProblemError::Shape)?;
    if root.dimension != vec![(t.kind.to_owned(), 1)] {
        return Err(ProblemError::Dimension);
    }
    let raw = q
        .get(t.span.start..t.span.end)
        .ok_or(ProblemError::Source)?;
    let unit = Unit::from(&raw.to_lowercase()).ok_or(ProblemError::Dimension)?;
    let v = N::parse(&root.value, false)
        .ok_or(ProblemError::Arithmetic)?
        .div(unit.factor)
        .ok_or(ProblemError::Arithmetic)?;
    let (a, b) = v.rational_pair();
    let normalized_value = if b == 1 {
        a.to_string()
    } else {
        format!("{a}/{b}")
    };
    Ok(OutputReceipt {
        target: t,
        program_sha256: certificate.program_sha256.clone(),
        question_sha256: certificate.question_sha256.clone(),
        passage_sha256: certificate.passage_sha256.clone(),
        normalized_value,
        semantic_verified: false,
    })
}

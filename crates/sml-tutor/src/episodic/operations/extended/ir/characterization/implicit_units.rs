//! Candidate implicit conversion constants from explicitly observed units.
//! No exchange rate, calendar approximation or semantic selection is inferred.
use super::super::super::{number::N, units::Unit};
use super::{
    grounded_problem::{GroundedScalar, ScalarInventory, ScalarSource},
    problem::Evidence,
};
use crate::episodic::text::tokenize;
use serde::Serialize;

const MAX_UNIT_MENTIONS: usize = 32;
const MAX_CONVERSIONS: usize = 64;
#[derive(Debug, Serialize)]
pub struct ConversionCandidate {
    pub scalar: GroundedScalar,
    pub factor: String,
    pub dimension: &'static str,
}
#[derive(Debug, Serialize)]
pub struct ConversionInventory {
    pub candidates: Vec<ConversionCandidate>,
    pub unit_mentions: usize,
    pub truncated: bool,
}
fn raw<'a>(e: Evidence, q: &'a str, p: &'a str) -> Option<&'a str> {
    if e.question {
        q.get(e.start..e.end)
    } else {
        p.get(e.start..e.end)
    }
}
/// Explicit attached units from R3, plus possible units in the question.
/// Question terms are merely candidates; single-character words are omitted
/// unless already attached to an observed number (avoid currency/letter roles).
pub fn suggest(q: &str, p: &str, source: &ScalarInventory) -> ConversionInventory {
    let mut units: Vec<(Evidence, Unit)> = vec![];
    for c in &source.candidates {
        if let Some(GroundedScalar {
            source: ScalarSource::Measure { unit, .. },
            ..
        }) = c.candidate
        {
            if let Some(u) = raw(unit, q, p).and_then(|s| Unit::from(&s.to_lowercase())) {
                if !units.iter().any(|(e, _)| *e == unit) {
                    units.push((unit, u));
                }
            }
        }
    }
    for t in tokenize(q) {
        if t.lower.chars().count() < 2 {
            continue;
        }
        if let Some(u) = Unit::from(&t.lower) {
            let e = Evidence {
                question: true,
                start: t.lo,
                end: t.hi,
            };
            if !units.iter().any(|(v, _)| *v == e) {
                units.push((e, u));
            }
        }
    }
    let unit_mentions = units.len();
    let mut truncated = unit_mentions > MAX_UNIT_MENTIONS;
    units.truncate(MAX_UNIT_MENTIONS);
    let mut candidates = Vec::new();
    'outer: for &(a, u) in &units {
        for &(b, v) in &units {
            if a == b || u.kind != v.kind || u.factor == v.factor {
                continue;
            }
            if candidates.len() == MAX_CONVERSIONS {
                truncated = true;
                break 'outer;
            }
            if let Some(f) = u.convert(N::ONE, v) {
                candidates.push(ConversionCandidate {
                    scalar: GroundedScalar {
                        source: ScalarSource::UnitRatio { from: a, to: b },
                        negate: false,
                    },
                    factor: f.render(),
                    dimension: u.kind,
                });
            }
        }
    }
    ConversionInventory {
        candidates,
        unit_mentions,
        truncated,
    }
}

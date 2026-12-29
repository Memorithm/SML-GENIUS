//! Explicit per-unit and per-item rate hypotheses, separate from ordinary
//! measures. No unknown unit or monetary exchange rate is manufactured.
use super::{
    grounded_problem::{GroundedScalar, ScalarInventory, ScalarSource},
    problem::Evidence,
};
use serde::Serialize;
#[derive(Debug, Serialize)]
pub struct RateCandidate {
    pub observation: usize,
    pub scalar: GroundedScalar,
    pub canonical: String,
    pub dimension: String,
}
fn next_word(text: &str, start: usize, question: bool) -> Option<Evidence> {
    let tail = text.get(start..)?;
    let trimmed = tail.trim_start();
    let lo = start + tail.len() - trimmed.len();
    let len = trimmed
        .chars()
        .take_while(|c| c.is_alphabetic())
        .map(char::len_utf8)
        .sum::<usize>();
    (len > 0).then_some(Evidence {
        question,
        start: lo,
        end: lo + len,
    })
}
/// A source may admit both an ordinary amount and a rate; keep both hypotheses
/// without using the same quantity twice as independent facts.
pub fn suggest(q: &str, p: &str, inventory: &ScalarInventory) -> Vec<RateCandidate> {
    let mut out = vec![];
    for (i, x) in inventory.candidates.iter().enumerate() {
        let Some(GroundedScalar {
            source: ScalarSource::Measure { number, unit },
            ..
        }) = x.candidate
        else {
            continue;
        };
        let question = number.question;
        let doc = if question { q } else { p };
        let end = number.end.max(unit.end);
        let tail = match doc.get(end..) {
            Some(v) => v,
            None => continue,
        };
        let trim = tail.trim_start();
        let start = end + tail.len() - trim.len();
        let marker = if trim.starts_with('/') {
            Evidence {
                question,
                start,
                end: start + 1,
            }
        } else if let Some(m) = next_word(doc, end, question) {
            if !matches!(
                doc.get(m.start..m.end).map(str::to_lowercase).as_deref(),
                Some("per" | "par")
            ) {
                continue;
            }
            m
        } else {
            continue;
        };
        let Some(denominator) = next_word(doc, marker.end, question) else {
            continue;
        };
        let scalar = GroundedScalar {
            source: ScalarSource::Rate {
                number,
                unit,
                marker,
                denominator,
            },
            negate: false,
        };
        if let Ok((value, dimension)) = scalar.resolve(q, p, inventory.french) {
            out.push(RateCandidate {
                observation: i,
                scalar,
                canonical: value.render(),
                dimension: dimension.label(),
            });
        }
    }
    out
}

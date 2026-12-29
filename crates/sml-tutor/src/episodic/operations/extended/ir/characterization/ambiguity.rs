//! Source ambiguity ledger. No candidate is deleted or disambiguated by
//! numeric equality. This offers explicit constraints to a future binder.
use super::super::{Source, Span};
use super::grounded_problem::ScalarInventory;
use serde::Serialize;
const MAX_LINKS: usize = 256;
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AmbiguityKind {
    OverlappingSource,
    AdjacentQuantities,
    SameValueDistinctSource,
    SameOwnerItemDistinctQuantity,
}
#[derive(Debug, Serialize)]
pub struct AmbiguityLink {
    pub left: usize,
    pub right: usize,
    pub kind: AmbiguityKind,
}
#[derive(Debug, Serialize)]
pub struct AmbiguityLedger {
    pub links: Vec<AmbiguityLink>,
    pub unresolved: Vec<usize>,
    pub unparsed: Vec<Span>,
    pub truncated: bool,
}
fn raw<'a>(s: Span, q: &'a str, p: &'a str) -> Option<&'a str> {
    match s.source {
        Source::Question => q,
        Source::Passage => p,
    }
    .get(s.start..s.end)
}
fn equals(a: Option<Span>, b: Option<Span>, q: &str, p: &str) -> bool {
    a.zip(b).is_some_and(|(x, y)| {
        raw(x, q, p)
            .zip(raw(y, q, p))
            .is_some_and(|(a, b)| a.to_lowercase() == b.to_lowercase())
    })
}
fn relation(a: Span, b: Span, q: &str, p: &str) -> Option<AmbiguityKind> {
    if a.source != b.source {
        return None;
    }
    if a.start < b.end && b.start < a.end {
        return Some(AmbiguityKind::OverlappingSource);
    }
    let doc = match a.source {
        Source::Question => q,
        Source::Passage => p,
    };
    let gap = if a.end <= b.start {
        doc.get(a.end..b.start)
    } else {
        doc.get(b.end..a.start)
    };
    if gap.is_some_and(|s| {
        s.chars()
            .all(|c| c.is_whitespace() || matches!(c, '-' | '–' | '—'))
    }) {
        Some(AmbiguityKind::AdjacentQuantities)
    } else {
        None
    }
}
pub fn inspect(q: &str, p: &str, inventory: &ScalarInventory) -> AmbiguityLedger {
    let mut links = vec![];
    let mut truncated = false;
    'outer: for (i, a) in inventory.candidates.iter().enumerate() {
        for (j, b) in inventory.candidates.iter().enumerate().skip(i + 1) {
            let mut kinds = vec![];
            if let Some(k) = relation(a.observation.number, b.observation.number, q, p) {
                kinds.push(k);
            }
            if a.observation.number != b.observation.number
                && a.canonical.is_some()
                && a.canonical == b.canonical
                && a.dimension == b.dimension
            {
                kinds.push(AmbiguityKind::SameValueDistinctSource);
            }
            if a.observation.number != b.observation.number
                && equals(a.observation.subject, b.observation.subject, q, p)
                && equals(a.observation.item, b.observation.item, q, p)
            {
                kinds.push(AmbiguityKind::SameOwnerItemDistinctQuantity);
            }
            for kind in kinds {
                if links.len() == MAX_LINKS {
                    truncated = true;
                    break 'outer;
                }
                links.push(AmbiguityLink {
                    left: i,
                    right: j,
                    kind,
                });
            }
        }
    }
    AmbiguityLedger {
        links,
        unresolved: inventory
            .candidates
            .iter()
            .enumerate()
            .filter(|(_, c)| c.candidate.is_none())
            .map(|(i, _)| i)
            .collect(),
        unparsed: inventory.unparsed.clone(),
        truncated,
    }
}

//! Goal-first source contract. A question may contain mathematical premises
//! before its final interrogative; never drop them or force a single owner.
use super::super::{Source, Span};
use super::goal_inventory::{GoalInventory, ReferentKind};
use crate::episodic::text::tokenize;
use serde::Serialize;
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Count,
    Amount,
    Duration,
    Distance,
    Difference,
    Total,
    Rate,
    Mean,
    Remaining,
    Inverse,
    Unknown,
}
#[derive(Debug, Serialize)]
pub struct GoalContract {
    pub query: Span,
    pub premise_prefix: Option<Span>,
    pub target_phrase: Option<Span>,
    pub referents: Vec<Span>,
    /// Preserve query mentions even when no passage occurrence links them.
    pub query_referents: Vec<Span>,
    pub unresolved_referents: Vec<Span>,
    pub unresolved_referent: bool,
    pub kinds: Vec<Kind>,
    pub semantic_verified: bool,
}
fn qspan(start: usize, end: usize) -> Span {
    Span {
        source: Source::Question,
        start,
        end,
    }
}
#[must_use]
pub fn suggest(q: &str, g: &GoalInventory) -> Option<GoalContract> {
    let t = tokenize(q);
    let i = t.iter().rposition(|t| {
        matches!(
            t.lower.as_str(),
            "how" | "what" | "which" | "combien" | "quel" | "quelle" | "find" | "determine"
        )
    })?;
    let query = qspan(t[i].lo, q.len());
    let premise_prefix = (i > 0).then(|| qspan(0, t[i].lo));
    let after = &t[i..];
    let mut kinds = vec![];
    let mut add = |k| {
        if !kinds.contains(&k) {
            kinds.push(k);
        }
    };
    match (
        after.first().map(|t| t.lower.as_str()),
        after.get(1).map(|t| t.lower.as_str()),
    ) {
        (Some("how"), Some("many")) => add(Kind::Count),
        (Some("how"), Some("much")) => add(Kind::Amount),
        (Some("how"), Some("long")) => add(Kind::Duration),
        (Some("how"), Some("far" | "farther")) => add(Kind::Distance),
        _ => {}
    }
    for t in after {
        match t.lower.as_str() {
            "more" | "less" | "fewer" | "difference" | "farther" | "moins" | "écart" => {
                add(Kind::Difference)
            }
            "total" | "altogether" | "combined" | "sum" | "ensemble" => add(Kind::Total),
            "average" | "mean" | "moyenne" => add(Kind::Mean),
            "per" | "rate" | "par" | "each" => add(Kind::Rate),
            "left" | "remaining" | "restant" | "reste" => add(Kind::Remaining),
            "initially" | "before" | "départ" => add(Kind::Inverse),
            _ => {}
        }
    }
    if kinds.is_empty() {
        kinds.push(Kind::Unknown);
    }
    let target_phrase = if after.first().is_some_and(|t| t.lower == "how") && after.len() > 2 {
        let stop = after[2..].iter().position(|t| {
            matches!(
                t.lower.as_str(),
                "does"
                    | "did"
                    | "do"
                    | "is"
                    | "are"
                    | "was"
                    | "were"
                    | "will"
                    | "can"
                    | "would"
                    | "should"
            )
        });
        stop.filter(|&n| n > 0)
            .map(|n| qspan(after[2].lo, after[1 + n].hi))
    } else {
        None
    };
    let referents = g
        .referents
        .iter()
        .filter(|r| r.question.start >= query.start)
        .filter_map(|r| r.source)
        .collect();
    let mut query_referents = Vec::new();
    let mut unresolved_referents = Vec::new();
    for r in g
        .referents
        .iter()
        .filter(|r| r.question.start >= query.start)
    {
        if !query_referents.contains(&r.question) {
            query_referents.push(r.question);
        }
        if matches!(
            r.kind,
            ReferentKind::UnresolvedPronoun | ReferentKind::UnlinkedExplicitName
        ) && !unresolved_referents.contains(&r.question)
        {
            unresolved_referents.push(r.question);
        }
    }
    let unresolved_referent = g.referents_truncated || !unresolved_referents.is_empty();
    Some(GoalContract {
        query,
        premise_prefix,
        target_phrase,
        referents,
        query_referents,
        unresolved_referents,
        unresolved_referent,
        kinds,
        semantic_verified: false,
    })
}

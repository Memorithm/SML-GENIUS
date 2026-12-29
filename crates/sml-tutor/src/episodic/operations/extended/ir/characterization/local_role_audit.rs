//! Reconcile local source-bound argument structure and the legacy frame lane.
//! A disagreement is an ambiguity to retain, not a reason to cast a vote.
use super::super::{Source, Span};
use super::relation_frames::{Direction, Frame, Frames, Kind, LocalBinding};
use crate::episodic::text::{tokenize, Token};
use serde::Serialize;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct DirectedRoles {
    pub from: Span,
    pub to: Span,
    pub predicate: Span,
    pub quantity: Span,
    pub item: Span,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Comparison {
    NoLegacyFrame,
    LegacyUnresolved,
    SameSourceRoles,
    ConflictingSourceRoles,
    UnresolvedLocal,
    InvalidLocal,
}
/// A surface cue, not a proven mathematical relation.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AmountScope {
    RelativeOrComparative,
    LiteralCandidate,
    Unresolved,
}
#[derive(Debug, Serialize)]
pub struct SurfaceScope {
    pub amount: AmountScope,
    /// Exact adjoining source span that may extend the object. No noun phrase
    /// completion is claimed; dependencies after it must still be examined.
    pub possible_item_extension: Option<Span>,
    pub relative_marker: Option<Span>,
}
#[derive(Debug, Serialize)]
pub struct Receipt {
    pub observation: usize,
    pub named_roles: bool,
    pub observed: Option<DirectedRoles>,
    pub opposite: Option<DirectedRoles>,
    pub comparison: Comparison,
    pub scope: SurfaceScope,
    pub semantic_verified: bool,
}
#[derive(Debug, Serialize)]
pub struct Audit {
    pub local_bindings: usize,
    pub named_bindings: usize,
    pub recovered_without_complete_legacy: usize,
    pub conflicts: usize,
    pub receipts: Vec<Receipt>,
    pub local_projection: super::sbg_adapter::Audit,
    pub admissible: bool,
}
fn directed(
    q: &str,
    p: &str,
    [actor, peer, predicate, quantity, item]: [Span; 5],
    direction: Direction,
) -> Option<DirectedRoles> {
    if actor == peer {
        return None;
    }
    for s in [actor, peer, predicate, quantity, item] {
        s.text(q, p).ok()?;
    }
    let (from, to) = match direction {
        Direction::ActorToPeer => (actor, peer),
        Direction::PeerToActor => (peer, actor),
        Direction::Unordered => return None,
    };
    Some(DirectedRoles {
        from,
        to,
        predicate,
        quantity,
        item,
    })
}
fn legacy(q: &str, p: &str, f: &Frame) -> Option<DirectedRoles> {
    if f.kind != Kind::Transfer || f.unresolved_roles {
        return None;
    }
    directed(
        q,
        p,
        [f.actor?, f.peer?, f.predicate?, f.quantity, f.item?],
        f.direction,
    )
}
fn local(q: &str, p: &str, b: &LocalBinding) -> Option<DirectedRoles> {
    directed(
        q,
        p,
        [b.actor, b.peer, b.predicate, b.quantity, b.item],
        b.direction,
    )
}
fn token_span(t: &Token) -> Span {
    Span {
        source: Source::Passage,
        start: t.lo,
        end: t.hi,
    }
}
fn relative_marker(t: &Token) -> bool {
    matches!(
        t.lower.as_str(),
        "more"
            | "less"
            | "fewer"
            | "than"
            | "times"
            | "twice"
            | "thrice"
            | "as"
            | "half"
            | "double"
            | "triple"
            | "plus"
            | "moins"
            | "fois"
            | "que"
            | "moitié"
    )
}
fn surface_scope(b: &LocalBinding, p: &str, tokens: &[Token]) -> SurfaceScope {
    let mut out = SurfaceScope {
        amount: AmountScope::Unresolved,
        possible_item_extension: None,
        relative_marker: None,
    };
    if b.item.source != Source::Passage || b.quantity.source != Source::Passage {
        return out;
    }
    let Some(n) = tokens.iter().position(|t| token_span(t) == b.quantity) else {
        return out;
    };
    let Some(i) = tokens.iter().position(|t| token_span(t) == b.item) else {
        return out;
    };
    if n.checked_add(1) != Some(i) {
        return out;
    }
    out.amount = AmountScope::LiteralCandidate;
    let mut last = b.item.end;
    for t in tokens[n..].iter().take(6) {
        let span = token_span(t);
        if span != b.quantity && span != b.item {
            // Stop at punctuation or a different entity/argument. Preserve a
            // possible compound span rather than inventing a noun phrase.
            if t.lo < last
                || !p
                    .get(last..t.lo)
                    .is_some_and(|s| s.chars().all(char::is_whitespace))
                || span == b.peer
                || span == b.actor
                || matches!(
                    t.lower.as_str(),
                    "to" | "from"
                        | "à"
                        | "and"
                        | "or"
                        | "et"
                        | "ou"
                        | "then"
                        | "puis"
                        | "now"
                        | "today"
                        | "yesterday"
                        | "tomorrow"
                        | "chaque"
                        | "each"
                        | "per"
                        | "par"
                )
            {
                break;
            }
            if !t.lower.chars().all(char::is_alphabetic) {
                break;
            }
        }
        if relative_marker(t) {
            out.amount = AmountScope::RelativeOrComparative;
            out.relative_marker = Some(span);
            break;
        }
        if span != b.quantity && span != b.item {
            out.possible_item_extension = Some(Span {
                source: Source::Passage,
                start: b.item.start,
                end: t.hi,
            });
            last = t.hi;
        }
    }
    out
}
fn frame(b: &LocalBinding, direction: Direction) -> Frame {
    Frame {
        observation: b.observation,
        kind: Kind::Transfer,
        direction,
        lexical_preference: direction == b.direction,
        quantity: b.quantity,
        predicate: Some(b.predicate),
        actor: Some(b.actor),
        peer: Some(b.peer),
        item: Some(b.item),
        connector: None,
        unresolved_roles: !b.named_roles,
        semantic_verified: false,
    }
}
pub(super) fn audit(q: &str, p: &str, input: &Frames) -> Audit {
    let tokens = tokenize(p);
    let mut receipts = Vec::new();
    let mut candidates = Vec::new();
    let mut named_bindings = 0;
    let mut recovered_without_complete_legacy = 0;
    let mut conflicts = 0;
    for b in &input.local_bindings {
        let observed = local(q, p, b);
        let opposite = observed.map(|o| DirectedRoles {
            from: o.to,
            to: o.from,
            ..o
        });
        let relation = input
            .frames
            .iter()
            .filter(|f| f.observation == b.observation && f.kind == Kind::Transfer);
        let any_legacy = relation.clone().next().is_some();
        let complete_legacy: Vec<_> = relation.filter_map(|f| legacy(q, p, f)).collect();
        let comparison = match observed {
            None => Comparison::InvalidLocal,
            Some(_) if !b.named_roles => Comparison::UnresolvedLocal,
            Some(o) => {
                named_bindings += 1;
                // The local parser does not expose a connector span, so this
                // compares precisely the five common source-bound fields.
                // Neither candidate is asserted correct from this agreement.
                if complete_legacy.contains(&o) {
                    Comparison::SameSourceRoles
                } else if !complete_legacy.is_empty() {
                    conflicts += 1;
                    Comparison::ConflictingSourceRoles
                } else {
                    recovered_without_complete_legacy += 1;
                    if any_legacy {
                        Comparison::LegacyUnresolved
                    } else {
                        Comparison::NoLegacyFrame
                    }
                }
            }
        };
        if observed.is_some() && b.named_roles {
            let other = match b.direction {
                Direction::ActorToPeer => Direction::PeerToActor,
                Direction::PeerToActor => Direction::ActorToPeer,
                Direction::Unordered => continue,
            };
            // Both hypotheses survive independently; this is never admission.
            candidates.push(frame(b, b.direction));
            candidates.push(frame(b, other));
        }
        receipts.push(Receipt {
            observation: b.observation,
            named_roles: b.named_roles,
            observed,
            opposite,
            comparison,
            scope: surface_scope(b, p, &tokens),
            semantic_verified: false,
        });
    }
    let local_projection =
        super::sbg_adapter::audit(q, p, &candidates, input.coverage.budget_exhausted);
    Audit {
        local_bindings: input.local_bindings.len(),
        named_bindings,
        recovered_without_complete_legacy,
        conflicts,
        receipts,
        local_projection,
        admissible: false,
    }
}

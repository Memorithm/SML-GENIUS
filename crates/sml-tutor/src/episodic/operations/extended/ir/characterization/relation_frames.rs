//! Explicit, bounded relation proposals. Lexical evidence is not semantic
//! entailment: roles, co-reference and chronology remain defeasible.
use super::super::{Source, Span};
use super::grounded_problem::ScalarInventory;
use crate::episodic::text::{tokenize, Token};
use serde::Serialize;
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Transfer,
    Snapshot,
    Comparison,
    Rate,
    Ratio,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    ActorToPeer,
    PeerToActor,
    Unordered,
}
#[derive(Debug, Serialize)]
pub struct Frame {
    pub observation: usize,
    pub kind: Kind,
    pub direction: Direction,
    pub lexical_preference: bool,
    pub quantity: Span,
    pub predicate: Option<Span>,
    pub actor: Option<Span>,
    pub peer: Option<Span>,
    pub item: Option<Span>,
    pub connector: Option<Span>,
    pub unresolved_roles: bool,
    pub semantic_verified: bool,
}
#[derive(Debug, Serialize)]
pub struct Coverage {
    pub observations: usize,
    pub reconstructed: usize,
    pub observations_with_frames: usize,
    pub transfer_role_pairs: usize,
    pub unresolved_roles: usize,
    pub unparsed: usize,
    pub frame_candidates: usize,
    pub budget_exhausted: bool,
}
/// Strictly local surface attachments, kept apart from the legacy sentence-level roles.
/// A pronoun is a span, not a resolved entity; polarity is still defeasible.
#[derive(Debug, Serialize)]
pub struct LocalBinding {
    pub observation: usize,
    pub actor: Span,
    pub predicate: Span,
    pub peer: Span,
    pub quantity: Span,
    pub item: Span,
    pub direction: Direction,
    pub named_roles: bool,
    pub semantic_verified: bool,
}
#[derive(Debug, Serialize)]
pub struct Frames {
    pub coverage: Coverage,
    pub frames: Vec<Frame>,
    pub local_bindings: Vec<LocalBinding>,
}
fn raw<'a>(s: Span, q: &'a str, p: &'a str) -> Option<&'a str> {
    let text = match s.source {
        Source::Question => q,
        Source::Passage => p,
    };
    text.get(s.start..s.end)
}
fn polarity(word: &str) -> Option<Direction> {
    match word {
        "give" | "gives" | "gave" | "donne" | "donnent" | "donné" | "sent" | "sends" | "send"
        | "donated" => Some(Direction::ActorToPeer),
        "receive" | "receives" | "received" | "reçoit" | "recu" | "reçu" | "gets" | "got" => {
            Some(Direction::PeerToActor)
        }
        _ => None,
    }
}
pub(super) fn looks_named(word: &str) -> bool {
    let lower = word.to_lowercase();
    word.chars().next().is_some_and(char::is_uppercase)
        && !matches!(
            lower.as_str(),
            "on" | "then"
                | "if"
                | "the"
                | "a"
                | "an"
                | "he"
                | "she"
                | "they"
                | "his"
                | "her"
                | "it"
                | "i"
                | "we"
                | "after"
                | "before"
                | "next"
                | "monday"
                | "tuesday"
                | "wednesday"
                | "thursday"
                | "friday"
                | "saturday"
                | "sunday"
                | "il"
                | "elle"
                | "ils"
                | "elles"
                | "puis"
                | "quand"
                | "ensuite"
        )
}
fn span(t: &Token) -> Span {
    Span {
        source: Source::Passage,
        start: t.lo,
        end: t.hi,
    }
}
fn local_role(t: &Token, p: &str) -> bool {
    looks_named(&p[t.lo..t.hi])
        || matches!(
            t.lower.as_str(),
            "he" | "she" | "him" | "her" | "they" | "them" | "il" | "elle" | "lui"
        )
}
fn adjacent(a: &Token, b: &Token, p: &str) -> bool {
    p[a.hi..b.lo].chars().all(char::is_whitespace)
}
/// Two unambiguous surface layouts only: A gave B 5 apples; A gave 5 apples to B.
/// The result is a candidate including original byte spans; no co-reference or correctness claim.
fn local_binding(
    i: usize,
    p: &str,
    tokens: &[Token],
    source: &ScalarInventory,
) -> Option<LocalBinding> {
    let c = &source.candidates[i];
    let o = &c.observation;
    if c.candidate.is_none() || o.ratio || o.percent || o.number.source != Source::Passage {
        return None;
    }
    let item = o.item?;
    if item.source != Source::Passage {
        return None;
    }
    let n = tokens.iter().position(|t| span(t) == o.number)?;
    let it = tokens.get(n + 1)?;
    if span(it) != item || !adjacent(&tokens[n], it, p) {
        return None;
    }
    let (a, v, b) =
        if n >= 3 && local_role(&tokens[n - 1], p) && polarity(&tokens[n - 2].lower).is_some() {
            (&tokens[n - 3], &tokens[n - 2], &tokens[n - 1])
        } else if n >= 2 && polarity(&tokens[n - 1].lower).is_some() {
            let conn = tokens.get(n + 2)?;
            let peer = tokens.get(n + 3)?;
            // Receiver and giver markers must agree with the explicit verb direction.
            let d = polarity(&tokens[n - 1].lower)?;
            let compatible = matches!(
                (d, conn.lower.as_str()),
                (Direction::ActorToPeer, "to" | "à") | (Direction::PeerToActor, "from" | "de")
            );
            if !compatible || !adjacent(it, conn, p) || !adjacent(conn, peer, p) {
                return None;
            }
            (&tokens[n - 2], &tokens[n - 1], peer)
        } else {
            return None;
        };
    if !local_role(a, p) || !local_role(b, p) || a.lower == b.lower || !adjacent(a, v, p) {
        return None;
    }
    // Do not join spans across punctuation or pass through an unobserved adverb.
    if b.hi < o.number.start {
        if !adjacent(v, b, p) || !adjacent(b, &tokens[n], p) {
            return None;
        }
    } else if !adjacent(v, &tokens[n], p) {
        return None;
    }
    Some(LocalBinding {
        observation: i,
        actor: span(a),
        predicate: span(v),
        peer: span(b),
        quantity: o.number,
        item,
        direction: polarity(&v.lower)?,
        named_roles: looks_named(&p[a.lo..a.hi]) && looks_named(&p[b.lo..b.hi]),
        semantic_verified: false,
    })
}
pub fn suggest(q: &str, p: &str, source: &ScalarInventory) -> Frames {
    let mut coverage = Coverage {
        observations: source.candidates.len(),
        reconstructed: source
            .candidates
            .iter()
            .filter(|x| x.candidate.is_some())
            .count(),
        observations_with_frames: 0,
        transfer_role_pairs: 0,
        unresolved_roles: 0,
        unparsed: source.unparsed.len(),
        frame_candidates: 0,
        budget_exhausted: false,
    };
    let mut frames = vec![];
    for (i, c) in source.candidates.iter().enumerate() {
        let o = &c.observation;
        if o.number.source != Source::Passage {
            continue;
        }
        let pred = o
            .predicate
            .and_then(|s| raw(s, q, p))
            .map(str::to_lowercase);
        let connector = o
            .connector
            .and_then(|s| raw(s, q, p))
            .map(str::to_lowercase);
        let mut alternatives = vec![];
        if let Some(direction) = pred.as_deref().and_then(polarity) {
            let other = if direction == Direction::ActorToPeer {
                Direction::PeerToActor
            } else {
                Direction::ActorToPeer
            };
            alternatives.push((Kind::Transfer, direction, true));
            alternatives.push((Kind::Transfer, other, false));
        }
        if pred
            .as_deref()
            .is_some_and(|x| matches!(x, "has" | "had" | "have" | "possède" | "avait"))
        {
            alternatives.push((Kind::Snapshot, Direction::Unordered, true));
        }
        if connector.as_deref() == Some("than") || pred.as_deref() == Some("than") {
            alternatives.push((Kind::Comparison, Direction::Unordered, true));
        }
        if o.ratio || o.percent {
            alternatives.push((Kind::Ratio, Direction::Unordered, true));
        }
        if connector
            .as_deref()
            .is_some_and(|x| matches!(x, "per" | "par" | "each" | "chaque"))
        {
            alternatives.push((Kind::Rate, Direction::Unordered, true));
        }
        if alternatives.is_empty() {
            continue;
        }
        if frames.len() + alternatives.len() > 512 {
            coverage.budget_exhausted = true;
            break;
        }
        coverage.observations_with_frames += 1;
        let roles = o
            .subject
            .zip(o.counterparty)
            .filter(|(a, b)| a != b && a.source == Source::Passage && b.source == Source::Passage)
            .filter(|(a, b)| {
                raw(*a, q, p).is_some_and(looks_named) && raw(*b, q, p).is_some_and(looks_named)
            });
        let transfer = alternatives.iter().any(|(k, _, _)| *k == Kind::Transfer);
        if transfer {
            if roles.is_some() {
                coverage.transfer_role_pairs += 1
            } else {
                coverage.unresolved_roles += 1
            }
        }
        for (kind, direction, lexical_preference) in alternatives {
            frames.push(Frame {
                observation: i,
                kind,
                direction,
                lexical_preference,
                quantity: o.number,
                predicate: o.predicate,
                actor: o.subject,
                peer: o.counterparty,
                item: o.item,
                connector: o.connector,
                unresolved_roles: kind == Kind::Transfer && roles.is_none(),
                semantic_verified: false,
            })
        }
    }
    coverage.frame_candidates = frames.len();
    let tokens = tokenize(p);
    let local_bindings = (0..source.candidates.len())
        .filter_map(|i| local_binding(i, p, &tokens, source))
        .collect();
    Frames {
        coverage,
        frames,
        local_bindings,
    }
}

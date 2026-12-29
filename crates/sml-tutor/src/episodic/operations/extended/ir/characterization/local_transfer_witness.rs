//! Conservative, independent local transfer syntax. Participant mentions
//! are retained exactly and are not assumed to be resolved entity IDs.
//! No implicit stock, amount, item or recipient is invented.
use super::{name_prefix, object, quantity, words, MAX_CLAUSES, MAX_TEXT, W};
use serde::Serialize;
use sml_core::tutor::hash::Digest;

type Span = [usize; 2];
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MentionKind {
    NamedSurface,
    UnresolvedReference,
}
#[derive(Clone, Debug, Serialize)]
pub struct Mention {
    pub evidence: Span,
    pub kind: MentionKind,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Outgoing,
    Incoming,
}
#[derive(Debug, Serialize)]
pub struct LocalTransfer {
    pub clause: Span,
    pub predicate: Span,
    pub direction: Direction,
    pub giver: Option<Mention>,
    pub receiver: Option<Mention>,
    pub quantity: Span,
    pub value: String,
    pub item: Option<Span>,
    pub connector: Option<Span>,
    pub modifier: Option<Span>,
    pub context: Vec<Span>,
    pub unresolved_attachment: bool,
    pub requires_context_review: bool,
    pub admissible: bool,
}
#[derive(Debug, Serialize)]
pub struct Report {
    pub source_sha256: String,
    pub transfers: Vec<LocalTransfer>,
    pub unread: Vec<Span>,
    pub budget_exhausted: bool,
    pub admissible: bool,
}
fn pronoun(s: &str) -> bool {
    matches!(
        s,
        "He" | "he"
            | "She"
            | "she"
            | "They"
            | "they"
            | "We"
            | "we"
            | "I"
            | "me"
            | "him"
            | "her"
            | "them"
            | "us"
            | "you"
            | "You"
    )
}
fn possessive(s: &str) -> bool {
    matches!(
        s,
        "His"
            | "his"
            | "Her"
            | "her"
            | "Their"
            | "their"
            | "My"
            | "my"
            | "Our"
            | "our"
            | "Your"
            | "your"
    )
}
fn nominal(t: &[W<'_>]) -> Option<Span> {
    if t.iter().any(|w| {
        matches!(
            w.s,
            "per"
                | "for"
                | "that"
                | "which"
                | "who"
                | "with"
                | "without"
                | "because"
                | "dozen"
                | "hundred"
                | "thousand"
                | "each"
                | "old"
                | "left"
                | "another"
        )
    }) {
        return None;
    }
    object(t)
}
fn mention(t: &[W<'_>]) -> Option<Mention> {
    let a = t.first()?;
    if t.len() == 1 && pronoun(a.s) {
        return Some(Mention {
            evidence: a.span,
            kind: MentionKind::UnresolvedReference,
        });
    }
    if possessive(a.s) || matches!(a.s, "The" | "the") {
        let n = nominal(t.get(1..)?)?;
        return Some(Mention {
            evidence: [a.span[0], n[1]],
            kind: MentionKind::UnresolvedReference,
        });
    }
    let (span, consumed) = name_prefix(t)?;
    (consumed == t.len()).then_some(Mention {
        evidence: span,
        kind: MentionKind::NamedSurface,
    })
}
fn boundary(w: &W<'_>) -> bool {
    matches!(
        w.s,
        "at" | "in" | "on" | "as" | "for" | "after" | "before" | "when"
    )
}
fn parse(t: &[W<'_>], clause: Span) -> Option<LocalTransfer> {
    let mut context = vec![];
    let mut start = 0;
    if matches!(t.first()?.s, "Then" | "then") {
        context.push(t[0].span);
        start = 1;
    }
    if matches!(t.get(start)?.s, "On" | "In" | "on" | "in") {
        let time = t.get(start + 1)?;
        if !matches!(
            time.s,
            "Monday"
                | "Tuesday"
                | "Wednesday"
                | "Thursday"
                | "Friday"
                | "Saturday"
                | "Sunday"
                | "January"
                | "February"
                | "March"
                | "April"
                | "May"
                | "June"
                | "July"
                | "August"
                | "September"
                | "October"
                | "November"
                | "December"
        ) {
            return None;
        }
        context.push([t[start].span[0], time.span[1]]);
        start += 2;
    }
    let pos = t.iter().enumerate().skip(start + 1).find_map(|(i, w)| {
        matches!(
            w.s,
            "gave" | "gives" | "sent" | "sends" | "donated" | "donates" | "received" | "receives"
        )
        .then_some(i)
    })?;
    let actor = mention(t.get(start..pos)?)?;
    let incoming = matches!(t[pos].s, "received" | "receives");
    let mut i = pos + 1;
    let mut modifier = None;
    if !incoming && t.get(i)?.s == "away" {
        modifier = Some(t[i].span);
        i += 1;
    }
    // A count is explicit. Never treat fractional/delta cues as an ordinary
    // stock; "more" is retained rather than stripped.
    let index = t
        .iter()
        .enumerate()
        .skip(i)
        .find_map(|(j, w)| quantity(*w).is_some().then_some(j))?;
    let mut prefix = t.get(i..index)?;
    // "her another 70 cents" is peer "her" plus incremental cue
    // "another", not a compound person reference.
    let another = prefix.last().filter(|w| w.s == "another").map(|w| w.span);
    if another.is_some() {
        prefix = &prefix[..prefix.len() - 1];
    }
    let indirect = if prefix.is_empty() {
        None
    } else {
        if incoming || modifier.is_some() {
            return None;
        }
        Some(mention(prefix)?)
    };
    if let Some(span) = another {
        if modifier.is_some() {
            return None;
        }
        modifier = Some(span);
    }
    let n = quantity(t[index])?;
    let (a, d) = n.rational_pair();
    if a < 0 || d != 1 {
        return None;
    }
    let mut q_end = index + 1;
    let (value, quantity_span) = if t.get(q_end).is_some_and(|w| w.s == "dozen") {
        q_end += 1;
        (a.checked_mul(12)?, [t[index].span[0], t[q_end - 1].span[1]])
    } else {
        (a, t[index].span)
    };
    if t.get(q_end).is_some_and(|w| w.s == "more") {
        if modifier.is_some() {
            return None;
        }
        modifier = Some(t[q_end].span);
        q_end += 1;
    }
    let tail = t.get(q_end..)?;
    let expected = if incoming { "from" } else { "to" };
    let split = tail.iter().position(|w| w.s == expected);
    let mut connector = None;
    let (item, peer) = if let Some(j) = split {
        if indirect.is_some() {
            return None;
        }
        connector = Some(tail[j].span);
        let item = if j == 0 {
            None
        } else {
            Some(nominal(&tail[..j])?)
        };
        let rest = &tail[j + 1..];
        let k = rest.iter().position(boundary).unwrap_or(rest.len());
        let peer = mention(rest.get(..k)?)?;
        if k < rest.len() {
            context.push([rest[k].span[0], rest.last()?.span[1]]);
        }
        (item, Some(peer))
    } else {
        let k = tail.iter().position(boundary).unwrap_or(tail.len());
        let item = if k == 0 {
            None
        } else {
            Some(nominal(&tail[..k])?)
        };
        if k < tail.len() {
            context.push([tail[k].span[0], tail.last()?.span[1]]);
        }
        (item, indirect)
    };
    if item.is_none() && peer.is_none() {
        return None;
    }
    if peer.as_ref().is_some_and(|p| p.evidence == actor.evidence) {
        return None;
    }
    let (giver, receiver, direction) = if incoming {
        (peer, Some(actor), Direction::Incoming)
    } else {
        (Some(actor), peer, Direction::Outgoing)
    };
    let unresolved_attachment = !context.is_empty()
        || item.is_none()
        || giver.is_none()
        || receiver.is_none()
        || giver
            .as_ref()
            .is_some_and(|m| m.kind == MentionKind::UnresolvedReference)
        || receiver
            .as_ref()
            .is_some_and(|m| m.kind == MentionKind::UnresolvedReference);
    Some(LocalTransfer {
        clause,
        predicate: t[pos].span,
        direction,
        giver,
        receiver,
        quantity: quantity_span,
        value: value.to_string(),
        item,
        connector,
        modifier,
        context,
        unresolved_attachment,
        requires_context_review: true,
        admissible: false,
    })
}
pub fn inspect(source: &str) -> Report {
    let mut r = Report {
        source_sha256: Digest::of(source.as_bytes()).to_hex(),
        transfers: vec![],
        unread: vec![],
        budget_exhausted: false,
        admissible: false,
    };
    if source.len() > MAX_TEXT {
        r.budget_exhausted = true;
        return r;
    }
    let mut start = 0;
    for (i, c) in source.char_indices() {
        let end = i + c.len_utf8();
        if c != '.'
            || source[end..]
                .chars()
                .next()
                .is_some_and(|x| !x.is_whitespace())
        {
            continue;
        }
        if r.transfers.len() + r.unread.len() >= MAX_CLAUSES {
            r.budget_exhausted = true;
            return r;
        }
        let s = &source[start..end];
        let base = start + s.len() - s.trim_start().len();
        let body = s.trim().strip_suffix('.').unwrap_or("");
        let span = [base, end];
        match words(body, base).and_then(|t| parse(&t, span)) {
            Some(f) => r.transfers.push(f),
            None => r.unread.push(span),
        }
        start = end;
    }
    if !source[start..].trim().is_empty() {
        if r.transfers.len() + r.unread.len() >= MAX_CLAUSES {
            r.budget_exhausted = true;
        } else {
            r.unread.push([start, source.len()]);
        }
    }
    r
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn incomplete_mentions_stay_unresolved() {
        let p="She gave 3 to her sister. His father gave him 13 biscuits as a gift. On Sunday she received 10 more bones.";
        let r = inspect(p);
        assert_eq!(r.transfers.len(), 3);
        let raw = |s: Span| &p[s[0]..s[1]];
        let a = &r.transfers[0];
        assert_eq!(raw(a.giver.as_ref().unwrap().evidence), "She");
        assert_eq!(raw(a.receiver.as_ref().unwrap().evidence), "her sister");
        assert!(a.item.is_none());
        let b = &r.transfers[1];
        assert_eq!(raw(b.giver.as_ref().unwrap().evidence), "His father");
        assert_eq!(raw(b.receiver.as_ref().unwrap().evidence), "him");
        assert_eq!(raw(b.item.unwrap()), "biscuits");
        assert_eq!(raw(b.context[0]), "as a gift");
        let c = &r.transfers[2];
        assert!(c.giver.is_none());
        assert_eq!(raw(c.receiver.as_ref().unwrap().evidence), "she");
        assert_eq!(raw(c.modifier.unwrap()), "more");
        assert!(r
            .transfers
            .iter()
            .all(|f| f.unresolved_attachment && !f.admissible));
    }
    #[test]
    fn incremental_quantity_is_not_a_recipient() {
        let p = "Her uncle gave her another 70 cents.";
        let r = inspect(p);
        assert_eq!(r.transfers.len(), 1);
        let f = &r.transfers[0];
        let raw = |s: Span| &p[s[0]..s[1]];
        assert_eq!(raw(f.receiver.as_ref().unwrap().evidence), "her");
        assert_eq!(raw(f.modifier.unwrap()), "another");
        assert_eq!(raw(f.quantity), "70");
        assert!(f.requires_context_review && !f.admissible);
    }
    #[test]
    fn inverse_surface_is_same_directioned_relation() {
        let p = "Ada gave 3 rings to Bea. Bea received 3 rings from Ada. Bea gave 3 rings to Ada.";
        let r = inspect(p);
        assert_eq!(r.transfers.len(), 3);
        let raw = |s: Span| &p[s[0]..s[1]];
        let g = |i: usize| raw(r.transfers[i].giver.as_ref().unwrap().evidence);
        let b = |i: usize| raw(r.transfers[i].receiver.as_ref().unwrap().evidence);
        assert_eq!((g(0), b(0)), (g(1), b(1)));
        assert_ne!((g(0), b(0)), (g(2), b(2)));
    }
    #[test]
    fn modality_and_nonlocal_arithmetic_are_not_facts() {
        for p in [
            "Ada wants to give 3 rings to Bea.",
            "Ada gave a fourth of her 16 bracelets.",
            "Ada gave 2 rings and 3 balls to Bea.",
            "Ada gave no rings to Bea.",
            "Ada gave 3 times as many rings to Bea.",
        ] {
            assert!(inspect(p).transfers.is_empty(), "{p}");
        }
    }
}

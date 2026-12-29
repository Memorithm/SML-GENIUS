//! Independent local count-reading proposals for Tutor supervision.
//! The whole clause and byte-exact anchors are retained. The restricted
//! grammar establishes a syntactic interpretation, not a document proof.
//! Unread clauses are unknown, never negative examples.
use super::{name_prefix, object, quantity, words, MAX_CLAUSES, MAX_TEXT, W};
use crate::episodic::operations::extended::ir::characterization::learned_fact_frame::FactFrame;
use serde::Serialize;
use sml_core::tutor::hash::Digest;

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    NamedPossession,
    ExistentialCount,
}
#[derive(Clone, Debug, Serialize)]
pub struct LocalFact {
    pub clause: [usize; 2],
    pub frame: FactFrame,
    pub kind: Kind,
    pub value: String,
    pub scope: &'static str,
    pub requires_context_review: bool,
    pub admissible: bool,
}
#[derive(Debug, Serialize)]
pub struct Report {
    pub source_sha256: String,
    pub facts: Vec<LocalFact>,
    pub unread: Vec<[usize; 2]>,
    pub budget_exhausted: bool,
    pub admissible: bool,
}

fn local(t: &[W<'_>], clause: [usize; 2]) -> Option<LocalFact> {
    let (actor, pos, kind) = if matches!(t.first()?.s, "There" | "there") {
        if t.get(1)?.s != "are" {
            return None;
        }
        (None, 1, Kind::ExistentialCount)
    } else {
        let (a, n) = name_prefix(t)?;
        // Do not infer identity or roles for aggregate or pronominal subjects.
        if !matches!(t.get(n)?.s, "has" | "had" | "owns") {
            return None;
        }
        (Some(a), n, Kind::NamedPossession)
    };
    let predicate = t.get(pos)?.span;
    let number = *t.get(pos + 1)?;
    let value = quantity(number)?;
    let (n, d) = value.rational_pair();
    if n < 0 || d != 1 {
        return None;
    }
    // Keep an explicit multiplicative quantity intact. The source span
    // includes the multiplier, and overflow is a refusal, not truncation.
    let (n, quantity_span, tail) = if t.get(pos + 2).is_some_and(|w| w.s == "dozen") {
        (
            n.checked_mul(12)?,
            [number.span[0], t.get(pos + 2)?.span[1]],
            t.get(pos + 3..)?,
        )
    } else {
        (n, number.span, t.get(pos + 2..)?)
    };
    // Reject common adjectival/time/measurement constructions. Unknown
    // lexical categories cannot be declared certified by this fragment.
    if tail.iter().any(|w| {
        matches!(
            w.s,
            "old"
                | "young"
                | "long"
                | "wide"
                | "high"
                | "tall"
                | "late"
                | "early"
                | "left"
                | "away"
                | "apart"
                | "back"
                | "enough"
                | "remaining"
                | "per"
                | "for"
                | "that"
                | "which"
                | "who"
                | "with"
                | "without"
                | "because"
                | "hundred"
                | "thousand"
                | "million"
                | "billion"
                | "dozen"
        )
    }) {
        return None;
    }
    let item = object(tail)?;
    Some(LocalFact {
        clause,
        frame: FactFrame {
            actor,
            predicate,
            quantity: quantity_span,
            item: Some(item),
        },
        kind,
        value: n.to_string(),
        scope: "local_assertion_candidate",
        requires_context_review: true,
        admissible: false,
    })
}

pub fn inspect(source: &str) -> Report {
    let mut r = Report {
        source_sha256: Digest::of(source.as_bytes()).to_hex(),
        facts: vec![],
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
        if r.facts.len() + r.unread.len() >= MAX_CLAUSES {
            r.budget_exhausted = true;
            return r;
        }
        let s = &source[start..end];
        let base = start + s.len() - s.trim_start().len();
        let body = s.trim().strip_suffix('.').unwrap_or("");
        let clause = [base, end];
        match words(body, base).and_then(|t| local(&t, clause)) {
            Some(f) => r.facts.push(f),
            None => r.unread.push(clause),
        }
        start = end;
    }
    if !source[start..].trim().is_empty() {
        if r.facts.len() + r.unread.len() >= MAX_CLAUSES {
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
    fn exact_spans_and_unknown_clauses() {
        let p = "Ada had 5 miniature cars. There are 12 rings. She gave 2 to Bea. There are five red beads.";
        let r = inspect(p);
        assert_eq!(r.facts.len(), 3);
        assert_eq!(r.unread.len(), 1);
        assert!(!r.admissible);
        let f = &r.facts[0];
        let raw = |s: [usize; 2]| &p[s[0]..s[1]];
        assert_eq!(raw(f.frame.actor.unwrap()), "Ada");
        assert_eq!(raw(f.frame.predicate), "had");
        assert_eq!(raw(f.frame.quantity), "5");
        assert_eq!(raw(f.frame.item.unwrap()), "miniature cars");
        assert_eq!(r.facts[1].frame.actor, None);
        assert_eq!(r.facts[2].value, "5");
        assert!(r
            .facts
            .iter()
            .all(|f| f.requires_context_review && !f.admissible));
        assert_eq!(raw(r.unread[0]), "She gave 2 to Bea.");
    }
    #[test]
    fn cannot_drop_scope_or_reverse_roles() {
        for p in [
            "Ada and Bea had 5 rings.",
            "Ada had 5 more rings.",
            "Ada had 5 years old.",
            "Ada had 5 rings in a box.",
            "Ada had 5 rings and shared them.",
            "Ada had 5 rings",
            "There are 5 rings left.",
            "Ada had 5/2 rings.",
            "Ada gave 5 rings.",
            "There are 100 spots per level.",
            "There are 540 pairs that are blue.",
            "Mark has 3 tanks for pregnant fish.",
            "Ada has 5 hundred rings.",
        ] {
            let r = inspect(p);
            assert!(r.facts.is_empty(), "{p}");
            assert_eq!(r.unread.len(), 1);
        }
    }
    #[test]
    fn exact_multiplier_is_not_an_object() {
        let p = "Ada has 3 dozen rings.";
        let r = inspect(p);
        assert_eq!(r.facts.len(), 1);
        let f = &r.facts[0];
        let q = f.frame.quantity;
        let item = f.frame.item.unwrap();
        assert_eq!(&p[q[0]..q[1]], "3 dozen");
        assert_eq!(&p[item[0]..item[1]], "rings");
        assert_eq!(f.value, "36");
    }
    #[test]
    fn oversized_input_is_not_negative() {
        let r = inspect(&"x".repeat(MAX_TEXT + 1));
        assert!(r.budget_exhausted && r.facts.is_empty() && r.unread.is_empty());
    }
}

//! Reject unbound counts, intervals and contradictory inventories before
//! any template or learned integer decision can reinterpret their fragments.
use super::{number::N, scan::Hit, text, units::Unit};
use crate::episodic::calendar;
use std::collections::BTreeSet;

pub(super) fn elapsed_days(q: &str, p: &str) -> Option<N> {
    if !q
        .split(|c: char| !c.is_alphabetic())
        .any(|x| matches!(x, "day" | "days" | "jour" | "jours"))
    {
        return None;
    }
    let mut dates = Vec::new();
    for token in p.split_whitespace() {
        let s = token.trim_matches(|c: char| !c.is_ascii_digit());
        if s.is_empty() {
            continue;
        }
        if s.len() != 10 || !s.is_ascii() {
            return None;
        }
        dates.push(calendar::header(s)?);
    }
    let [a, b] = dates.as_slice() else {
        return None;
    };
    if a > b {
        return None;
    }
    Some(N::int(i64::from(b - a)))
}
pub(super) fn supported(
    q: &[text::Token],
    p: &str,
    hits: &[Hit],
    spans: &[(usize, usize)],
) -> bool {
    let t = text::tokenize(p);
    let has = |words: &[&str]| t.iter().any(|w| words.contains(&w.lower.as_str()));
    if q.is_empty()
        || has(&[
            "either",
            "or",
            "ou",
            "approximately",
            "environ",
            "maybe",
            "possibly",
            "perhaps",
            "not",
            "pas",
            "never",
            "several",
            "plusieurs",
            "unknown",
            "inconnu",
        ])
    {
        return false;
    }
    let split = has(&[
        "share",
        "shares",
        "divided",
        "shared",
        "split",
        "partage",
        "partagé",
        "répartit",
        "répartis",
    ]);
    if !split && has(&["between", "entre"]) {
        return false;
    }
    let digit = |w: &text::Token| w.lower.starts_with(|c: char| c.is_ascii_digit());
    if t.windows(3)
        .any(|s| digit(&s[0]) && s[1].lower == "to" && digit(&s[2]))
        && !has(&["from", "ratio"])
    {
        return false;
    }
    let mut distinct = BTreeSet::new();
    if spans
        .iter()
        .any(|&(lo, hi)| !distinct.insert(p[lo..hi].trim().to_lowercase()))
    {
        return false;
    }
    let words = q.iter().map(|w| w.lower.as_str()).collect::<Vec<_>>();
    if words.starts_with(&["how", "old"]) && !has(&["age", "aged", "old", "years"]) {
        return false;
    }
    let index = match words.as_slice() {
        ["how", "many", "more" | "fewer", _, ..] => 3,
        ["how", "many", _, ..] | ["combien", "de" | "d", _, ..] => 2,
        _ => return true,
    };
    let noun = &q[index];
    if Unit::from(&noun.lower).is_some()
        || matches!(
            noun.lower.as_str(),
            "are"
                | "were"
                | "will"
                | "does"
                | "did"
                | "of"
                | "can"
                | "in"
                | "remain"
                | "do"
                | "is"
                | "times"
                | "left"
                | "other"
                | "different"
                | "total"
                | "additional"
                | "trips"
                | "voyages"
                | "more"
                | "less"
                | "sont"
                | "reste"
                | "restent"
                | "fois"
                | "temps"
                | "trajets"
        )
    {
        return true;
    }
    let is_present = t
        .iter()
        .any(|w| w.lemma == noun.lemma || noun.lower.strip_suffix("es") == Some(w.lower.as_str()));
    if !is_present {
        return false;
    }
    if hits.len() == 1 && hits[0].unit.is_none() {
        let h = &hits[0];
        if !h
            .after
            .split_whitespace()
            .take(3)
            .any(|word| text::lemma(word) == noun.lemma)
        {
            return false;
        }
    }
    // A stated owner must occur in the source.
    !q.iter()
        .skip(1)
        .filter(|w| w.capital && !text::stop(&w.lower))
        .any(|w| !t.iter().any(|v| w.lower == v.lower))
}

//! Local source-bound rate relations, not complete document proofs.
//! The proposal scanner and raw-evidence verifier are separate. No numeric
//! answer is used. Unresolved subject/time references survive as unknown.
use serde::{Deserialize, Serialize};
use crate::episodic::operations::extended::ir::characterization::{
    grounded_problem::{GroundedScalar, ScalarSource},
    grounded_program::{GroundedProgram, Op, ProgramCertificate, ProgramNode},
    problem::Evidence,
};
use std::collections::BTreeSet;
type Span = [usize; 2];
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Layout {
    Postfix,
    Prefix,
    Slash,
}
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Frame {
    pub question: bool,
    layout: Layout,
    pub amount: Span,
    pub numerator: Span,
    pub marker: Span,
    pub denominator: Span,
    pub denominator_amount: Option<Span>,
    pub predicate: Option<Span>,
    pub source: Span,
}
#[derive(Debug, Serialize)]
pub struct Verified {
    pub frame: Frame,
    pub program: GroundedProgram,
    pub certificate: ProgramCertificate,
    pub rate: String,
    pub context: Span,
    pub contextual_quantity: bool,
    pub context_review_required: bool,
    pub admissible: bool,
}
#[derive(Debug, Serialize)]
pub struct Report {
    pub proposed: usize,
    pub verified: Vec<Verified>,
    pub refused: usize,
    pub budget_exhausted: bool,
    pub admissible: bool,
}
#[derive(Clone, Copy)]
struct Token<'a> {
    s: &'a str,
    span: Span,
    stop: bool,
}
fn raw(s: &str, r: Span) -> Option<&str> {
    s.get(r[0]..r[1]).filter(|x| !x.is_empty())
}
fn tokens(s: &str) -> Vec<Token<'_>> {
    let mut out = vec![];
    let mut pos = 0;
    for w in s.split_whitespace() {
        let Some(i) = s[pos..].find(w) else { break };
        let start = pos + i;
        pos = start + w.len();
        let trimmed =
            w.trim_matches(|c| matches!(c, '.' | ',' | ';' | ':' | '!' | '?' | '(' | ')' | '"'));
        if trimmed.is_empty() {
            continue;
        }
        let mut offset = w.find(trimmed).unwrap_or(0);
        let end = offset + trimmed.len();
        // A leading decimal separator adjacent to a digit is numeric source,
        // not sentence punctuation. Keep the whole occurrence in its span.
        if offset > 0
            && w.as_bytes()[offset - 1] == b'.'
            && trimmed.as_bytes().first().is_some_and(u8::is_ascii_digit)
        {
            offset -= 1;
        }
        let body = &w[offset..end];
        let a = start + offset;
        out.push(Token {
            s: body,
            span: [a, a + body.len()],
            stop: w.ends_with(['.', ',', ';', '!', '?', ':', ')']),
        });
    }
    out
}
fn number(s: &str) -> bool {
    let s = s.trim_start_matches('$');
    matches!(
        s,
        "one"
            | "two"
            | "three"
            | "four"
            | "five"
            | "six"
            | "seven"
            | "eight"
            | "nine"
            | "ten"
            | "eleven"
            | "twelve"
            | "thirteen"
            | "fourteen"
            | "fifteen"
            | "sixteen"
            | "seventeen"
            | "eighteen"
            | "nineteen"
            | "twenty"
    ) || (!s.is_empty()
        && s.len() <= 16
        && s.bytes().any(|b| b.is_ascii_digit())
        && s.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b',')))
}
fn noun(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 32
        && s.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
        && !matches!(
            s,
            "which"
                | "that"
                | "so"
                | "because"
                | "although"
                | "unless"
                | "where"
                | "therefore"
                | "however"
                | "including"
                | "excluding"
                | "who"
                | "whom"
                | "within"
                | "between"
                | "during"
                | "join"
                | "joins"
                | "turned"
                | "turns"
                | "will"
                | "would"
                | "could"
                | "should"
                | "can"
                | "may"
                | "must"
                | "long"
                | "high"
                | "wide"
                | "tall"
                | "deep"
                | "going"
                | "updating"
                | "weighing"
                | "away"
                | "up"
                | "down"
                | "back"
        )
        && !matches!(
            s,
            "a" | "an"
                | "the"
                | "each"
                | "every"
                | "per"
                | "for"
                | "of"
                | "as"
                | "at"
                | "on"
                | "in"
                | "from"
                | "to"
                | "with"
                | "without"
                | "and"
                | "or"
                | "but"
                | "then"
                | "when"
                | "while"
                | "if"
                | "after"
                | "before"
                | "is"
                | "are"
                | "was"
                | "were"
                | "has"
                | "have"
                | "had"
                | "gets"
                | "got"
                | "give"
                | "gives"
                | "gave"
                | "cost"
                | "costs"
                | "takes"
                | "take"
                | "needs"
                | "need"
                | "contains"
                | "holds"
                | "makes"
                | "sells"
                | "produces"
                | "uses"
                | "works"
                | "work"
                | "she"
                | "he"
                | "they"
                | "it"
                | "his"
                | "her"
                | "their"
                | "more"
                | "less"
                | "fewer"
                | "times"
                | "many"
                | "how"
                | "much"
                | "total"
                | "all"
                | "now"
                | "today"
                | "yesterday"
                | "new"
                | "same"
                | "than"
                | "one"
                | "two"
                | "three"
                | "four"
                | "five"
                | "six"
                | "seven"
                | "eight"
                | "nine"
                | "ten"
        )
}
fn predicate(s: &str) -> bool {
    matches!(
        s,
        "needs"
            | "need"
            | "holds"
            | "contains"
            | "costs"
            | "cost"
            | "was"
            | "is"
            | "takes"
            | "took"
            | "uses"
            | "makes"
            | "produces"
            | "yields"
            | "gives"
            | "gets"
            | "receives"
            | "requires"
    )
}
fn period(s: &str) -> bool {
    matches!(
        s,
        "hour" | "minute" | "second" | "day" | "week" | "month" | "year"
    )
}
fn distance_unit(s: &str) -> bool {
    matches!(
        s,
        "mile"
            | "miles"
            | "kilometer"
            | "kilometers"
            | "meter"
            | "meters"
            | "foot"
            | "feet"
            | "inch"
            | "inches"
            | "yard"
            | "yards"
    )
}
fn volume_unit(s: &str) -> bool {
    matches!(
        s,
        "gallon" | "gallons" | "liter" | "liters" | "milliliter" | "milliliters"
    )
}
fn measure_unit(s: &str) -> bool {
    distance_unit(s)
        || volume_unit(s)
        || period(s)
        || matches!(
            s,
            "seconds"
                | "minutes"
                | "hours"
                | "days"
                | "weeks"
                | "months"
                | "years"
                | "gram"
                | "grams"
                | "kilogram"
                | "kilograms"
                | "pound"
                | "pounds"
        )
}
fn quantity(t: Token<'_>) -> Option<(Span, Option<Span>)> {
    if !number(t.s) {
        return None;
    }
    if t.s.starts_with('$') {
        Some(([t.span[0] + 1, t.span[1]], Some([t.span[0], t.span[0] + 1])))
    } else {
        Some((t.span, None))
    }
}
fn contiguous(t: &[Token<'_>]) -> bool {
    !t.is_empty() && t[..t.len() - 1].iter().all(|t| !t.stop)
}
fn phrase(t: &[Token<'_>]) -> Option<Span> {
    if t.is_empty() || t.len() > 4 || !contiguous(t) {
        return None;
    }
    if !t
        .iter()
        .enumerate()
        .all(|(i, w)| noun(w.s) || (w.s == "of" && i > 0 && i + 1 < t.len()))
    {
        return None;
    }
    Some([t.first()?.span[0], t.last()?.span[1]])
}
fn tail_phrase(t: &[Token<'_>]) -> Option<(Span, usize)> {
    if t.first().is_some_and(|x| {
        matches!(
            x.s,
            "second"
                | "seconds"
                | "minute"
                | "minutes"
                | "hour"
                | "hours"
                | "day"
                | "days"
                | "week"
                | "weeks"
                | "month"
                | "months"
                | "year"
                | "years"
                | "morning"
                | "mornings"
                | "night"
                | "nights"
                | "afternoon"
                | "afternoons"
        )
    }) {
        return Some((t.first()?.span, 1));
    }
    let mut n = 0;
    while n < t.len() && n < 4 && noun(t[n].s) {
        n += 1;
        if t[n - 1].stop {
            break;
        }
    }
    if n == 0 || n == 4 && t.get(n).is_some_and(|x| noun(x.s)) {
        return None;
    }
    Some((phrase(&t[..n])?, n))
}
fn marker(s: &str) -> bool {
    matches!(s, "per" | "each" | "every" | "a" | "an")
}
fn proposals(text: &str, question: bool) -> BTreeSet<Frame> {
    let ts = tokens(text);
    let mut out = BTreeSet::new();
    for i in 0..ts.len() {
        if let Some((amount, currency)) = quantity(ts[i]) {
            if currency.is_none() && !ts[i].stop {
                if let Some(t) = ts.get(i + 1) {
                    if let Some((a, b)) = t.s.split_once('/') {
                        if measure_unit(a) && measure_unit(b) {
                            let middle = t.span[0] + a.len();
                            out.insert(Frame {
                                question,
                                layout: Layout::Slash,
                                amount,
                                numerator: [t.span[0], middle],
                                marker: [middle, middle + 1],
                                denominator: [middle + 1, t.span[1]],
                                denominator_amount: None,
                                predicate: None,
                                source: [ts[i].span[0], t.span[1]],
                            });
                        }
                    }
                }
            }
            for j in i + 1..ts.len().min(i + 6) {
                let begins_marker = marker(ts[j].s)
                    || match ts[j].s {
                        "to" => ts.get(j + 1).is_some_and(|x| x.s == "the"),
                        "for" => ts
                            .get(j + 1)
                            .is_some_and(|x| matches!(x.s, "each" | "every")),
                        _ => false,
                    };
                if !begins_marker {
                    continue;
                }
                let Some(numerator) = currency.or_else(|| phrase(&ts[i + 1..j])) else {
                    continue;
                };
                if currency.is_some() && j != i + 1 {
                    continue;
                }
                let k = if matches!(ts[j].s, "for" | "to") {
                    j + 1
                } else {
                    j
                };
                let mark = [ts[j].span[0], ts[k].span[1]];
                let mut at = k + 1;
                let da = ts
                    .get(at)
                    .and_then(|x| quantity(*x))
                    .filter(|x| x.1.is_none())
                    .map(|x| x.0);
                if da.is_some() {
                    at += 1
                }
                let Some((denom, len)) = tail_phrase(ts.get(at..).unwrap_or(&[])) else {
                    continue;
                };
                if da.is_some() && len != 1 {
                    continue;
                }
                if ts[j].s == "to"
                    && (da.is_some()
                        || len != 1
                        || !distance_unit(raw(text, numerator).unwrap_or(""))
                        || !volume_unit(ts[at].s))
                {
                    continue;
                }
                if matches!(ts[k].s, "a" | "an")
                    && (da.is_some() || len != 1 || (currency.is_none() && !period(ts[at].s)))
                {
                    continue;
                }
                if !contiguous(&ts[i..at + len]) {
                    continue;
                }
                let f = Frame {
                    question,
                    layout: Layout::Postfix,
                    amount,
                    numerator,
                    marker: mark,
                    denominator: denom,
                    denominator_amount: da,
                    predicate: None,
                    source: [ts[i].span[0], denom[1]],
                };
                out.insert(f);
            }
        }
        if matches!(ts[i].s.to_ascii_lowercase().as_str(), "each" | "every") {
            for j in i + 2..ts.len().min(i + 6) {
                if !predicate(ts[j].s) {
                    continue;
                }
                let Some(denom) = phrase(&ts[i + 1..j]) else {
                    continue;
                };
                let Some(t) = ts.get(j + 1).copied() else {
                    continue;
                };
                let Some((amount, currency)) = quantity(t) else {
                    continue;
                };
                let (numerator, end) = if let Some(c) = currency {
                    (c, j + 2)
                } else {
                    let Some((p, l)) = tail_phrase(ts.get(j + 2..).unwrap_or(&[])) else {
                        continue;
                    };
                    (p, j + 2 + l)
                };
                if !contiguous(&ts[i..end]) {
                    continue;
                }
                if matches!(ts[j].s, "is" | "was") && currency.is_none() {
                    continue;
                }
                let f = Frame {
                    question,
                    layout: Layout::Prefix,
                    amount,
                    numerator,
                    marker: ts[i].span,
                    denominator: denom,
                    denominator_amount: None,
                    predicate: Some(ts[j].span),
                    source: [ts[i].span[0], ts[end - 1].span[1]],
                };
                out.insert(f);
            }
        }
    }
    out
}
// Independent verifier: do not call the proposal scanner, do not accept
// non-adjacent spans or untyped/overlapping quantities. Rebuild exact scalar
// arithmetic from raw source coordinates; lexical rates remain local facts.
fn ws(text: &str, a: usize, b: usize) -> bool {
    a < b
        && text
            .get(a..b)
            .is_some_and(|x| x.chars().all(char::is_whitespace))
}
fn word_boundary(text: &str, a: usize, b: usize) -> bool {
    text.get(a..b).is_some()
        && text[..a]
            .chars()
            .next_back()
            .is_none_or(|x| !x.is_alphanumeric())
        && text[b..]
            .chars()
            .next()
            .is_none_or(|x| !x.is_alphanumeric())
}
fn exact_phrase(text: &str, r: Span) -> bool {
    raw(text, r).is_some_and(|t| {
        let mut w = t.split_whitespace().peekable();
        let Some(first) = w.next() else { return false };
        if !noun(first) {
            return false;
        }
        let mut count = 1;
        while let Some(x) = w.next() {
            count += 1;
            if x == "of" {
                if w.peek().is_none() {
                    return false;
                }
            } else if !noun(x) {
                return false;
            }
        }
        count <= 4
    }) && word_boundary(text, r[0], r[1])
}
fn scalar(text: &str, a: Span, q: bool) -> Option<GroundedScalar> {
    let s = raw(text, a)?;
    if !number(s) || s.starts_with('$') || !word_boundary(text, a[0], a[1]) {
        return None;
    }
    // A witness must not borrow a strict suffix/prefix of a number, including
    // punctuation that is part of a decimal, grouping, sign or fraction.
    if text[..a[0]]
        .chars()
        .next_back()
        .is_some_and(|c| matches!(c, '.' | ',' | '+' | '-' | '/'))
        || text.as_bytes()[a[1]..]
            .first()
            .is_some_and(|b| matches!(b, b'/' | b'%' | b'-' | b'+'))
        || (text.as_bytes()[a[1]..]
            .first()
            .is_some_and(|b| matches!(b, b'.' | b','))
            && text.as_bytes()[a[1]..]
                .get(1)
                .is_some_and(u8::is_ascii_digit))
    {
        return None;
    }
    let e = Evidence {
        question: q,
        start: a[0],
        end: a[1],
    };
    let source = if s.bytes().any(|x| x.is_ascii_digit()) {
        ScalarSource::Number { number: e }
    } else {
        ScalarSource::NumberWord { word: e }
    };
    Some(GroundedScalar {
        source,
        negate: false,
    })
}
pub fn verify(q: &str, p: &str, f: &Frame) -> Option<Verified> {
    let t = if f.question { q } else { p };
    let marker_text = raw(t, f.marker)?.to_ascii_lowercase();
    let money = raw(t, f.numerator)? == "$";
    if f.denominator_amount.is_some() && raw(t, f.denominator)?.split_whitespace().count() != 1 {
        return None;
    }
    if !money && !exact_phrase(t, f.numerator) || !exact_phrase(t, f.denominator) {
        return None;
    }
    let amount = scalar(t, f.amount, f.question)?;
    let start = if money {
        if f.numerator[1] != f.amount[0] {
            return None;
        }
        f.numerator[0]
    } else {
        f.amount[0]
    };
    let end = if money {
        f.amount[1]
    } else {
        if !ws(t, f.amount[1], f.numerator[0]) {
            return None;
        }
        f.numerator[1]
    };
    let denom_start = if let Some(d) = f.denominator_amount {
        if !ws(t, d[1], f.denominator[0]) {
            return None;
        }
        d[0]
    } else {
        f.denominator[0]
    };
    match f.layout {
        Layout::Postfix => {
            if f.predicate.is_some()
                || !matches!(
                    marker_text.as_str(),
                    "per" | "each" | "every" | "a" | "an" | "for each" | "for every" | "to the"
                )
                || !ws(t, end, f.marker[0])
                || !ws(t, f.marker[1], denom_start)
                || f.source != [start, f.denominator[1]]
            {
                return None;
            }
            if matches!(marker_text.as_str(), "a" | "an")
                && ((!money && !period(raw(t, f.denominator)?))
                    || raw(t, f.denominator)?.split_whitespace().count() != 1
                    || f.denominator_amount.is_some())
            {
                return None;
            }
            if marker_text == "to the"
                && (money
                    || f.denominator_amount.is_some()
                    || !distance_unit(raw(t, f.numerator)?)
                    || !volume_unit(raw(t, f.denominator)?))
            {
                return None;
            }
        }
        Layout::Slash => {
            if money
                || f.denominator_amount.is_some()
                || f.predicate.is_some()
                || marker_text != "/"
                || !measure_unit(raw(t, f.numerator)?)
                || !measure_unit(raw(t, f.denominator)?)
                || f.numerator[1] != f.marker[0]
                || f.marker[1] != f.denominator[0]
                || f.source != [start, f.denominator[1]]
            {
                return None;
            }
        }
        Layout::Prefix => {
            let pred = f.predicate?;
            if matches!(raw(t, pred)?, "is" | "was") && !money {
                return None;
            }
            if !matches!(marker_text.as_str(), "each" | "every")
                || f.denominator_amount.is_some()
                || !predicate(raw(t, pred)?)
                || !ws(t, f.marker[1], f.denominator[0])
                || !ws(t, f.denominator[1], pred[0])
                || !ws(t, pred[1], start)
                || f.source != [f.marker[0], end]
            {
                return None;
            }
        }
    }
    // The proposition does not establish a document-level subject, role scope,
    // identity, or exclusivity. Numeric proof only controls exact local ratio.
    let mut nodes = vec![ProgramNode::Source { scalar: amount }];
    let mut root = 0;
    if let Some(d) = f.denominator_amount {
        nodes.push(ProgramNode::Source {
            scalar: scalar(t, d, f.question)?,
        });
        nodes.push(ProgramNode::Binary {
            op: Op::Div,
            left: 0,
            right: 1,
        });
        root = 2;
    }
    let g = GroundedProgram {
        french: false,
        nodes,
        root,
    };
    let c = g.solve(q, p).ok()?;
    g.verify(q, p, &c).ok()?;
    let rate = c.values[root].value.clone();
    let before = t[..f.source[0]]
        .char_indices()
        .rev()
        .find(|(i, x)| {
            matches!(x, '.' | '?' | '!' | ';')
                && t.as_bytes()
                    .get(i + 1)
                    .is_none_or(|b| b.is_ascii_whitespace())
        })
        .map_or(0, |(i, _)| i + 1);
    let after = t[f.source[1]..]
        .char_indices()
        .find(|(i, x)| {
            matches!(x, '.' | '?' | '!' | ';')
                && t.as_bytes()
                    .get(f.source[1] + i + 1)
                    .is_none_or(|b| b.is_ascii_whitespace())
        })
        .map_or(t.len(), |(i, _)| f.source[1] + i + 1);
    let context = [before, after];
    let context_text = raw(t, context)?.to_ascii_lowercase();
    let contextual_quantity = context_text.split(|c: char| !c.is_alphabetic()).any(|x| {
        matches!(
            x,
            "extra"
                | "more"
                | "less"
                | "slower"
                | "faster"
                | "limit"
                | "maximum"
                | "minimum"
                | "bonus"
                | "off"
                | "discount"
                | "remaining"
                | "zone"
                | "atleast"
                | "atmost"
        )
    });

    Some(Verified {
        frame: f.clone(),
        program: g,
        certificate: c,
        rate,
        context,
        contextual_quantity,
        context_review_required: true,
        admissible: false,
    })
}
pub fn inspect(q: &str, p: &str) -> Report {
    let mut out = Report {
        proposed: 0,
        verified: vec![],
        refused: 0,
        budget_exhausted: false,
        admissible: false,
    };
    if q.len() + p.len() > 8192 {
        out.budget_exhausted = q.len() + p.len() > 8192;
        return out;
    }
    for (part, text) in [(false, p), (true, q)] {
        for f in proposals(text, part) {
            if out.proposed >= 128 {
                out.budget_exhausted = true;
                return out;
            }
            out.proposed += 1;
            match verify(q, p, &f) {
                Some(v) => out.verified.push(v),
                None => out.refused += 1,
            }
        }
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn leading_decimal_and_clipped_numeric_span() {
        let q = "What is the rate?";
        let p = "Ada packs .5 pounds of supplies for every mile.";
        let r = inspect(q, p);
        assert_eq!(r.verified.len(), 1);
        let v = &r.verified[0];
        assert_eq!(raw(p, v.frame.amount), Some(".5"));
        assert_eq!(v.rate, "1/2");
        let mut forged = v.frame.clone();
        forged.amount[0] += 1;
        forged.source[0] += 1;
        assert!(verify(q, p, &forged).is_none());
        let p2 = "Ada pays $3 per 2.5 hours.";
        let v = inspect(q, p2).verified.pop().unwrap();
        let mut forged = v.frame.clone();
        forged.denominator_amount.as_mut().unwrap()[0] += 2;
        assert!(verify(q, p2, &forged).is_none());
    }
    #[test]
    fn prefix_postfix_and_quantified_denominator() {
        let p =
            "Each horse needs 3 gallons. Ada earns $12 per 4 hours. Bea reads 50 pages an hour.";
        let r = inspect("What is the rate?", p);
        assert_eq!(r.verified.len(), 3);
        assert_eq!(
            r.verified
                .iter()
                .map(|x| x.rate.as_str())
                .collect::<BTreeSet<_>>(),
            BTreeSet::from(["3", "50"])
        );
        assert!(r
            .verified
            .iter()
            .all(|x| !x.admissible && x.context_review_required));
    }
    #[test]
    fn ambiguous_noun_and_denominator_rejected() {
        let q = "What is the rate?";
        for p in [
            "Ada met 10 homes which each will buy.",
            "Ada saw 2 rabbits join each cat.",
            "Each bed is 2 feet high.",
            "Ada pays $3 per 8 ounce carton.",
            "Ada met 2 days within a week.",
        ] {
            assert!(inspect(q, p).verified.is_empty(), "{p}");
        }
        let p = "Ada makes 20 shirts per day during the summer.";
        let r = inspect(q, p);
        assert_eq!(r.verified.len(), 1);
        assert_eq!(raw(p, r.verified[0].frame.denominator), Some("day"));
    }
    #[test]
    fn exact_alternative_rate_surfaces() {
        let q = "What is the rate?";
        let p="A car gets 25 miles to the gallon. A car gets 20 miles/gallon. Fuel costs $2 a gallon.";
        let r = inspect(q, p);
        assert_eq!(r.verified.len(), 3);
        assert!(inspect(q, "Ada gives 3 apples to the neighbor.")
            .verified
            .is_empty());
        assert!(inspect(q, "Ada gets 4 apples/pears.").verified.is_empty());
    }
    #[test]
    fn exact_source_mutations_refused() {
        let p = "Ada earns $12 per 4 hours. Ada earns $12 per 3 days.";
        let r = inspect("What is the rate?", p);
        assert_eq!(r.verified.len(), 2);
        let mut f = r.verified[0].frame.clone();
        f.denominator = r.verified[1].frame.denominator;
        assert!(verify("What is the rate?", p, &f).is_none());
        let mut f = r.verified[0].frame.clone();
        f.amount = r.verified[1].frame.amount;
        assert!(verify("What is the rate?", p, &f).is_none());
        assert!(inspect("What is the rate?", "Ada earns $12. Per 4 hours.")
            .verified
            .is_empty());
    }
}

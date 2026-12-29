//! Typed source state transitions with open obligations and explicit
//! fraction reference (opening versus current stock). Research-only.
use crate::episodic::operations::extended::ir::characterization::{
    grounded_problem::{GroundedScalar, ScalarSource},
    grounded_program::{GroundedProgram, Op, ProgramCertificate, ProgramNode},
    problem::Evidence,
};
use serde::Serialize;
use std::collections::BTreeSet;
type Span = [usize; 2];
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Open,
    Gain,
    Loss,
    ShareLoss,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum RefState {
    Opening,
    Current,
    FirstChangeOnly,
}
#[derive(Clone, Debug, Serialize)]
struct Event {
    kind: Kind,
    owner: String,
    actor: Span,
    cue: Span,
    amount: Span,
    item: Option<Span>,
    currency: Option<Span>,
    fraction_marker: Option<Span>,
    reference: Option<RefState>,
    reference_span: Option<Span>,
    peer: Option<Span>,
    source: Span,
}
#[derive(Debug, Serialize)]
pub struct Report {
    pub status: &'static str,
    events: Vec<Event>,
    open: Vec<Span>,
    pub program: Option<GroundedProgram>,
    pub certificate: Option<ProgramCertificate>,
    pub answer: Option<String>,
    admissible: bool,
}
impl Report {
    fn new() -> Self {
        Self {
            status: "unsupported_goal",
            events: vec![],
            open: vec![],
            program: None,
            certificate: None,
            answer: None,
            admissible: false,
        }
    }
}
#[derive(Clone, Copy)]
struct W<'a> {
    s: &'a str,
    span: Span,
}
fn raw(s: &str, r: Span) -> Option<&str> {
    s.get(r[0]..r[1]).filter(|x| !x.is_empty())
}
fn ev(r: Span) -> Evidence {
    Evidence {
        question: false,
        start: r[0],
        end: r[1],
    }
}
fn words(s: &str, off: usize) -> Vec<W<'_>> {
    let mut out = vec![];
    let mut pos = 0;
    for w in s.split_whitespace() {
        let Some(i) = s[pos..].find(w) else { break };
        let a = pos + i;
        pos = a + w.len();
        let b = w.trim_matches(|c| matches!(c, '.' | ',' | ';' | ':' | '!' | '?' | '"'));
        if b.is_empty() {
            continue;
        }
        let start = a + w.find(b).unwrap_or(0);
        out.push(W {
            s: b,
            span: [off + start, off + start + b.len()],
        });
    }
    out
}
fn span(t: &[W<'_>]) -> Option<Span> {
    Some([t.first()?.span[0], t.last()?.span[1]])
}
fn person(s: &str) -> bool {
    s.chars().count() > 1
        && s.chars().next().is_some_and(char::is_uppercase)
        && s.chars().skip(1).all(char::is_lowercase)
        && !matches!(
            s,
            "She" | "He" | "They" | "There" | "Each" | "The" | "When" | "How" | "What" | "If"
        )
}
fn pronoun(s: &str) -> bool {
    matches!(s.to_ascii_lowercase().as_str(), "she" | "he")
}
fn owner(w: W<'_>, last: Option<&str>) -> Option<String> {
    if person(w.s) {
        Some(w.s.into())
    } else if pronoun(w.s) {
        last.map(str::to_owned)
    } else {
        None
    }
}
fn number(s: &str) -> bool {
    matches!(
        s.to_ascii_lowercase().as_str(),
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
    s.chars().all(|x| x.is_ascii_lowercase() || x == '-')
        && !s.is_empty()
        && !matches!(
            s,
            "a" | "an"
                | "the"
                | "of"
                | "and"
                | "or"
                | "to"
                | "from"
                | "on"
                | "for"
                | "in"
                | "at"
                | "with"
                | "more"
                | "less"
                | "than"
                | "remaining"
                | "original"
                | "left"
                | "it"
                | "them"
                | "that"
                | "his"
                | "her"
                | "their"
                | "now"
                | "then"
                | "all"
                | "some"
                | "each"
                | "every"
                | "because"
                | "before"
                | "after"
                | "when"
                | "while"
        )
}
fn phrase(t: &[W<'_>]) -> Option<Span> {
    if t.is_empty()
        || t.len() > 4
        || !t
            .iter()
            .enumerate()
            .all(|(i, w)| noun(w.s) || (w.s == "of" && i > 0 && i + 1 < t.len()))
    {
        return None;
    }
    span(t)
}
fn canon(v: &str) -> Option<String> {
    let mut t: Vec<_> = v.split_whitespace().map(str::to_ascii_lowercase).collect();
    if t.is_empty() {
        return None;
    }
    let i = t.iter().position(|x| x == "of").unwrap_or(t.len());
    if i == 0 {
        return None;
    }
    let h = &t[i - 1];
    t[i - 1] = if let Some(x) = match h.as_str() {
        "loaves" => Some("loaf"),
        "children" => Some("child"),
        "people" => Some("person"),
        "feet" => Some("foot"),
        _ => None,
    } {
        x.into()
    } else if let Some(x) = h.strip_suffix("ies") {
        format!("{x}y")
    } else if let Some(x) = h.strip_suffix("es") {
        if x.ends_with("ch") || x.ends_with("sh") || x.ends_with("ss") || x.ends_with('x') {
            x.into()
        } else {
            h.strip_suffix('s').unwrap_or(h).into()
        }
    } else if h.ends_with('s') && !h.ends_with("ss") {
        h[..h.len() - 1].into()
    } else {
        h.clone()
    };
    Some(t.join(" "))
}
fn cash(t: &[W<'_>]) -> Option<(Span, Span, usize)> {
    let w = *t.first()?;
    if let Some(c) = w.s.chars().next().filter(|x| matches!(x, '$' | '€' | '£')) {
        if number(&w.s[c.len_utf8()..]) {
            return Some((
                [w.span[0] + c.len_utf8(), w.span[1]],
                [w.span[0], w.span[0] + c.len_utf8()],
                1,
            ));
        }
    }
    let u = *t.get(1)?;
    if w.s
        .bytes()
        .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b','))
        && number(w.s)
        && matches!(
            u.s,
            "dollars" | "dollar" | "euros" | "euro" | "cents" | "cent"
        )
    {
        Some((w.span, u.span, 2))
    } else {
        None
    }
}
fn currency_key(s: &str) -> Option<&'static str> {
    match s {
        "$" | "dollars" | "dollar" | "cent" | "cents" => Some("usd"),
        "€" | "euros" | "euro" => Some("eur"),
        "£" => Some("gbp"),
        _ => None,
    }
}
fn fraction(w: W<'_>) -> Option<(Span, Option<Span>)> {
    let s = w.s.to_ascii_lowercase();
    if matches!(
        s.as_str(),
        "half"
            | "quarter"
            | "third"
            | "fourth"
            | "fifth"
            | "sixth"
            | "seventh"
            | "eighth"
            | "ninth"
            | "tenth"
    ) || s.split_once('-').is_some_and(|(a, b)| {
        number(a)
            && matches!(
                b,
                "half"
                    | "halves"
                    | "third"
                    | "thirds"
                    | "fourth"
                    | "fourths"
                    | "quarter"
                    | "quarters"
                    | "fifth"
                    | "fifths"
                    | "sixth"
                    | "sixths"
                    | "seventh"
                    | "sevenths"
                    | "eighth"
                    | "eighths"
                    | "ninth"
                    | "ninths"
                    | "tenth"
                    | "tenths"
            )
    }) {
        return Some((w.span, None));
    }
    if let Some(n) = s.strip_suffix('%') {
        if number(n) {
            return Some(([w.span[0], w.span[1] - 1], Some([w.span[1] - 1, w.span[1]])));
        }
    }
    if let Some((a, b)) = s.split_once('/') {
        if !a.is_empty()
            && !b.is_empty()
            && a.bytes().all(|b| b.is_ascii_digit())
            && b.bytes().all(|b| b.is_ascii_digit())
        {
            return Some((w.span, None));
        }
    }
    None
}
fn action(w: &str) -> Option<Kind> {
    match w {
        "has" | "had" | "owns" => Some(Kind::Open),
        "bought" | "buys" | "gained" | "receives" | "received" | "got" | "found" | "added"
        | "earned" => Some(Kind::Gain),
        "lost" | "loses" | "gave" | "gives" | "spent" | "spends" | "ate" | "eats" | "used"
        | "uses" | "sold" | "sells" | "paid" | "pays" => Some(Kind::Loss),
        _ => None,
    }
}
fn parse(t: &[W<'_>], source: Span, last: Option<&str>) -> Option<Event> {
    let [a, v, tail @ ..] = t else { return None };
    let who = owner(*a, last)?;
    let mut kind = action(v.s)?;
    // Distinct ratio reference. Ambiguous "of the money" after the first
    // change is not silently bound to opening or current stock.
    if kind == Kind::Loss {
        let fr = if let Some((amount, marker)) = tail.first().and_then(|w| fraction(*w)) {
            Some((amount, marker, 1))
        } else if matches!(
            tail.first()?.s,
            "a" | "an"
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
        ) && matches!(
            tail.get(1)?.s,
            "half"
                | "halves"
                | "third"
                | "thirds"
                | "quarter"
                | "quarters"
                | "fourth"
                | "fourths"
                | "fifth"
                | "fifths"
                | "sixth"
                | "sixths"
                | "seventh"
                | "sevenths"
                | "eighth"
                | "eighths"
                | "ninth"
                | "ninths"
                | "tenth"
                | "tenths"
        ) {
            Some(([tail[0].span[0], tail[1].span[1]], None, 2))
        } else {
            None
        };
        if let Some((amount, marker, ratio_tokens)) = fr {
            if tail.get(ratio_tokens)?.s != "of" {
                return None;
            }
            let mut i = ratio_tokens + 1;
            let first = tail.get(i)?.s;
            let reference = if first == "the" {
                i += 1;
                match tail.get(i)?.s {
                    "remaining" | "remainder" => {
                        i += 1;
                        RefState::Current
                    }
                    "original" | "initial" => {
                        i += 1;
                        RefState::Opening
                    }
                    _ => RefState::FirstChangeOnly,
                }
            } else if first == "what"
                && tail.get(i + 1).is_some_and(|w| matches!(w.s, "is" | "was"))
                && tail.get(i + 2).is_some_and(|w| w.s == "left")
            {
                i += 3;
                RefState::Current
            } else if matches!(first, "it" | "that" | "them" | "his" | "her") {
                i += 1;
                RefState::FirstChangeOnly
            } else {
                return None;
            };
            let ref_end = tail[i - 1].span[1];
            let end = tail[i..]
                .iter()
                .position(|w| matches!(w.s, "on" | "to" | "for"))
                .map_or(tail.len(), |j| i + j);
            let item = if end > i {
                Some(phrase(&tail[i..end])?)
            } else {
                None
            };
            let peer = if end < tail.len()
                && tail[end].s == "to"
                && end + 2 == tail.len()
                && person(tail[end + 1].s)
            {
                Some(tail[end + 1].span)
            } else {
                None
            };
            // A narrow purpose/time adjunct is recorded in full source, never
            // accepted as another numerical fact. Only exact simple weekdays/items.
            if end < tail.len() && peer.is_none() {
                if !matches!(tail[end].s, "on" | "for") || tail[end + 1..].is_empty() {
                    return None;
                }
                if tail[end + 1..].iter().any(|w| {
                    number(w.s)
                        || w.s.contains('$')
                        || matches!(w.s, "and" | "then" | "because" | "while")
                }) {
                    return None;
                }
            }
            kind = Kind::ShareLoss;
            return Some(Event {
                kind,
                owner: who,
                actor: a.span,
                cue: v.span,
                amount,
                item,
                currency: None,
                fraction_marker: marker,
                reference: Some(reference),
                reference_span: Some([tail[ratio_tokens].span[0], ref_end]),
                peer,
                source,
            });
        }
    }
    if let Some((n, u, k)) = cash(tail) {
        let rest: Vec<_> = tail[k..].iter().map(|w| w.s).collect();
        if k != tail.len()
            && !(kind == Kind::Open
                && matches!(
                    rest.as_slice(),
                    ["in", "his" | "her", "wallet"]
                        | ["in", "his" | "her", "account"]
                        | ["to", "spend"]
                        | [
                            "to",
                            "buy",
                            "his" | "her",
                            "books",
                            "for",
                            "the",
                            "semester"
                        ]
                ))
        {
            return None;
        }
        return Some(Event {
            kind,
            owner: who,
            actor: a.span,
            cue: v.span,
            amount: n,
            item: None,
            currency: Some(u),
            fraction_marker: None,
            reference: None,
            reference_span: None,
            peer: None,
            source,
        });
    }
    let n = *tail.first()?;
    if !number(n.s) {
        return None;
    }
    let stop = tail[1..]
        .iter()
        .position(|w| matches!(w.s, "to" | "from"))
        .map_or(tail.len(), |j| j + 1);
    let item = phrase(&tail[1..stop])?;
    let peer = if stop < tail.len() {
        if stop + 2 != tail.len() || !person(tail[stop + 1].s) {
            return None;
        }
        if !matches!(
            (kind, tail[stop].s),
            (Kind::Gain, "from") | (Kind::Loss, "to")
        ) {
            return None;
        }
        Some(tail[stop + 1].span)
    } else {
        None
    };
    Some(Event {
        kind,
        owner: who,
        actor: a.span,
        cue: v.span,
        amount: n.span,
        item: Some(item),
        currency: None,
        fraction_marker: None,
        reference: None,
        reference_span: None,
        peer,
        source,
    })
}
fn ws(p: &str, a: usize, b: usize) -> bool {
    a < b
        && p.get(a..b)
            .is_some_and(|s| s.chars().all(char::is_whitespace))
}
fn verify(p: &str, e: &Event, last: Option<&str>) -> bool {
    if e.actor[0] != e.source[0] || !ws(p, e.actor[1], e.cue[0]) {
        return false;
    }
    let Some(a) = raw(p, e.actor) else {
        return false;
    };
    let o = if person(a) {
        Some(a)
    } else if pronoun(a) {
        last
    } else {
        None
    };
    if o != Some(e.owner.as_str()) {
        return false;
    }
    let Some(v) = raw(p, e.cue) else { return false };
    if e.kind == Kind::ShareLoss {
        if action(v) != Some(Kind::Loss) {
            return false;
        }
        let Some(re) = e.reference_span else {
            return false;
        };
        let a_end = e.fraction_marker.map_or(e.amount[1], |m| m[1]);
        let Some(rt) = raw(p, re) else { return false };
        let reference = match rt {
            "of the remaining" | "of the remainder" | "of what is left" | "of what was left" => {
                RefState::Current
            }
            "of the original" | "of the initial" => RefState::Opening,
            "of the" | "of it" | "of that" | "of them" | "of his" | "of her" => {
                RefState::FirstChangeOnly
            }
            _ => return false,
        };
        if e.reference != Some(reference) || !ws(p, e.cue[1], e.amount[0]) || !ws(p, a_end, re[0]) {
            return false;
        }
        if let Some(item) = e.item {
            if !ws(p, re[1], item[0]) || raw(p, item).and_then(canon).is_none() {
                return false;
            }
        }
        let end = e.item.map_or(re[1], |x| x[1]);
        if let Some(peer) = e.peer {
            return p.get(end..peer[0]).is_some_and(|x| x.trim() == "to")
                && peer[1] == e.source[1]
                && raw(p, peer).is_some_and(person);
        }
        return p.get(end..e.source[1]).is_some_and(|x| {
            let x = x.trim();
            x.is_empty()
                || x.strip_prefix("on ")
                    .or_else(|| x.strip_prefix("for "))
                    .is_some_and(|x| {
                        !x.is_empty()
                            && !x.contains(" and ")
                            && !x.chars().any(|c| c.is_ascii_digit() || c == '$')
                    })
        });
    }
    if action(v) != Some(e.kind) {
        return false;
    }
    if let Some(c) = e.currency {
        let start = c[0].min(e.amount[0]);
        let end = c[1].max(e.amount[1]);
        return ws(p, e.cue[1], start)
            && (end == e.source[1]
                || e.kind == Kind::Open
                    && p.get(end..e.source[1]).is_some_and(|s| {
                        matches!(
                            s.trim(),
                            "in his wallet"
                                | "in her wallet"
                                | "in his account"
                                | "in her account"
                                | "to spend"
                                | "to buy his books for the semester"
                                | "to buy her books for the semester"
                        )
                    }))
            && raw(p, c).and_then(currency_key).is_some();
    }
    let Some(item) = e.item else { return false };
    if !ws(p, e.cue[1], e.amount[0])
        || !ws(p, e.amount[1], item[0])
        || raw(p, item).and_then(canon).is_none()
    {
        return false;
    }
    if let Some(peer) = e.peer {
        let marker = p.get(item[1]..peer[0]).map(str::trim);
        matches!(
            (e.kind, marker),
            (Kind::Gain, Some("from")) | (Kind::Loss, Some("to"))
        ) && peer[1] == e.source[1]
            && raw(p, peer).is_some_and(person)
    } else {
        item[1] == e.source[1]
    }
}
struct Goal {
    owner: Option<String>,
    item: Option<String>,
    money: bool,
}
fn goal(q: &str) -> Option<Goal> {
    let t = words(q, 0);
    if let [a, b, c, d, e, m, who, v, left] = t.as_slice() {
        if a.s.eq_ignore_ascii_case("what")
            && b.s == "is"
            && c.s == "the"
            && d.s == "amount"
            && e.s == "of"
            && m.s == "money"
            && v.s == "has"
            && matches!(left.s, "left" | "remaining")
            && person(who.s)
        {
            return Some(Goal {
                owner: Some(who.s.into()),
                item: None,
                money: true,
            });
        }
    }
    if t.len() < 5 || !t[0].s.eq_ignore_ascii_case("how") {
        return None;
    }
    let money = t[1].s == "much";
    if !money && t[1].s != "many" {
        return None;
    }
    let j = t
        .iter()
        .position(|x| matches!(x.s, "does" | "did" | "will"))?;
    let item = if money {
        if j > 2 && !(j == 3 && t[2].s == "money") {
            return None;
        }
        None
    } else {
        Some(canon(raw(q, phrase(&t[2..j])?)?)?)
    };
    let a = t.get(j + 1)?.s;
    let owner = if person(a) {
        Some(a.into())
    } else if pronoun(a) {
        None
    } else {
        return None;
    };
    let rest = &t[j + 2..];
    if !matches!(
        rest,
        [
            W { s: "have", .. },
            W {
                s: "left" | "remaining",
                ..
            }
        ] | [
            W { s: "have", .. },
            W {
                s: "left" | "remaining",
                ..
            },
            W {
                s: "now" | "over",
                ..
            }
        ]
    ) {
        return None;
    }
    Some(Goal { owner, item, money })
}
fn scalar(p: &str, e: &Event) -> Option<GroundedScalar> {
    let source = if e.kind == Kind::ShareLoss {
        if let Some(m) = e.fraction_marker {
            ScalarSource::Percent {
                number: ev(e.amount),
                marker: ev(m),
            }
        } else if raw(p, e.amount)?.contains('/') {
            ScalarSource::Number {
                number: ev(e.amount),
            }
        } else {
            ScalarSource::RatioWord { word: ev(e.amount) }
        }
    } else if let Some(u) = e.currency {
        ScalarSource::Measure {
            number: ev(e.amount),
            unit: ev(u),
        }
    } else if raw(p, e.amount)?.bytes().any(|b| b.is_ascii_digit()) {
        ScalarSource::Number {
            number: ev(e.amount),
        }
    } else {
        ScalarSource::NumberWord { word: ev(e.amount) }
    };
    Some(GroundedScalar {
        source,
        negate: false,
    })
}
fn leaf(nodes: &mut Vec<ProgramNode>, s: GroundedScalar) -> usize {
    let i = nodes.len();
    nodes.push(ProgramNode::Source { scalar: s });
    i
}
fn binary(nodes: &mut Vec<ProgramNode>, op: Op, a: usize, b: usize) -> usize {
    let i = nodes.len();
    nodes.push(ProgramNode::Binary {
        op,
        left: a,
        right: b,
    });
    i
}
pub fn inspect(q: &str, p: &str) -> Report {
    let mut r = Report::new();
    let Some(g) = goal(q) else { return r };
    if q.len() + p.len() > 8192 {
        return r;
    }
    let mut start = 0;
    let mut last: Option<String> = None;
    let mut owners = BTreeSet::new();
    for (i, c) in p.char_indices() {
        if c != '.' && c != ';' {
            continue;
        }
        if c == '.' && p.as_bytes().get(i + 1).is_some_and(u8::is_ascii_digit) {
            continue;
        }
        let t = p.get(start..i).unwrap_or("");
        let lo = start + t.len() - t.trim_start().len();
        let hi = start + t.trim_end().len();
        start = i + 1;
        if lo >= hi {
            continue;
        }
        let cl = [lo, hi];
        let w = words(raw(p, cl).unwrap_or(""), lo);
        let mut spans = vec![];
        let mut at = 0;
        for j in 0..w.len() {
            if w[j].s == "and"
                && j + 2 < w.len()
                && (person(w[j + 1].s) || pronoun(w[j + 1].s))
                && action(w[j + 2].s).is_some()
            {
                if j == at {
                    continue;
                }
                spans.push([w[at].span[0], w[j - 1].span[1]]);
                at = j + 1;
            }
        }
        if at < w.len() {
            spans.push([w[at].span[0], w.last().unwrap().span[1]])
        }
        for cl in spans {
            let w = words(raw(p, cl).unwrap_or(""), cl[0]);
            if let Some(e) =
                parse(&w, cl, last.as_deref()).filter(|e| verify(p, e, last.as_deref()))
            {
                owners.insert(e.owner.clone());
                last = if owners.len() == 1 {
                    Some(e.owner.clone())
                } else {
                    None
                };
                r.events.push(e);
            } else {
                r.open.push(cl);
                last = None
            }
        }
        if r.events.len() + r.open.len() > 32 {
            r.status = "budget";
            return r;
        }
    }
    if !p.get(start..).unwrap_or("").trim().is_empty() {
        r.open.push([start, p.len()])
    }
    if !r.open.is_empty() {
        r.status = "unread_obligations";
        return r;
    }
    let who = if let Some(a) = g.owner {
        a
    } else if owners.len() == 1 {
        owners.iter().next().unwrap().clone()
    } else {
        r.status = "goal_owner_unresolved";
        return r;
    };
    if r.events.len() < 2 || !r.events.iter().any(|x| x.kind == Kind::ShareLoss) {
        r.status = "no_share_chain";
        return r;
    }
    let first = &r.events[0];
    if first.kind != Kind::Open || first.owner != who || r.events.iter().any(|x| x.owner != who) {
        r.status = "opening_or_owner_unresolved";
        return r;
    }
    let item = first.item.and_then(|x| raw(p, x)).and_then(canon);
    let currency = first
        .currency
        .and_then(|x| raw(p, x))
        .and_then(currency_key);
    if g.money != (currency.is_some()) || (!g.money && item != g.item) {
        r.status = "goal_type_mismatch";
        return r;
    }
    let mut nodes = vec![];
    let Some(s) = scalar(p, first) else { return r };
    let opening = leaf(&mut nodes, s);
    let mut root = opening;
    let mut state_nodes = vec![opening];
    let mut share_nodes = vec![];
    for (i, e) in r.events.iter().enumerate().skip(1) {
        if e.kind == Kind::Open {
            r.status = "multiple_openings";
            return r;
        }
        let Some(s) = scalar(p, e) else { return r };
        if e.kind == Kind::ShareLoss {
            if let Some(x) = e.item {
                let t = raw(p, x).and_then(canon);
                if g.money {
                    if t.as_deref() != Some("money") {
                        r.status = "share_object_unresolved";
                        return r;
                    }
                } else if t != item {
                    r.status = "share_object_unresolved";
                    return r;
                }
            }
            let base = match e.reference {
                Some(RefState::Opening) => opening,
                Some(RefState::Current) => root,
                Some(RefState::FirstChangeOnly) if i == 1 => opening,
                _ => {
                    r.status = "share_reference_unresolved";
                    return r;
                }
            };
            let f = leaf(&mut nodes, s);
            share_nodes.push(f);
            let expense = binary(&mut nodes, Op::Mul, base, f);
            root = binary(&mut nodes, Op::Sub, root, expense)
        } else {
            if e.currency.and_then(|x| raw(p, x)).and_then(currency_key) != currency
                || e.item.and_then(|x| raw(p, x)).and_then(canon) != item
            {
                r.status = "change_type_mismatch";
                return r;
            }
            let n = leaf(&mut nodes, s);
            root = binary(
                &mut nodes,
                if e.kind == Kind::Gain {
                    Op::Add
                } else {
                    Op::Sub
                },
                root,
                n,
            )
        }
        state_nodes.push(root);
    }
    let pg = GroundedProgram {
        french: false,
        nodes,
        root,
    };
    let Ok(c) = pg.solve(q, p) else {
        r.status = "arithmetic_refusal";
        return r;
    };
    if pg.verify(q, p, &c).is_err() {
        r.status = "proof_refusal";
        return r;
    }
    // A fraction must be in [0,1] and no state may become negative.
    fn frac(v: &str) -> Option<(i128, i128)> {
        if let Some((a, b)) = v.split_once('/') {
            Some((a.parse().ok()?, b.parse().ok()?))
        } else {
            Some((v.parse().ok()?, 1))
        }
    }
    if share_nodes
        .iter()
        .any(|&i| frac(&c.values[i].value).is_none_or(|(a, b)| b <= 0 || a < 0 || a > b))
        || state_nodes.iter().any(|&i| {
            frac(&c.values[i].value).is_none_or(|(a, b)| a < 0 || b <= 0 || (!g.money && b != 1))
        })
    {
        r.status = "infeasible_state";
        return r;
    }
    r.status = "closed_fraction_state";
    r.answer = Some(c.values[root].value.clone());
    r.certificate = Some(c);
    r.program = Some(pg);
    r
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explicit_current_and_opening_differ() {
        let q = "How much money does Ada have left?";
        let a=inspect(q,"Ada has $80. She spent 1/4 of the original money. She spent half of the remaining money.");
        assert_eq!(a.answer.as_deref(), Some("30"));
        let b=inspect(q,"Ada has $80. She spent 1/4 of the original money. She spent half of the original money.");
        assert_eq!(b.answer.as_deref(), Some("20"));
        let c = inspect(
            q,
            "Ada has $80. She spent 1/4 of it. She spent half of the money.",
        );
        assert!(c.answer.is_none());
    }
    #[test]
    fn compound_and_scope_fraction() {
        assert_eq!(
            inspect(
                "How much does Ada have left?",
                "Ada has $200 in her wallet. She spends four-fifths of that."
            )
            .answer
            .as_deref(),
            Some("40")
        );
        assert_eq!(
            inspect(
                "How much does Ada have left?",
                "Ada has $80. She spends half of that. She spends a quarter of what is left."
            )
            .answer
            .as_deref(),
            Some("30")
        );
    }
    #[test]
    fn count_and_transfer() {
        let q = "How many apples does Ada have left?";
        assert_eq!(inspect(q,"Ada had 16 apples. She gave 4 apples to Bea. She ate half of the remaining apples.").answer.as_deref(),Some("6"));
        assert!(inspect(
            q,
            "Ada had 15 apples. She ate half of the remaining apples."
        )
        .answer
        .is_none());
    }
}

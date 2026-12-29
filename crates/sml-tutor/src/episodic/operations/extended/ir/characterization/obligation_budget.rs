//! Typed, obligation-driven currency ledger. Local products become expense
//! subgoals, never balance answers. The independent raw-span checker validates
//! all supported source segments, including exclusions for a different actor.
//! Research-only: no historical labels or default reader admission.
use crate::episodic::operations::extended::ir::characterization::{
    grounded_problem::{GroundedScalar, ScalarSource},
    grounded_program::{GroundedProgram, Op, ProgramCertificate, ProgramNode},
    problem::Evidence,
};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
type Span = [usize; 2];
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
enum Kind {
    Opening,
    Gain,
    Expense,
    Purchase,
    Price,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
struct Money {
    number: Span,
    unit: Span,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
struct Event {
    kind: Kind,
    clause: Span,
    source: Span,
    actor: Option<Span>,
    owner: Option<String>,
    cue: Span,
    quantity: Option<Span>,
    item: Option<Span>,
    money: Option<Money>,
    envelope: bool,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Role {
    OpeningBalance,
    Income,
    Expense,
    ClosingBalance,
    ExpenseSubtotal,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum State {
    Verified,
    Open,
    Conflicting,
    IrrelevantUnderScope,
}
#[derive(Debug, Serialize)]
struct Obligation {
    event: Option<usize>,
    role: Role,
    state: State,
    evidence: Vec<Span>,
    reason: &'static str,
}
#[derive(Debug, Serialize)]
struct Subprogram {
    result_role: Role,
    owner: String,
    item: Option<String>,
    event_ids: Vec<usize>,
    source_ids: Vec<Span>,
    program: GroundedProgram,
    certificate: ProgramCertificate,
    value: String,
    admissible: bool,
}
#[derive(Debug, Serialize)]
pub struct Report {
    status: &'static str,
    goal_role: Option<Role>,
    goal_owner: Option<String>,
    goal_item: Option<String>,
    events: Vec<Event>,
    obligations: Vec<Obligation>,
    subprograms: Vec<Subprogram>,
    pub program: Option<GroundedProgram>,
    pub certificate: Option<ProgramCertificate>,
    pub answer: Option<String>,
    admissible: bool,
}
impl Report {
    fn new() -> Self {
        Self {
            status: "unsupported_goal",
            goal_role: None,
            goal_owner: None,
            goal_item: None,
            events: vec![],
            obligations: vec![],
            subprograms: vec![],
            program: None,
            certificate: None,
            answer: None,
            admissible: false,
        }
    }
}
#[derive(Clone, Copy, Debug)]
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
fn tokens(s: &str, offset: usize) -> Vec<W<'_>> {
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
            span: [offset + start, offset + start + b.len()],
        });
    }
    out
}
fn span(t: &[W<'_>]) -> Option<Span> {
    Some([t.first()?.span[0], t.last()?.span[1]])
}
fn person(s: &str) -> bool {
    s.chars().next().is_some_and(char::is_uppercase)
        && s.chars().skip(1).all(char::is_lowercase)
        && s.chars().count() > 1
        && !matches!(
            s,
            "She"
                | "He"
                | "They"
                | "There"
                | "Each"
                | "Every"
                | "The"
                | "When"
                | "How"
                | "What"
                | "If"
        )
}
fn pronoun(s: &str) -> bool {
    matches!(s.to_ascii_lowercase().as_str(), "she" | "he")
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
        && s.len() <= 12
        && s.bytes().all(|b| b.is_ascii_digit())
        && s.as_bytes()[0] != b'0')
}
fn cash(t: &[W<'_>]) -> Option<(Money, usize)> {
    let w = *t.first()?;
    if let Some(c) = w.s.chars().next().filter(|x| matches!(x, '$' | '€' | '£')) {
        let n = &w.s[c.len_utf8()..];
        if !n.is_empty()
            && n.len() <= 16
            && n.bytes().any(|b| b.is_ascii_digit())
            && n.bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b','))
        {
            return Some((
                Money {
                    number: [w.span[0] + c.len_utf8(), w.span[1]],
                    unit: [w.span[0], w.span[0] + c.len_utf8()],
                },
                1,
            ));
        }
    }
    let u = *t.get(1)?;
    if w.s.bytes().any(|b| b.is_ascii_digit())
        && w.s
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b','))
        && matches!(
            u.s,
            "dollars" | "dollar" | "euros" | "euro" | "cents" | "cent"
        )
    {
        Some((
            Money {
                number: w.span,
                unit: u.span,
            },
            2,
        ))
    } else {
        None
    }
}
fn currency(p: &str, m: Money) -> Option<&'static str> {
    match raw(p, m.unit)? {
        "$" | "dollar" | "dollars" | "cent" | "cents" => Some("usd"),
        "€" | "euro" | "euros" => Some("eur"),
        "£" => Some("gbp"),
        _ => None,
    }
}
fn phrase(t: &[W<'_>]) -> Option<Span> {
    if t.is_empty() || t.len() > 5 {
        return None;
    }
    let mut ofs = 0;
    for (i, w) in t.iter().enumerate() {
        if w.s == "of" {
            ofs += 1;
            if i == 0 || i + 1 == t.len() || ofs > 1 {
                return None;
            }
        } else if w.s.chars().any(|c| !c.is_ascii_lowercase() && c != '-')
            || number(w.s)
            || matches!(
                w.s,
                "a" | "an"
                    | "the"
                    | "each"
                    | "every"
                    | "and"
                    | "or"
                    | "but"
                    | "then"
                    | "at"
                    | "for"
                    | "per"
                    | "with"
                    | "to"
                    | "from"
                    | "in"
                    | "on"
                    | "more"
                    | "less"
                    | "than"
                    | "not"
                    | "was"
                    | "is"
                    | "are"
                    | "bought"
                    | "cost"
                    | "costs"
                    | "spent"
                    | "saved"
                    | "gave"
                    | "received"
                    | "left"
            )
        {
            return None;
        }
    }
    span(t)
}
fn canon(s: &str) -> Option<String> {
    let mut t: Vec<_> = s.split_whitespace().map(str::to_ascii_lowercase).collect();
    if t.is_empty() {
        return None;
    }
    let i = t.iter().position(|x| x == "of").unwrap_or(t.len());
    if i == 0 {
        return None;
    }
    let w = &t[i - 1];
    t[i - 1] = if let Some(x) = match w.as_str() {
        "loaves" => Some("loaf"),
        "leaves" => Some("leaf"),
        "knives" => Some("knife"),
        "children" => Some("child"),
        "people" => Some("person"),
        "men" => Some("man"),
        "women" => Some("woman"),
        "feet" => Some("foot"),
        _ => None,
    } {
        x.into()
    } else if let Some(x) = w.strip_suffix("ies") {
        format!("{x}y")
    } else if let Some(x) = w.strip_suffix("es") {
        if x.ends_with("ch") || x.ends_with("sh") || x.ends_with("ss") || x.ends_with('x') {
            x.into()
        } else {
            w.strip_suffix('s').unwrap_or(w).into()
        }
    } else if w.ends_with('s') && !w.ends_with("ss") {
        w[..w.len() - 1].into()
    } else {
        w.clone()
    };
    Some(t.join(" "))
}
fn owner(a: W<'_>, last: Option<&str>) -> Option<String> {
    if person(a.s) {
        Some(a.s.to_owned())
    } else if pronoun(a.s) {
        last.map(str::to_owned)
    } else {
        None
    }
}
fn money_source(p: &str, m: Money) -> Option<GroundedScalar> {
    currency(p, m)?;
    Some(GroundedScalar {
        source: ScalarSource::Measure {
            number: ev(m.number),
            unit: ev(m.unit),
        },
        negate: false,
    })
}
fn count_source(p: &str, r: Span) -> Option<GroundedScalar> {
    let t = raw(p, r)?;
    if matches!(t, "a" | "an") {
        return Some(GroundedScalar {
            source: ScalarSource::One {},
            negate: false,
        });
    }
    if !number(t) {
        return None;
    }
    Some(GroundedScalar {
        source: if t.bytes().all(|b| b.is_ascii_digit()) {
            ScalarSource::Number { number: ev(r) }
        } else {
            ScalarSource::NumberWord { word: ev(r) }
        },
        negate: false,
    })
}
fn chunks(p: &str) -> Option<Vec<Span>> {
    let mut out = vec![];
    let mut start = 0;
    for (i, c) in p.char_indices() {
        if c != '.' && c != ';' {
            continue;
        }
        if c == '.' && p.as_bytes().get(i + 1).is_some_and(u8::is_ascii_digit) {
            continue;
        }
        let t = p.get(start..i)?;
        let l = start + t.len() - t.trim_start().len();
        let h = start + t.trim_end().len();
        if l < h {
            out.push([l, h]);
        }
        start = i + 1;
        if out.len() > 24 {
            return None;
        }
    }
    if !p.get(start..)?.trim().is_empty() {
        return None;
    }
    Some(out)
}
fn countish(s: &str) -> bool {
    number(s) || matches!(s, "a" | "an")
}
fn purpose(s: &str) -> bool {
    matches!(
        s,
        "" | "to spend"
            | "to go shopping"
            | "to spend at a souvenir shop"
            | "to spend on her dinner at a restaurant"
            | "to spare"
            | "in his wallet"
            | "in her wallet"
            | "in his piggy bank"
            | "in her piggy bank"
            | "in his account"
            | "in her account"
            | "in his checking account"
            | "in her checking account"
            | "to spare so he decided to go to the bookshop"
    )
}
fn actor_clause(p: &str, t: &[W<'_>], clause: Span, last: Option<&str>) -> Option<Vec<Event>> {
    let t = if t.first()?.s == "If" { &t[1..] } else { t };
    let [a, v, rest @ ..] = t else { return None };
    let who = owner(*a, last)?;
    let kind = match v.s {
        "has" | "had" | "started" => Kind::Opening,
        "spent" | "spends" | "paid" | "pays" => Kind::Expense,
        "earned" | "received" | "got" => Kind::Gain,
        "bought" | "buys" | "purchased" => Kind::Purchase,
        _ => return None,
    };
    if kind == Kind::Purchase {
        let mut out = vec![];
        let mut first = 0;
        let mut groups = vec![];
        for j in 0..rest.len() {
            if rest[j].s == "and" && rest.get(j + 1).is_some_and(|x| countish(x.s)) {
                groups.push(&rest[first..j]);
                first = j + 1;
            } else if j > first
                && countish(rest[j].s)
                && p.get(rest[j - 1].span[1]..rest[j].span[0])
                    .is_some_and(|x| x.contains(','))
            {
                groups.push(&rest[first..j]);
                first = j;
            }
        }
        groups.push(&rest[first..]);
        for g in groups {
            let [n, tail @ ..] = g else { return None };
            if !countish(n.s) {
                return None;
            }
            let at = tail
                .iter()
                .position(|w| matches!(w.s, "at" | "for" | "that" | "each"));
            let (item, money, event_kind) = if let Some(i) = at {
                let item = phrase(&tail[..i])?;
                let (price_at, connector) = match tail[i].s {
                    "at" | "for" => (i + 1, tail[i].s),
                    "that"
                        if tail
                            .get(i + 1)
                            .is_some_and(|w| matches!(w.s, "cost" | "costs")) =>
                    {
                        (i + 2, "that cost")
                    }
                    "each"
                        if tail.get(i + 1..i + 4).is_some_and(|v| {
                            matches!(
                                v,
                                [
                                    W { s: "of", .. },
                                    W { s: "which", .. },
                                    W {
                                        s: "cost" | "costs",
                                        ..
                                    }
                                ]
                            )
                        }) =>
                    {
                        (i + 4, "each of which cost")
                    }
                    _ => return None,
                };
                let (m, k) = cash(&tail[price_at..])?;
                let after = &tail[price_at + k..];
                let item_text = canon(raw(p, item)?)?;
                let unit = match after {
                    [W { s: "each", .. }] => true,
                    [W { s: "a" | "an", .. }, w] => {
                        item_text.split(" of ").next() == canon(w.s).as_deref()
                    }
                    [] => connector == "each of which cost",
                    _ => return None,
                };
                if !unit && !after.is_empty() {
                    return None;
                }
                // An unquantified "a X that cost P" and explicit "N X for P"
                // are total transaction costs; a plural "that cost P" is ambiguous.
                if !unit && connector == "that cost" && !matches!(n.s, "a" | "an" | "one" | "1") {
                    return None;
                }
                (
                    item,
                    Some(m),
                    if unit { Kind::Purchase } else { Kind::Expense },
                )
            } else {
                (phrase(tail)?, None, Kind::Purchase)
            };
            out.push(Event {
                kind: event_kind,
                clause,
                source: span(g)?,
                actor: Some(a.span),
                owner: Some(who.clone()),
                cue: v.span,
                quantity: Some(n.span),
                item: Some(item),
                money,
                envelope: false,
            });
        }
        return Some(out);
    }
    let rest = if v.s == "started" {
        if rest.first()?.s != "with" {
            return None;
        }
        &rest[1..]
    } else {
        rest
    };
    let (m, k) = cash(rest)?;
    let tail = rest.get(k..)?;
    let item = if kind == Kind::Expense && !tail.is_empty() {
        if !matches!(tail[0].s, "on" | "for") {
            return None;
        }
        let skip = 1 + usize::from(
            tail.get(1)
                .is_some_and(|w| matches!(w.s, "a" | "an" | "the")),
        );
        Some(phrase(tail.get(skip..)?)?)
    } else {
        if kind == Kind::Opening {
            let text = p.get(cash_span(m)[1]..clause[1])?.trim();
            if !purpose(text) {
                return None;
            }
        } else if !tail.is_empty() {
            return None;
        }
        None
    };
    Some(vec![Event {
        kind,
        clause,
        source: clause,
        actor: Some(a.span),
        owner: Some(who),
        cue: v.span,
        quantity: None,
        item,
        money: Some(m),
        envelope: false,
    }])
}
fn price_clause(t: &[W<'_>], clause: Span) -> Option<Vec<Event>> {
    let mut groups = vec![];
    let mut at = 0;
    for j in 0..t.len() {
        if t[j].s == "and"
            && t.get(j + 1).is_some_and(|x| {
                matches!(
                    x.s.to_ascii_lowercase().as_str(),
                    "each" | "every" | "a" | "an"
                )
            })
        {
            groups.push(&t[at..j]);
            at = j + 1
        }
    }
    groups.push(&t[at..]);
    let mut out = vec![];
    for g in groups {
        if !matches!(
            g.first()?.s.to_ascii_lowercase().as_str(),
            "each" | "every" | "a" | "an"
        ) {
            return None;
        }
        let j = g
            .iter()
            .position(|w| matches!(w.s, "cost" | "costs" | "is" | "was"))?;
        let item = phrase(g.get(1..j)?)?;
        let (m, k) = cash(g.get(j + 1..)?)?;
        if j + 1 + k != g.len() {
            return None;
        }
        out.push(Event {
            kind: Kind::Price,
            clause,
            source: span(g)?,
            actor: None,
            owner: None,
            cue: g[j].span,
            quantity: None,
            item: Some(item),
            money: Some(m),
            envelope: false,
        });
    }
    Some(out)
}
fn envelope_clause(t: &[W<'_>], clause: Span) -> Option<Vec<Event>> {
    // Explicit shopping envelope, NOT a global zero balance. Its transfer
    // purpose and recipient role are preserved and checked separately.
    let [a, rel, v, rec, rest @ ..] = t else {
        return None;
    };
    let n = a.s.strip_suffix("'s").or_else(|| a.s.strip_suffix("’s"))?;
    if !person(n)
        || !matches!(
            rel.s,
            "mother"
                | "father"
                | "mom"
                | "dad"
                | "parent"
                | "grandfather"
                | "grandmother"
                | "uncle"
                | "aunt"
        )
        || v.s != "gave"
        || !matches!(rec.s, "him" | "her")
    {
        return None;
    }
    let (m, k) = cash(rest)?;
    let tail: Vec<_> = rest[k..].iter().map(|w| w.s).collect();
    if !matches!(
        tail.as_slice(),
        ["to", "go", "to", "the", "store"]
            | ["to", "spend", "at", "the", "store"]
            | ["for", "her" | "his", "birthday"]
            | ["to", "spend", "on", "basketball", "equipment"]
    ) {
        return None;
    }
    Some(vec![Event {
        kind: Kind::Opening,
        clause,
        source: clause,
        actor: Some(a.span),
        owner: Some(n.into()),
        cue: v.span,
        quantity: None,
        item: None,
        money: Some(m),
        envelope: true,
    }])
}
// Independent raw-source verification. The checker reads the whole clause
// through exact ordered spans, not the proposal's token sequence.
fn spaced(p: &str, a: usize, b: usize) -> bool {
    a < b
        && p.get(a..b)
            .is_some_and(|x| x.chars().all(char::is_whitespace))
}
fn cash_span(m: Money) -> Span {
    [m.number[0].min(m.unit[0]), m.number[1].max(m.unit[1])]
}
fn verify(p: &str, cl: Span, events: &[Event], last: Option<&str>) -> bool {
    if events.is_empty()
        || events
            .iter()
            .any(|e| e.clause != cl || e.source[0] < cl[0] || e.source[1] > cl[1])
    {
        return false;
    }
    let first = &events[0];
    let Some(full) = raw(p, cl) else { return false };
    if first.envelope {
        if events.len() != 1 || first.kind != Kind::Opening {
            return false;
        }
        let Some(a) = first.actor.and_then(|s| raw(p, s)) else {
            return false;
        };
        let Some(n) = a.strip_suffix("'s").or_else(|| a.strip_suffix("’s")) else {
            return false;
        };
        let Some(m) = first.money else { return false };
        let cs = cash_span(m);
        let Some(mid) = p.get(first.actor.unwrap()[1]..first.cue[0]).map(str::trim) else {
            return false;
        };
        let Some(rec) = p.get(first.cue[1]..cs[0]).map(str::trim) else {
            return false;
        };
        let Some(tail) = p.get(cs[1]..cl[1]).map(str::trim) else {
            return false;
        };
        return first.owner.as_deref() == Some(n)
            && person(n)
            && matches!(
                mid,
                "mother"
                    | "father"
                    | "mom"
                    | "dad"
                    | "parent"
                    | "grandfather"
                    | "grandmother"
                    | "uncle"
                    | "aunt"
            )
            && raw(p, first.cue) == Some("gave")
            && matches!(rec, "him" | "her")
            && matches!(
                tail,
                "to go to the store"
                    | "to spend at the store"
                    | "for her birthday"
                    | "for his birthday"
                    | "to spend on basketball equipment"
            )
            && currency(p, m).is_some();
    }
    if first.kind == Kind::Price {
        let mut prev = cl[0];
        for (i, e) in events.iter().enumerate() {
            if e.kind != Kind::Price || e.actor.is_some() || e.owner.is_some() {
                return false;
            }
            let (Some(item), Some(m)) = (e.item, e.money) else {
                return false;
            };
            let cs = cash_span(m);
            let Some(mark) = p.get(e.source[0]..item[0]).map(str::trim) else {
                return false;
            };
            if !matches!(
                mark.to_ascii_lowercase().as_str(),
                "each" | "every" | "a" | "an"
            ) || !spaced(p, item[1], e.cue[0])
                || !matches!(raw(p, e.cue), Some("cost" | "costs" | "is" | "was"))
                || !spaced(p, e.cue[1], cs[0])
                || cs[1] != e.source[1]
                || currency(p, m).is_none()
            {
                return false;
            }
            if i == 0 {
                if e.source[0] != prev {
                    return false;
                }
            } else if p
                .get(prev..e.source[0])
                .map(|s| s.trim_matches(|c: char| c.is_whitespace() || c == ','))
                != Some("and")
            {
                return false;
            }
            prev = e.source[1];
        }
        return prev == cl[1];
    }
    let Some(a) = first.actor else { return false };
    let Some(a_text) = raw(p, a) else {
        return false;
    };
    if (a[0] != cl[0] && p.get(cl[0]..a[0]).map(str::trim) != Some("If"))
        || !spaced(p, a[1], first.cue[0])
    {
        return false;
    }
    let expected_owner = if person(a_text) {
        Some(a_text)
    } else if pronoun(a_text) {
        last
    } else {
        None
    };
    if first.owner.as_deref() != expected_owner || expected_owner.is_none() {
        return false;
    }
    let Some(cue) = raw(p, first.cue) else {
        return false;
    };
    if !matches!(cue, "bought" | "buys" | "purchased") {
        if events.len() != 1 {
            return false;
        }
        let Some(m) = first.money else { return false };
        let cs = cash_span(m);
        let correct = matches!(
            (first.kind, cue),
            (Kind::Opening, "has" | "had" | "started")
                | (Kind::Expense, "spent" | "spends" | "paid" | "pays")
                | (Kind::Gain, "earned" | "received" | "got")
        );
        let gap = p.get(first.cue[1]..cs[0]).map(str::trim);
        return correct
            && currency(p, m).is_some()
            && (if first.kind == Kind::Opening {
                p.get(cs[1]..cl[1]).is_some_and(|s| purpose(s.trim()))
            } else if first.kind == Kind::Expense && first.item.is_some() {
                let item = first.item.unwrap();
                p.get(cs[1]..item[0]).is_some_and(|s| {
                    matches!(
                        s.trim(),
                        "on" | "for" | "on a" | "on an" | "on the" | "for a" | "for an" | "for the"
                    )
                }) && item[1] == cl[1]
                    && raw(p, item).and_then(canon).is_some()
            } else {
                cs[1] == cl[1]
            })
            && (if cue == "started" {
                gap == Some("with")
            } else {
                gap == Some("")
            })
            && full.len() == cl[1] - cl[0];
    }
    if !matches!(cue, "bought" | "buys" | "purchased") {
        return false;
    }
    let mut prev = first.cue[1];
    for (i, e) in events.iter().enumerate() {
        if !matches!(e.kind, Kind::Purchase | Kind::Expense)
            || e.actor != first.actor
            || e.owner != first.owner
            || e.cue != first.cue
        {
            return false;
        }
        let (Some(n), Some(item)) = (e.quantity, e.item) else {
            return false;
        };
        if e.source[0] != n[0]
            || !raw(p, n).is_some_and(countish)
            || !spaced(p, n[1], item[0])
            || raw(p, item).and_then(canon).is_none()
        {
            return false;
        }
        if i == 0 {
            if !spaced(p, prev, e.source[0]) {
                return false;
            }
        } else if !p
            .get(prev..e.source[0])
            .is_some_and(|s| s.trim() == " and".trim() || s.trim() == "," || s.trim() == ", and")
        {
            return false;
        }
        if let Some(m) = e.money {
            let cs = cash_span(m);
            let connector = p.get(item[1]..cs[0]).map(str::trim);
            let tail = p.get(cs[1]..e.source[1]).map(str::trim);
            let item_text = raw(p, item).and_then(canon).unwrap_or_default();
            let conn = connector.map(|s| s.trim_start_matches(',').trim());
            let unit = tail == Some("each")
                || tail.is_some_and(|s| {
                    s.strip_prefix("a ")
                        .or_else(|| s.strip_prefix("an "))
                        .and_then(canon)
                        .as_deref()
                        == item_text.split(" of ").next()
                })
                || conn.is_some_and(|s| matches!(s, "each of which cost" | "each of which costs"));
            if !matches!(
                conn,
                Some(
                    "at" | "for"
                        | "that cost"
                        | "that costs"
                        | "each of which cost"
                        | "each of which costs"
                )
            ) || currency(p, m).is_none()
            {
                return false;
            }
            if e.kind == Kind::Purchase && !unit {
                return false;
            }
            if e.kind == Kind::Expense
                && (unit
                    || tail != Some("")
                    || conn.is_some_and(|s| s.starts_with("that"))
                        && !raw(p, n).is_some_and(|x| matches!(x, "a" | "an" | "one" | "1")))
            {
                return false;
            }
        } else if e.kind != Kind::Purchase || item[1] != e.source[1] {
            return false;
        }
        prev = e.source[1];
    }
    prev == cl[1]
}
#[derive(Debug)]
struct Goal {
    role: Role,
    owner: Option<String>,
    item: Option<String>,
}
fn goal(q: &str) -> Option<Goal> {
    let t = tokens(q, 0);
    if t.len() < 5 || !t[0].s.eq_ignore_ascii_case("how") || t[1].s != "much" {
        return None;
    }
    let mut j = 2 + usize::from(t.get(2).is_some_and(|x| x.s == "money"));
    if matches!(
        t.get(j..j + 2),
        Some([
            W { s: "in", .. },
            W {
                s: "dollars" | "euros",
                ..
            }
        ])
    ) {
        j += 2;
    }
    let aux = t.get(j)?.s;
    let a = t.get(j + 1)?.s;
    let owner = if person(a) {
        Some(a.to_owned())
    } else if pronoun(a) {
        None
    } else {
        return None;
    };
    let tail = &t[j + 2..];
    if matches!(aux, "does" | "did" | "will")
        && matches!(
            tail,
            [W { s: "have", .. }, W { s: "left", .. }]
                | [W { s: "have", .. }, W { s: "remaining", .. }]
                | [
                    W { s: "have", .. },
                    W { s: "left", .. },
                    W {
                        s: "now" | "over",
                        ..
                    }
                ]
        )
    {
        return Some(Goal {
            role: Role::ClosingBalance,
            owner,
            item: None,
        });
    }
    if matches!(aux, "did" | "does" | "will")
        && tail.len() >= 3
        && tail[0].s == "spend"
        && tail[1].s == "on"
    {
        let x = phrase(&tail[2..])?;
        return Some(Goal {
            role: Role::ExpenseSubtotal,
            owner,
            item: canon(raw(q, x)?),
        });
    }
    None
}
fn leaf(nodes: &mut Vec<ProgramNode>, s: GroundedScalar) -> usize {
    let i = nodes.len();
    nodes.push(ProgramNode::Source { scalar: s });
    i
}
fn op(nodes: &mut Vec<ProgramNode>, op: Op, a: usize, b: usize) -> usize {
    let i = nodes.len();
    nodes.push(ProgramNode::Binary {
        op,
        left: a,
        right: b,
    });
    i
}
fn append(nodes: &mut Vec<ProgramNode>, sub: &GroundedProgram) -> usize {
    let off = nodes.len();
    for n in &sub.nodes {
        nodes.push(match *n {
            ProgramNode::Source { scalar } => ProgramNode::Source { scalar },
            ProgramNode::Binary { op, left, right } => ProgramNode::Binary {
                op,
                left: left + off,
                right: right + off,
            },
            ProgramNode::Neg { input } => ProgramNode::Neg { input: input + off },
        })
    }
    off + sub.root
}
fn obligation(
    event: Option<usize>,
    role: Role,
    state: State,
    evidence: Vec<Span>,
    reason: &'static str,
) -> Obligation {
    Obligation {
        event,
        role,
        state,
        evidence,
        reason,
    }
}
pub fn inspect(q: &str, p: &str) -> Report {
    let mut r = Report::new();
    if q.len() + p.len() > 8192 {
        return r;
    }
    let Some(g) = goal(q) else { return r };
    r.goal_role = Some(g.role);
    r.goal_item = g.item.clone();
    let Some(chunks) = chunks(p) else {
        r.status = "unread_source";
        return r;
    };
    let mut last: Option<String> = None;
    let mut owners = BTreeSet::new();
    let mut unread = vec![];
    for cl in chunks {
        let t = tokens(raw(p, cl).unwrap_or(""), cl[0]);
        let proposed = price_clause(&t, cl)
            .or_else(|| envelope_clause(&t, cl))
            .or_else(|| actor_clause(p, &t, cl, last.as_deref()));
        if let Some(es) = proposed.filter(|e| verify(p, cl, e, last.as_deref())) {
            if let Some(o) = es.first().and_then(|e| e.owner.clone()) {
                owners.insert(o.clone());
                last = if owners.len() == 1 { Some(o) } else { None }
            }
            r.events.extend(es)
        } else {
            unread.push(cl);
            last = None;
        }
        if r.events.len() > 32 {
            r.status = "budget";
            return r;
        }
    }
    let who = if let Some(a) = g.owner {
        a
    } else if owners.len() == 1 {
        owners.iter().next().unwrap().clone()
    } else {
        r.status = "unresolved_goal_owner";
        return r;
    };
    r.goal_owner = Some(who.clone());
    let mut prices = BTreeMap::<String, Vec<(usize, Money)>>::new();
    for (i, e) in r.events.iter().enumerate() {
        if e.kind == Kind::Price {
            if let (Some(k), Some(m)) = (e.item.and_then(|x| raw(p, x)).and_then(canon), e.money) {
                prices.entry(k).or_default().push((i, m));
            }
        }
    }
    let mut openings = vec![];
    let mut changes = vec![];
    let mut used_prices = BTreeSet::new();
    let mut currency_kinds = BTreeSet::new();
    let mut open = false;
    for cl in unread {
        r.obligations.push(obligation(
            None,
            g.role,
            State::Open,
            vec![cl],
            "unread clause relevance unresolved",
        ));
        open = true;
    }
    // Each product remains a distinct typed subgoal. Closing balance requires
    // explicit opening and every in-scope expense/income; subtotal is different.
    for (i, e) in r.events.iter().enumerate() {
        if e.kind == Kind::Price {
            continue;
        }
        let role = match e.kind {
            Kind::Opening => Role::OpeningBalance,
            Kind::Gain => Role::Income,
            _ => Role::Expense,
        };
        if e.owner.as_deref() != Some(&who) {
            r.obligations.push(obligation(
                Some(i),
                role,
                State::IrrelevantUnderScope,
                vec![e.source, e.actor.unwrap()],
                "explicit distinct actor; no cross-actor transfer in this closed clause",
            ));
            continue;
        }
        if g.role == Role::ExpenseSubtotal
            && e.kind != Kind::Purchase
            && !(e.kind == Kind::Expense && e.item.is_some())
        {
            if matches!(e.kind, Kind::Opening | Kind::Gain) {
                r.obligations.push(obligation(
                    Some(i),
                    role,
                    State::IrrelevantUnderScope,
                    vec![e.source],
                    "subtotal does not require opening or income",
                ));
                continue;
            }
            r.obligations.push(obligation(
                Some(i),
                role,
                State::Open,
                vec![e.source],
                "direct expense item unspecified",
            ));
            open = true;
            continue;
        }
        let item = e.item.and_then(|s| raw(p, s)).and_then(canon);
        if let Some(key) = &g.item {
            if item.as_ref() != Some(key) {
                r.obligations.push(obligation(
                    Some(i),
                    role,
                    State::IrrelevantUnderScope,
                    vec![e.source, e.item.unwrap()],
                    "different explicit purchase item",
                ));
                continue;
            }
        }
        let mut ids = vec![i];
        let mut src = vec![e.source];
        let mut nodes = vec![];
        let root = if e.kind == Kind::Purchase {
            let Some(q) = e.quantity.and_then(|x| count_source(p, x)) else {
                open = true;
                continue;
            };
            let price = if let Some(m) = e.money {
                Some(m)
            } else {
                item.as_ref().and_then(|k| prices.get(k)).and_then(|v| {
                    if v.len() == 1 {
                        let (j, m) = v[0];
                        used_prices.insert(j);
                        ids.push(j);
                        src.push(r.events[j].source);
                        Some(m)
                    } else {
                        None
                    }
                })
            };
            let Some(m) = price else {
                r.obligations.push(obligation(
                    Some(i),
                    Role::Expense,
                    State::Open,
                    src,
                    "unit price missing or conflicting",
                ));
                open = true;
                continue;
            };
            let Some(c) = currency(p, m) else {
                open = true;
                continue;
            };
            currency_kinds.insert(c);
            let Some(price) = money_source(p, m) else {
                open = true;
                continue;
            };
            let a = leaf(&mut nodes, q);
            let b = leaf(&mut nodes, price);
            op(&mut nodes, Op::Mul, a, b)
        } else {
            let Some(m) = e.money else {
                open = true;
                continue;
            };
            let Some(c) = currency(p, m) else {
                open = true;
                continue;
            };
            currency_kinds.insert(c);
            let Some(n) = money_source(p, m) else {
                open = true;
                continue;
            };
            leaf(&mut nodes, n)
        };
        let pg = GroundedProgram {
            french: false,
            nodes,
            root,
        };
        let Ok(cert) = pg.solve(q, p) else {
            open = true;
            continue;
        };
        if pg.verify(q, p, &cert).is_err() {
            open = true;
            continue;
        }
        let value = cert.values[root].value.clone();
        let sub = r.subprograms.len();
        r.subprograms.push(Subprogram {
            result_role: role,
            owner: who.clone(),
            item,
            event_ids: ids,
            source_ids: src.clone(),
            program: pg,
            certificate: cert,
            value,
            admissible: false,
        });
        r.obligations.push(obligation(
            Some(i),
            role,
            State::Verified,
            src,
            "source-bound local role and exact arithmetic checked",
        ));
        if role == Role::OpeningBalance {
            openings.push(sub)
        } else {
            changes.push(sub)
        }
    }
    for (i, e) in r.events.iter().enumerate() {
        if e.kind == Kind::Price && !used_prices.contains(&i) {
            // Price declarations for explicitly different item types do not affect a known subtotal;
            // for closing balance, an unmatched price is open (might denote missing purchase).
            let irrelevant = g.item.as_ref().is_some_and(|k| {
                e.item.and_then(|x| raw(p, x)).and_then(canon).as_ref() != Some(k)
            });
            r.obligations.push(obligation(
                Some(i),
                Role::Expense,
                if irrelevant {
                    State::IrrelevantUnderScope
                } else {
                    State::Open
                },
                vec![e.source],
                if irrelevant {
                    "price for explicitly different subtotal item"
                } else {
                    "unmatched price declaration"
                },
            ));
            if !irrelevant {
                open = true
            }
        }
    }
    if currency_kinds.len() != 1 {
        r.obligations.push(obligation(
            None,
            g.role,
            State::Conflicting,
            vec![],
            "currency not uniquely established",
        ));
        open = true
    }
    if g.role == Role::ClosingBalance && openings.len() != 1 {
        r.obligations.push(obligation(
            None,
            Role::OpeningBalance,
            State::Open,
            vec![],
            "opening missing or multiple",
        ));
        open = true
    }
    if changes.is_empty() {
        r.obligations.push(obligation(
            None,
            g.role,
            State::Open,
            vec![],
            "no matching expense or change",
        ));
        open = true
    }
    // Closing sequence cannot use an opening occurring after a change.
    if g.role == Role::ClosingBalance
        && openings.len() == 1
        && changes
            .iter()
            .any(|x| r.subprograms[*x].event_ids[0] < r.subprograms[openings[0]].event_ids[0])
    {
        r.obligations.push(obligation(
            None,
            g.role,
            State::Conflicting,
            vec![],
            "opening is not before all changes",
        ));
        open = true
    }
    if open {
        r.status = "open_obligations";
        return r;
    }
    let mut nodes = vec![];
    let (mut root, start) = if g.role == Role::ClosingBalance {
        (append(&mut nodes, &r.subprograms[openings[0]].program), 0)
    } else {
        (append(&mut nodes, &r.subprograms[changes[0]].program), 1)
    };
    for &i in &changes[start..] {
        let sub = &r.subprograms[i];
        let b = append(&mut nodes, &sub.program);
        root = op(
            &mut nodes,
            if g.role == Role::ClosingBalance && sub.result_role == Role::Expense {
                Op::Sub
            } else {
                Op::Add
            },
            root,
            b,
        );
    }
    let pg = GroundedProgram {
        french: false,
        nodes,
        root,
    };
    let Ok(cert) = pg.solve(q, p) else {
        r.status = "arithmetic_refusal";
        return r;
    };
    if pg.verify(q, p, &cert).is_err() {
        r.status = "proof_refusal";
        return r;
    }
    r.status = "closed_source_obligations";
    r.answer = Some(cert.values[root].value.clone());
    r.certificate = Some(cert);
    r.program = Some(pg);
    r
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn coincidence_is_not_balance() {
        let q = "How much does Ada have left?";
        let p="Ada had $56. She bought two books at $7 each and four notebooks at $7 each. Bea spent $9.";
        let r = inspect(q, p);
        assert_eq!(r.answer.as_deref(), Some("14"));
        assert_eq!(r.subprograms.len(), 3);
        assert!(r
            .obligations
            .iter()
            .any(|o| o.state == State::IrrelevantUnderScope));
        let p="Ada had $56. She bought two books at $7 each and four notebooks at $6 each. Bea spent $9.";
        assert_eq!(inspect(q, p).answer.as_deref(), Some("18"));
        assert_eq!(
            inspect("How much did Ada spend on books?", p)
                .answer
                .as_deref(),
            Some("14")
        );
        let p = "Ada had $56. She bought two books at $7 each and notebooks at $7 each.";
        let r = inspect(q, p);
        assert!(r.answer.is_none());
        assert!(r.obligations.iter().any(|o| o.state == State::Open));
    }
    #[test]
    fn separated_prices_and_explicit_budget() {
        let p="Ada's mother gave her $56 to go to the store. Ada bought seven notebooks and two books. Each notebook costs $4 and each book costs $7.";
        let r = inspect("How much money does Ada have left?", p);
        assert_eq!(r.answer.as_deref(), Some("14"));
        assert!(!r.admissible);
    }
    #[test]
    fn total_and_unit_price_distinct() {
        let q = "How much money in dollars does Ada have left?";
        let p="Ada has $30 to spend. She buys two books that cost $4 each, a hat for $5, and a bag that cost $3.";
        assert_eq!(inspect(q, p).answer.as_deref(), Some("14"));
        let p = "Ada has $30. She bought two books that cost $4.";
        assert!(inspect(q, p).answer.is_none());
        let p = "Ada has $30. She bought two books for $4.";
        assert_eq!(inspect(q, p).answer.as_deref(), Some("26"));
    }
    #[test]
    fn reject_conflicting_and_unknown_scope() {
        let q = "How much does Ada have left?";
        for p in [
            "Ada had $56. She bought two books. Each book costs $7. Each book costs $8.",
            "Ada had $56. She bought two books at $7 each. She lost some money.",
            "Ada bought two books at $7 each.",
            "Ada had $56. She bought two books at €7 each.",
            "Ada had $56. Bea gave Ada $9. Ada bought two books at $7 each.",
        ] {
            assert!(inspect(q, p).answer.is_none(), "{p}");
        }
    }
}

/// Exact source-occurrence and operator signature, not numeric equality.
fn source_key(s: ScalarSource) -> Option<String> {
    let e = match s {
        ScalarSource::Number { number }
        | ScalarSource::Measure { number, .. }
        | ScalarSource::Count { number, .. } => number,
        ScalarSource::NumberWord { word } => word,
        _ => return None,
    };
    Some(format!("{}:{}:{}", e.question, e.start, e.end))
}
fn signature(g: &GroundedProgram) -> Option<String> {
    let mut keys: Vec<String> = vec![];
    for (i, n) in g.nodes.iter().enumerate() {
        let key = match *n {
            ProgramNode::Source { scalar } => {
                if scalar.negate {
                    return None;
                }
                source_key(scalar.source)?
            }
            ProgramNode::Binary { op, left, right } => {
                if left >= i || right >= i {
                    return None;
                }
                let (mut a, mut b) = (keys[left].as_str(), keys[right].as_str());
                if matches!(op, Op::Add | Op::Mul) && a > b {
                    std::mem::swap(&mut a, &mut b)
                }
                format!("{op:?}({a},{b})")
            }
            ProgramNode::Neg { .. } => return None,
        };
        keys.push(key);
    }
    keys.get(g.root).cloned()
}
#[derive(Debug, Serialize)]
pub struct BoundSubgoal {
    candidate: usize,
    subprogram_index: usize,
    role: Role,
    owner: String,
    item: Option<String>,
    event_ids: Vec<usize>,
    source_ids: Vec<Span>,
    program: GroundedProgram,
    certificate: ProgramCertificate,
    open_obligations: usize,
    admissible: bool,
}
/// Independently witnessed target role determines which typed subprogram
/// can reuse a proposed arithmetic path. Do not equate complete answers
/// with matched local expenses. The typed witness (including currency) is
/// authoritative; the path's raw numeric certificate is never substituted.
pub fn rebind(
    q: &str,
    p: &str,
    candidates: &[(GroundedProgram, ProgramCertificate)],
) -> (Report, Vec<BoundSubgoal>) {
    let mut r = inspect(q, p);
    let mut matched = vec![];
    let open = r
        .obligations
        .iter()
        .filter(|o| matches!(o.state, State::Open | State::Conflicting))
        .count();
    for (i, (program, certificate)) in candidates.iter().enumerate() {
        if program.verify(q, p, certificate).is_err() {
            continue;
        }
        let Some(k) = signature(program) else {
            continue;
        };
        let same: Vec<_> = r
            .subprograms
            .iter()
            .enumerate()
            .filter(|(_, s)| signature(&s.program).as_ref() == Some(&k))
            .collect();
        if let [(subprogram_index, s)] = same.as_slice() {
            if s.program.verify(q, p, &s.certificate).is_ok() {
                matched.push(BoundSubgoal {
                    candidate: i,
                    subprogram_index: *subprogram_index,
                    role: s.result_role,
                    owner: s.owner.clone(),
                    item: s.item.clone(),
                    event_ids: s.event_ids.clone(),
                    source_ids: s.source_ids.clone(),
                    program: s.program.clone(),
                    certificate: s.certificate.clone(),
                    open_obligations: open,
                    admissible: false,
                });
            }
        }
    }
    if r.status == "closed_source_obligations" && !matched.is_empty() {
        let mut selected = BTreeMap::new();
        for m in &matched {
            selected.entry(m.subprogram_index).or_insert(&m.program);
        }
        let opening: Vec<_> = r
            .subprograms
            .iter()
            .enumerate()
            .filter(|(_, s)| s.result_role == Role::OpeningBalance)
            .map(|(i, _)| i)
            .collect();
        let changes: Vec<_> = r
            .subprograms
            .iter()
            .enumerate()
            .filter(|(_, s)| s.result_role != Role::OpeningBalance)
            .map(|(i, _)| i)
            .collect();
        let part = |i: usize| {
            selected
                .get(&i)
                .copied()
                .unwrap_or(&r.subprograms[i].program)
        };
        let mut nodes = vec![];
        let (mut root, start) = if r.goal_role == Some(Role::ClosingBalance) {
            (append(&mut nodes, part(opening[0])), 0)
        } else {
            (append(&mut nodes, part(changes[0])), 1)
        };
        for &i in &changes[start..] {
            let b = append(&mut nodes, part(i));
            root = op(
                &mut nodes,
                if r.goal_role == Some(Role::ClosingBalance)
                    && r.subprograms[i].result_role == Role::Expense
                {
                    Op::Sub
                } else {
                    Op::Add
                },
                root,
                b,
            );
        }
        let composed = GroundedProgram {
            french: false,
            nodes,
            root,
        };
        let replay = composed
            .solve(q, p)
            .ok()
            .filter(|c| composed.verify(q, p, c).is_ok());
        if let Some(c) = replay.filter(|c| {
            r.certificate
                .as_ref()
                .is_some_and(|prior| prior.program_sha256 == c.program_sha256)
        }) {
            r.program = Some(composed);
            r.certificate = Some(c);
        } else {
            r.status = "handoff_recomposition_conflict";
            r.program = None;
            r.certificate = None;
            r.answer = None;
        }
    }
    (r, matched)
}
#[cfg(test)]
mod handoff_tests {
    use super::*;
    #[test]
    fn raw_rate_rebinds_to_expense_not_balance() {
        let q = "How much does Ada have left?";
        let p="Ada had $56. She bought two books at $7 each and four notebooks at $7 each. Bea spent $9.";
        let r = inspect(q, p);
        let sub = &r.subprograms[1];
        let mut raw = sub.program.clone();
        for n in &mut raw.nodes {
            if let ProgramNode::Source { scalar } = n {
                if let ScalarSource::Measure { number, .. } = scalar.source {
                    scalar.source = ScalarSource::Number { number };
                }
            }
        }
        let cert = raw.solve(q, p).unwrap();
        assert_eq!(cert.values[raw.root].value, "14");
        let (report, matched) = rebind(q, p, &[(raw, cert)]);
        assert_eq!(matched.len(), 1);
        assert_eq!(matched[0].role, Role::Expense);
        assert_eq!(report.answer.as_deref(), Some("14"));
        assert!(!matched[0].event_ids.is_empty());
        assert!(!matched[0].admissible);
    }
}

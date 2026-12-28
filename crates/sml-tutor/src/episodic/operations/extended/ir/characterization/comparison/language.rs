//! Lexical observations, learned edge votes, and a separate closed
//! comparison witness. The same bytes must survive both readings.
use super::binding::{people, Route};
use super::{solve::Amount, Fact, Mode, Model, Plan, Refusal, Relation, Source, Span, Target};
use crate::episodic::{
    operations::extended::{scan, N},
    quantity,
};
use std::collections::BTreeSet;

type Result<T> = std::result::Result<T, Refusal>;

fn at(s: &str, part: &str, source: Source) -> Span {
    let start = part.as_ptr() as usize - s.as_ptr() as usize;
    Span {
        source,
        start,
        end: start + part.len(),
    }
}
pub(super) fn join<'a>(s: &'a str, words: &[&str]) -> Result<&'a str> {
    let a = words.first().ok_or(Refusal::Missing)?;
    let b = words.last().ok_or(Refusal::Missing)?;
    let offset = |w: &str| w.as_ptr() as usize - s.as_ptr() as usize;
    s.get(offset(a)..offset(b) + b.len()).ok_or(Refusal::Source)
}
fn phrase(words: &[&str]) -> String {
    words.join(" ").to_lowercase()
}
pub(super) fn proper(x: &str) -> bool {
    x.len() <= 48
        && x.starts_with(char::is_uppercase)
        && x.chars().all(char::is_alphabetic)
        && !matches!(
            x,
            "He" | "She"
                | "It"
                | "They"
                | "We"
                | "You"
                | "There"
                | "Someone"
                | "Each"
                | "Every"
                | "Nobody"
                | "Everyone"
                | "That"
                | "This"
                | "The"
                | "One"
                | "Some"
                | "Another"
                | "Her"
                | "His"
                | "Their"
                | "Who"
                | "Both"
                | "All"
                | "How"
                | "If"
                | "When"
                | "A"
                | "An"
        )
}

// Retain a local cue and the kind of magnitude, never the number, name,
// answer, sentence identity or position in the graph.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Cue {
    relation: String,
    percent: bool,
    ratio: bool,
}
pub(super) fn cue(s: &str) -> Result<Cue> {
    let words: Vec<_> = s.split_whitespace().collect();
    if words.len() < 3 || words.len() > 32 {
        return Err(Refusal::Source);
    }
    local(&words[2..])
}
fn local(words: &[&str]) -> Result<Cue> {
    let n = words.first().ok_or(Refusal::Missing)?.to_lowercase();
    let mut tail = &words[1..];
    let percent = n.ends_with('%') || tail.first() == Some(&"percent");
    if tail.first() == Some(&"percent") {
        tail = &tail[1..]
    }
    let ratio = n.contains('/') || n == "half" || n.starts_with("one-");
    let relation = if matches!(n.as_str(), "double" | "twice" | "triple") {
        n
    } else {
        tail.first()
            .filter(|w| matches!(**w, "times" | "more" | "less" | "fewer"))
            .copied()
            .unwrap_or("")
            .into()
    };
    Ok(Cue {
        relation,
        percent,
        ratio,
    })
}

pub(super) fn normalized_verb(w: &str) -> Option<&'static str> {
    Some(match w {
        "has" | "have" | "owns" | "own" => "own",
        "had" | "owned" => "owned",
        "made" | "makes" | "make" => "make",
        "bought" | "buys" | "buy" => "buy",
        "grew" | "grows" | "grow" => "grow",
        "sold" | "sells" | "sell" => "sell",
        "picked" | "picks" | "pick" => "pick",
        "read" | "reads" => "read",
        "earned" | "earns" | "earn" => "earn",
        "collected" | "collects" | "collect" => "collect",
        "scored" | "scores" | "score" => "score",
        "caught" | "catches" | "catch" => "catch",
        "found" | "finds" | "find" => "find",
        "ate" | "eats" | "eat" => "eat",
        "baked" | "bakes" | "bake" => "bake",
        "ran" | "runs" | "run" => "run",
        "drew" | "draws" | "draw" => "draw",
        _ => return None,
    })
}

fn clauses<'a>(q: &'a str, p: &'a str) -> Result<(&'a str, Vec<(&'a str, Source)>)> {
    super::super::super::source_bounds(q, p).map_err(|_| Refusal::Source)?;
    let query = q.trim().strip_suffix('?').ok_or(Refusal::Missing)?;
    let lower = query.to_ascii_lowercase();
    let start = lower.find("how many ").ok_or(Refusal::Unsupported)?;
    let end = lower[start..]
        .find(" if ")
        .map_or(query.len(), |i| start + i);
    let mut rows = Vec::new();
    let mut split = |s: &'a str, source| {
        for part in s.split(['.', ',', ';']) {
            for row in part
                .split(" and ")
                .flat_map(|x| x.split(" while "))
                .flat_map(|x| x.split(" but "))
            {
                let mut row = row.trim();
                for prefix in ["If ", "if ", "and ", "but ", "while "] {
                    if let Some(rest) = row.strip_prefix(prefix) {
                        row = rest.trim()
                    }
                }
                if !row.is_empty() {
                    rows.push((row, source))
                }
            }
        }
    };
    split(p, Source::Passage);
    if start > 0 {
        let prefix = query[..start].trim();
        if !prefix.starts_with("If ") {
            return Err(Refusal::Unsupported);
        }
        split(prefix, Source::Question)
    }
    if end < query.len() {
        split(&query[end..], Source::Question)
    }
    if !(2..=12).contains(&rows.len()) {
        return Err(Refusal::Missing);
    }
    Ok((query[start..end].trim_end().trim_end_matches(','), rows))
}

fn actors(words: &[&str], names: &BTreeSet<String>, total: bool) -> Result<Vec<String>> {
    if words == ["they"] && total {
        return Ok(names.iter().cloned().collect());
    }
    let mut result = vec![];
    for (i, w) in words.iter().enumerate() {
        if i % 2 == 1 {
            if *w != "and" {
                return Err(Refusal::Unsupported);
            }
        } else if names.contains(*w) && !result.iter().any(|a| a == w) {
            result.push(w.to_string())
        } else {
            return Err(Refusal::Ambiguous);
        }
    }
    if words.len() % 2 == 0 {
        return Err(Refusal::Missing);
    }
    Ok(result)
}
pub(super) fn object(words: &[&str]) -> Result<()> {
    if words.is_empty()
        || words.len() > 3
        || words.iter().any(|s| {
            s.len() > 40
                || !s.chars().all(char::is_alphabetic)
                || quantity::word(&s.to_lowercase())
                || matches!(
                    *s,
                    "more"
                        | "less"
                        | "fewer"
                        | "than"
                        | "as"
                        | "twice"
                        | "half"
                        | "not"
                        | "about"
                        | "some"
                        | "each"
                        | "every"
                        | "any"
                        | "of"
                        | "times"
                        | "only"
                        | "other"
                        | "per"
                        | "are"
                        | "and"
                        | "or"
                        | "left"
                        | "remaining"
                        | "new"
                        | "additional"
                        | "total"
                        | "together"
                        | "all"
                        | "now"
                        | "percent"
                        | "extra"
                        | "almost"
                        | "another"
                )
        })
    {
        return Err(Refusal::Dimension);
    }
    Ok(())
}

fn target(
    route: Route,
    q: &str,
    raw: &str,
    names: &BTreeSet<String>,
    action: &str,
    facts: &[Fact],
) -> Result<Target> {
    let expanded = route == Route::People;
    let w = if expanded {
        people::tokens(raw)?
    } else {
        raw.split_whitespace().collect()
    };
    let actors = |words: &[&str], names: &BTreeSet<String>, total| {
        if expanded {
            people::actors(words, names, total)
        } else {
            actors(words, names, total)
        }
    };
    let mut terms = w.get(2..).ok_or(Refusal::Source)?;
    let mut total = false;
    for suffix in [
        &["in", "all"][..],
        &["in", "total"],
        &["together"],
        &["altogether"],
        &["combined"],
    ] {
        if let Some(t) = terms.strip_suffix(suffix) {
            terms = t;
            total = true;
            break;
        }
    }
    if let Some(t) = terms.strip_prefix(&["total"]) {
        terms = t;
        total = true
    }
    let diff = matches!(terms.first(), Some(&"more" | &"fewer" | &"less"));
    let reverse = diff && terms[0] != "more";
    if diff {
        terms = &terms[1..]
    }
    let pos = terms
        .iter()
        .position(|x| matches!(*x, "do" | "does" | "did"))
        .ok_or(Refusal::Missing)?;
    if (action == "owned" && terms[pos] != "did") || (action == "own" && terms[pos] == "did") {
        return Err(Refusal::Conflict);
    }
    let noun = &terms[..pos];
    let item = if noun.is_empty() {
        facts
            .iter()
            .find_map(|f| f.object)
            .ok_or(Refusal::Missing)?
    } else {
        if route != Route::Pairs || !people::paired_object(noun) {
            object(noun)?;
        }
        at(q, join(q, noun)?, Source::Question)
    };
    let mut subject = &terms[pos + 1..];
    let mut other = None;
    if diff {
        if total {
            return Err(Refusal::Ambiguous);
        }
        let (split, width) = if let Some(i) = subject.iter().position(|&s| s == "than") {
            (i, 1)
        } else if expanded {
            (
                subject
                    .windows(2)
                    .position(|w| w == ["compared", "to"])
                    .ok_or(Refusal::Unsupported)?,
                2,
            )
        } else {
            return Err(Refusal::Unsupported);
        };
        other = Some(actors(&subject[split + width..], names, false)?);
        subject = &subject[..split];
        if subject.last() == Some(&"more") && !reverse {
            subject = &subject[..subject.len() - 1]
        }
    }
    let (verb, owners) = subject.split_last().ok_or(Refusal::Missing)?;
    let v = normalized_verb(verb).ok_or(Refusal::Unsupported)?;
    if v != action && !(v == "own" && action == "owned" && terms[pos] == "did") {
        return Err(Refusal::Conflict);
    }
    let mut cardinality = None;
    let mut accounts = match owners {
        ["the" | "these", n, "of", "them"]
        | ["these" | "the", n, "girls" | "boys" | "children" | "people" | "friends"]
            if !diff =>
        {
            cardinality = Some(at(q, n, Source::Question));
            names.iter().cloned().collect()
        }
        ["they"] | ["the", "boys" | "girls" | "children" | "friends" | "people"]
            if !diff && total =>
        {
            names.iter().cloned().collect()
        }
        _ => actors(owners, names, total)?,
    };
    if let Some(other) = other {
        if accounts.len() != 1 || other.len() != 1 || accounts == other {
            return Err(Refusal::Ambiguous);
        }
        accounts.extend(other);
        if reverse {
            accounts.reverse()
        }
    }
    if accounts.is_empty()
        || (accounts.len() > 1 && !diff && !total && cardinality.is_none())
        || (accounts.len() == 1 && total && names.len() > 1)
    {
        return Err(Refusal::Ambiguous);
    }
    Ok(Target {
        question: at(q, raw, Source::Question),
        item,
        accounts,
        difference: diff,
        cardinality,
    })
}

type Parts<'a> = (&'a str, &'a str, Option<&'a str>, Option<&'a str>);
fn statement<'a>(
    row: &'a str,
    w: &[&'a str],
    role: Relation,
    compound: bool,
    route: Route,
) -> Result<Parts<'a>> {
    let who = w.first().copied().ok_or(Refusal::Missing)?;
    let skip = if compound { 5 } else { 2 };
    let [number, rest @ ..] = w.get(skip..).ok_or(Refusal::Missing)? else {
        return Err(Refusal::Missing);
    };
    let mut tail = rest.strip_prefix(&["percent"]).unwrap_or(rest);
    let mut reference = None;
    if role != Relation::Stock {
        if tail
            .last()
            .is_some_and(|s| matches!(*s, "does" | "did" | "has" | "had"))
            && tail.len() >= 3
            && matches!(tail[tail.len() - 3], "as" | "than")
        {
            tail = &tail[..tail.len() - 1];
        }
        if role == Relation::Scale {
            tail = tail.strip_prefix(&["times"]).unwrap_or(tail);
            if let Some(t) = tail
                .strip_prefix(&["as", "many"])
                .or_else(|| tail.strip_prefix(&["as", "much"]))
            {
                let [middle @ .., "as", person] = t else {
                    return Err(Refusal::Missing);
                };
                tail = middle;
                reference = Some(*person);
            } else if let Some(t) = tail.strip_prefix(&["the", "number", "of"]) {
                match t {
                    [middle @ .., "as", person] => {
                        tail = middle;
                        reference = Some(*person)
                    }
                    [middle @ .., person, verb] if normalized_verb(verb).is_some() => {
                        tail = middle;
                        reference = Some(*person)
                    }
                    _ => return Err(Refusal::Missing),
                }
            } else {
                return Err(Refusal::Unsupported);
            }
        } else {
            let (middle, person) = match tail {
                ["more" | "fewer" | "less", middle @ .., "than", "his" | "her" | "their", "brother" | "sister" | "friend" | "cousin", person]
                | ["more" | "fewer" | "less", middle @ .., "than", person] => (middle, person),
                _ => return Err(Refusal::Unsupported),
            };
            tail = middle;
            reference = Some(*person)
        }
    }
    let noun = if tail.is_empty() && reference.is_some() {
        None
    } else {
        if route != Route::Pairs || !people::paired_object(tail) {
            object(tail)?;
        }
        Some(join(row, tail)?)
    };
    Ok((who, number, noun, reference))
}

pub(super) fn read(model: &Model, q: &str, p: &str, mode: Mode) -> Result<(Vec<Fact>, Target)> {
    read_with(model, q, p, mode, Route::Prior)
}
type Parsed<'a> = (&'a str, Vec<(&'a str, Source)>, Option<(String, String)>);
fn parse_rows<'a>(q: &'a str, p: &'a str, route: Route) -> Result<Parsed<'a>> {
    let (query, mut rows) = clauses(q, p)?;
    let mut scene = None;
    if route == Route::People {
        if let Some((intro, _)) = rows.first() {
            if let Some(rest) = p
                .trim_start()
                .strip_prefix(intro)
                .and_then(|x| x.strip_prefix(" and "))
            {
                if let Some((suffix, _)) = rest.split_once('.') {
                    let literal = &p.trim_start()[..intro.len() + 5 + suffix.len()];
                    scene = people::scene(literal, &rows)?;
                    if scene.is_some() {
                        if rows.len() < 4 || rows[1].0 != suffix.trim() {
                            return Err(Refusal::Source);
                        }
                        rows.drain(0..2);
                    }
                }
            }
        }
    }
    Ok((query, rows, scene))
}
pub(super) fn read_with(
    model: &Model,
    q: &str,
    p: &str,
    mode: Mode,
    route: Route,
) -> Result<(Vec<Fact>, Target)> {
    let (query, rows, scene) = parse_rows(q, p, route)?;
    let expanded = route == Route::People;
    let mut names = BTreeSet::<String>::new();
    let mut action = None;
    let mut tense = None;
    let mut facts = Vec::<Fact>::new();
    for (row, source) in rows {
        let classify = |key| {
            let votes = model.votes.get(&key).ok_or(Refusal::Untrained)?;
            if votes.len() != 1 {
                return Err(Refusal::Ambiguous);
            }
            votes.first().copied().ok_or(Refusal::Untrained)
        };
        let words = if expanded {
            people::tokens(row)?
        } else {
            row.split_whitespace().collect::<Vec<_>>()
        };
        if !(3..=32).contains(&words.len()) {
            return Err(Refusal::Source);
        }
        let mut role = classify(local(&words[2..])?)?;
        let mut offset = None;
        if matches!(role, Relation::Plus | Relation::Minus)
            && words.get(4) == Some(&"than")
            && words.len() > 6
            && words
                .get(5)
                .is_some_and(|w| !proper(w) && !matches!(*w, "his" | "her" | "their"))
        {
            offset = Some((words[2], role));
            role = classify(local(&words[5..])?)?;
            if role != Relation::Scale {
                return Err(Refusal::Conflict);
            }
        }
        let (who, n, item, reference) = statement(row, &words, role, offset.is_some(), route)?;
        let verb = normalized_verb(words[1]).ok_or(Refusal::Unsupported)?;
        let past = matches!(
            words[1],
            "had"
                | "owned"
                | "made"
                | "bought"
                | "grew"
                | "sold"
                | "picked"
                | "earned"
                | "collected"
                | "scored"
                | "caught"
                | "found"
                | "ate"
                | "baked"
                | "ran"
                | "drew"
        );
        if tense.replace(past).is_some_and(|old| old != past) {
            return Err(Refusal::Conflict);
        }
        if action.replace(verb).is_some_and(|x| x != verb) {
            return Err(Refusal::Conflict);
        }
        let owner = if expanded && people::relative(who) {
            who.to_ascii_lowercase()
        } else if proper(who) {
            who.to_owned()
        } else if who == "who" && source == Source::Passage {
            let last = facts.last().ok_or(Refusal::Missing)?;
            let previous = last.reference.ok_or(Refusal::Missing)?;
            if p[previous.end..at(p, row, source).start].trim() != "," {
                return Err(Refusal::Ambiguous);
            }
            last.parent.clone().ok_or(Refusal::Missing)?
        } else if matches!(who, "He" | "She" | "he" | "she") && names.len() == 1 {
            names.first().ok_or(Refusal::Missing)?.clone()
        } else {
            return Err(Refusal::Ambiguous);
        };
        names.insert(owner.clone());
        let mut parent = None;
        if let Some(other) = reference {
            let other = if expanded && people::relative(other) {
                other.to_ascii_lowercase()
            } else if proper(other) {
                other.to_string()
            } else {
                return Err(Refusal::Conflict);
            };
            if other == owner {
                return Err(Refusal::Conflict);
            }
            if mode == Mode::Local && facts.last().is_none_or(|f| f.owner != other) {
                return Err(Refusal::Unsupported);
            }
            names.insert(other.clone());
            parent = Some(other);
        }
        let pos = |x| at(if source == Source::Passage { p } else { q }, x, source);
        facts.push(Fact {
            clause: pos(row),
            subject: pos(who),
            owner,
            reference: reference.map(pos),
            parent,
            object: item.map(pos),
            quantity: pos(n),
            offset: offset.map(|(w, r)| (pos(w), r)),
            relation: role,
        });
    }
    if expanded {
        people::validate(&names, scene)?;
    }
    let target = target(
        route,
        q,
        query,
        &names,
        action.ok_or(Refusal::Missing)?,
        &facts,
    )?;
    Ok((facts, target))
}

// Decode the original unmapped observations only after dependency selection.
pub(super) fn cardinal(token: &str) -> Result<u64> {
    if let Some(n) = quantity::small(&token.to_lowercase()) {
        if token != "twice" {
            return Ok(n as u64);
        }
    }
    if token.is_empty()
        || token.len() > 9
        || (token.len() > 1 && token.starts_with('0'))
        || !token.bytes().all(|c| c.is_ascii_digit())
    {
        return Err(Refusal::Domain);
    }
    token.parse().map_err(|_| Refusal::Domain)
}

fn amount(raw: &str, percent: bool) -> Result<Amount> {
    let (numerator, denominator) = match raw {
        "half" | "one-half" => (1, 2),
        "one-third" => (1, 3),
        "one-quarter" | "one-fourth" => (1, 4),
        "one-fifth" => (1, 5),
        "double" | "twice" => (2, 1),
        "triple" => (3, 1),
        _ if percent => (cardinal(raw.strip_suffix('%').unwrap_or(raw))?, 100),
        _ => {
            if let Some((a, b)) = raw.split_once('/') {
                (cardinal(a)?, cardinal(b)?)
            } else {
                (cardinal(raw)?, 1)
            }
        }
    };
    if denominator == 0 {
        return Err(Refusal::Domain);
    }
    Ok(Amount {
        shift: None,
        numerator,
        denominator,
    })
}

fn surface_relation(raw: &str, after: &str) -> Result<(Relation, bool)> {
    let mut tail = after.split_whitespace().peekable();
    let percent = raw.ends_with('%') || tail.next_if_eq(&"percent").is_some();
    let scale = matches!(raw, "twice" | "double" | "triple" | "half")
        || raw.contains('/')
        || raw.starts_with("one-");
    let edge = match (tail.next(), percent, scale) {
        (Some("more"), true, false) => Relation::Raise,
        (Some("fewer" | "less"), true, false) => Relation::Reduce,
        (Some("more"), false, false) => Relation::Plus,
        (Some("fewer" | "less"), false, false) => Relation::Minus,
        (Some("times"), false, false) if matches!(tail.next(), Some("as" | "the")) => {
            Relation::Scale
        }
        (Some("as" | "the"), false, true) => Relation::Scale,
        (_, false, false) => Relation::Stock,
        _ => return Err(Refusal::Conflict),
    };
    Ok((edge, percent))
}

// The witness finds the requested accounts afresh in the question.
// A coincidentally equal total cannot certify a substituted individual.
fn check_target(query: &str, names: &BTreeSet<String>, goal: &Target, route: Route) -> Result<()> {
    let expanded = route == Route::People;
    let words = if expanded {
        people::tokens(query)?
    } else {
        query.split_whitespace().collect()
    };
    let cue = words.get(2).copied();
    let difference = matches!(cue, Some("more" | "less" | "fewer"));
    let after = words
        .iter()
        .position(|w| matches!(*w, "does" | "do" | "did"))
        .ok_or(Refusal::Missing)?;
    let mut accounts = words[after + 1..]
        .iter()
        .filter_map(|w| {
            if expanded {
                people::key(w.trim_end_matches(','))
            } else {
                Some(w.to_string())
            }
        })
        .filter(|s| names.contains(s))
        .collect::<Vec<_>>();
    if difference && cue != Some("more") {
        accounts.reverse()
    }
    if accounts.is_empty()
        && !difference
        && words[after + 1..].iter().any(|w| {
            matches!(
                *w,
                "they" | "them" | "people" | "boys" | "girls" | "children" | "friends"
            )
        })
    {
        accounts.extend(names.iter().cloned());
    }
    if difference != goal.difference || accounts != goal.accounts {
        return Err(Refusal::Conflict);
    }
    Ok(())
}

pub(super) fn check(q: &str, p: &str, plan: &Plan) -> Result<Vec<Amount>> {
    check_with(q, p, plan, Route::Prior)
}
pub(super) fn check_with(q: &str, p: &str, plan: &Plan, route: Route) -> Result<Vec<Amount>> {
    let expanded = route == Route::People;
    let get = |s: Span| s.text(q, p).map_err(|_| Refusal::Source);
    let goal = phrase(
        &get(plan.target.item)?
            .split_whitespace()
            .collect::<Vec<_>>(),
    );
    let mut names = BTreeSet::new();
    let mut result = Vec::new();
    let mut item_seen = false;
    let mut exact_anchor = false;
    let mut shortened = false;
    let (query, rows, scene) = parse_rows(q, p, route)?;
    if rows.len() != plan.facts.len() || plan.target.question != at(q, query, Source::Question) {
        return Err(Refusal::Proof);
    }
    let pair = route == Route::Pairs;
    if pair && !people::paired_object(&goal.split_whitespace().collect::<Vec<_>>()) {
        return Err(Refusal::Dimension);
    }
    let mut linked = BTreeSet::new();
    for ((row, source), fact) in rows.into_iter().zip(&plan.facts) {
        let s = if source == Source::Passage { p } else { q };
        if fact.clause != at(s, row, source) {
            return Err(Refusal::Source);
        }
        let raw = get(fact.quantity)?;
        let mut scanned = vec![];
        scan::scan(row, None, false, &mut scanned).ok_or(Refusal::Source)?;
        let (hit, shift) = match (scanned.as_slice(), fact.offset) {
            ([hit], None) => (hit, None),
            ([delta, hit], Some((span, relation))) if fact.relation == Relation::Scale => {
                if span != at(s, &row[delta.range.clone()], source) {
                    return Err(Refusal::Source);
                }
                let between = row[delta.range.end..hit.range.start]
                    .split_whitespace()
                    .collect::<Vec<_>>();
                let plus = match between.as_slice() {
                    ["more", "than"] => true,
                    ["less" | "fewer", "than"] => false,
                    _ => return Err(Refusal::Unsupported),
                };
                if relation
                    != if plus {
                        Relation::Plus
                    } else {
                        Relation::Minus
                    }
                {
                    return Err(Refusal::Conflict);
                }
                let v = cardinal(get(span)?)?;
                if delta.n != N::int(v as i64) {
                    return Err(Refusal::Conflict);
                }
                (hit, Some((v, plus)))
            }
            _ => return Err(Refusal::Source),
        };
        // The common scanner returns the magnitude without its percent suffix.
        let end = hit.range.end + usize::from(hit.percent && row[hit.range.end..].starts_with('%'));
        if fact.quantity != at(s, &row[hit.range.start..end], source) {
            return Err(Refusal::Source);
        }
        let (edge, percent) = surface_relation(raw, &row[end..])?;
        if fact.relation != edge || percent != hit.percent {
            return Err(Refusal::Conflict);
        }
        let mut n = amount(raw, percent)?;
        n.shift = shift;
        if N::new(n.numerator.into(), n.denominator.into()) != Some(hit.n)
            || (edge == Relation::Scale && n.numerator == 0)
            || (edge == Relation::Reduce && n.numerator >= n.denominator)
        {
            return Err(Refusal::Domain);
        }
        let subject = get(fact.subject)?;
        let relative = subject == "who"
            && !result.is_empty()
            && plan.facts[result.len() - 1].parent.as_ref() == Some(&fact.owner);
        if fact.subject.start != fact.clause.start
            || (subject != fact.owner
                && !(expanded
                    && people::relative(subject)
                    && subject.eq_ignore_ascii_case(&fact.owner))
                && !relative
                && (names.len() != 1 || !names.contains(&fact.owner)))
        {
            return Err(Refusal::Source);
        }
        names.insert(fact.owner.clone());
        if let Some(span) = fact.reference {
            let last = get(span)?;
            let canonical = if expanded && people::relative(last) {
                last.to_ascii_lowercase()
            } else if proper(last) {
                last.to_string()
            } else {
                return Err(Refusal::Conflict);
            };
            if edge == Relation::Stock
                || fact.parent.as_ref() != Some(&canonical)
                || canonical == fact.owner
            {
                return Err(Refusal::Conflict);
            }
            let after = span.end;
            let rest = s[after..fact.clause.end].trim();
            let before = s[fact.quantity.end..span.start].trim();
            let predicate = row
                .split_whitespace()
                .nth(subject.split_whitespace().count())
                .and_then(normalized_verb);
            let tokens = before.split_whitespace().collect::<Vec<_>>();
            let last_link = match tokens.as_slice() {
                [.., link, "his" | "her" | "their", "brother" | "sister" | "friend" | "cousin"] => {
                    Some(*link)
                }
                _ => tokens.last().copied(),
            };
            let valid_verb = rest.is_empty()
                || matches!(rest, "does" | "did")
                || normalized_verb(rest) == predicate;
            let connective = if edge == Relation::Scale {
                "as"
            } else {
                "than"
            };
            if !valid_verb
                || !(last_link == Some(connective)
                    || (!rest.is_empty()
                        && edge == Relation::Scale
                        && before.contains("number of")
                        && normalized_verb(rest) == predicate))
            {
                return Err(Refusal::Conflict);
            }
            linked.insert(fact.owner.clone());
            linked.insert(canonical.clone());
            names.insert(canonical);
        } else if edge != Relation::Stock {
            return Err(Refusal::Conflict);
        }
        if let Some(span) = fact.object {
            let item = get(span)?.split_whitespace().collect::<Vec<_>>();
            let label = phrase(&item);
            if pair && !people::pair_fact(&goal, &label, fact) {
                return Err(Refusal::Dimension);
            }
            if label == goal {
                exact_anchor |= edge == Relation::Stock;
            } else if edge != Relation::Stock
                && item.len() == 1
                && goal.split_whitespace().next_back() == Some(label.as_str())
            {
                // Only an unmodified head can inherit a unique fully
                // specified count noun, never an incompatible modifier.
                shortened = true;
            } else {
                return Err(Refusal::Dimension);
            }
            item_seen = true;
        }
        if pair && (fact.object.is_none() || fact.offset.is_some()) {
            return Err(Refusal::Dimension);
        }
        result.push(n);
    }
    if expanded {
        people::validate(&names, scene)?;
    }
    check_target(query, &names, &plan.target, route)?;
    if !item_seen
        || (shortened && !exact_anchor)
        || !plan.target.accounts.iter().any(|a| linked.contains(a))
    {
        return Err(Refusal::Missing);
    }
    if let Some(s) = plan.target.cardinality {
        if cardinal(get(s)?)? != names.len() as u64 {
            return Err(Refusal::Conflict);
        }
    }
    Ok(result)
}

//! Bind exact source spans to the R1 typed executor. Interpret a total and
//! a capacity by their local roles. Never reorder by magnitude.
use super::*;
use ir::{Literal, Node, NumericIrGraph, Operator, Profile, Role, Source, Span};

fn literal(x: &Problem, h: &Hit) -> Option<Literal> {
    let u = h.unit?;
    if h.spelled || h.ratio || h.multiplier {
        return None;
    }
    let (src, source) = if h.sid.is_some() {
        (x.p, Source::Passage)
    } else {
        (x.q, Source::Question)
    };
    let start = h.range.start;
    let end = h.range.end;
    if N::parse(src.get(start..end)?, x.fr)? != h.n {
        return None;
    }
    let number = Span { source, start, end };
    let unit = if let Some(c) = src[..start]
        .trim_end()
        .chars()
        .last()
        .filter(|c| matches!(c, '$' | '€' | '£'))
    {
        let end = src[..start].trim_end().len();
        if Unit::from(&c.to_string())? != u {
            return None;
        }
        Span {
            source,
            start: end - c.len_utf8(),
            end,
        }
    } else {
        let after = src[end..].trim_start();
        let start = src.len() - after.len();
        let first = after.chars().next()?;
        let n = if matches!(first, '$' | '€' | '£' | '¢') {
            first.len_utf8()
        } else {
            after
                .find(|c: char| !c.is_alphabetic())
                .unwrap_or(after.len())
        };
        if Unit::from(&after[..n].to_lowercase())? != u {
            return None;
        }
        Span {
            source,
            start,
            end: start + n,
        }
    };
    Some(Literal {
        number,
        unit: Some(unit),
        object: None,
        owner: None,
        role: Role::Measure,
    })
}

pub(super) fn requested(q: &str, kind: &str) -> Option<Unit> {
    let q = q.rsplit_once("how ").map_or(q, |(_, tail)| tail);
    let mut result = None;
    for u in q
        .split_whitespace()
        .filter(|s| s.len() > 1)
        .filter_map(Unit::from)
        .filter(|u| u.kind == kind)
    {
        if result.is_some_and(|r| r != u) {
            return None;
        }
        result = Some(u)
    }
    result
}
fn item(h: &Hit) -> bool {
    has(&h.before, &["each", "every", "chaque", "chacun", "chacune"])
        || phrase(
            &format!(" {} ", h.after),
            &[" each ", " per ", " par ", " chacun ", " chacune "],
        )
}
fn capacity(x: &Problem, lits: &mut [Literal]) -> Option<Operator> {
    let [a, b] = &x.hits[..] else { return None };
    if !matches!(a.unit?.kind, "mass" | "length" | "volume")
        || !has(
            &x.query,
            &[
                "full",
                "complete",
                "whole",
                "entiers",
                "entières",
                "pleins",
                "pleines",
                "complets",
                "complètes",
            ],
        )
        || !has(&x.query, &["many", "combien"])
        || has(
            &x.query,
            &[
                "left", "rest", "remain", "more", "extra", "needed", "least", "rester", "reste",
            ],
        )
        || has(
            &x.body,
            &[
                "another",
                "more",
                "less",
                "additional",
                "extra",
                "minus",
                "plus",
                "moins",
                "lost",
                "remaining",
                "removed",
            ],
        )
    {
        return None;
    }
    let i = match (item(a), item(b)) {
        (true, false) => 0,
        (false, true) => 1,
        _ => return None,
    };
    let supply = &x.hits[1 - i];
    if !has(
        &supply.before,
        &[
            "has",
            "have",
            "had",
            "holds",
            "contains",
            "total",
            "available",
            "with",
            "stock",
            "a",
            "dispose",
            "contient",
            "de",
        ],
    ) && !has(
        &supply.after,
        &["available", "total", "disponibles", "disponible"],
    ) {
        return None;
    }
    let target = x
        .query
        .split_whitespace()
        .skip_while(|w| !matches!(*w, "many" | "combien"))
        .skip(1)
        .find(|w| !matches!(*w, "full" | "whole" | "complete" | "de" | "d"))?;
    let noun = target.trim_end_matches('s');
    if noun.len() < 3
        || !format!("{} {}", x.hits[i].before, x.hits[i].after)
            .split_whitespace()
            .any(|w| w.trim_end_matches('s') == noun)
    {
        return None;
    }
    lits[i].role = Role::PerItemCapacity;
    lits[1 - i].role = Role::TotalSupply;
    Some(Operator::FullCapacity)
}
fn groups(x: &Problem) -> Option<Vec<i8>> {
    // Match discriminating nouns or names on the two sides of "than".
    // A word seen on both sides cannot identify either group.
    let (a, b) = x
        .query
        .split_once(" than ")
        .or_else(|| x.query.split_once(" que "))?;
    // A name repeated as the subject of every sentence cannot
    // distinguish one day's measurements from another's.
    let shared_subject = x.body.split_whitespace().next().filter(|word| {
        x.spans.len() >= 2
            && x.spans
                .iter()
                .all(|&(i, j)| words(&x.p[i..j]).split_whitespace().next() == Some(*word))
    });
    let key = |s: &str, t: &str| {
        s.split_whitespace()
            .filter(|w| {
                w.len() > 2
                    && Some(*w) != shared_subject
                    && Unit::from(w).is_none()
                    && !matches!(
                        *w,
                        "how"
                            | "much"
                            | "many"
                            | "the"
                            | "did"
                            | "does"
                            | "and"
                            | "together"
                            | "combined"
                            | "more"
                            | "less"
                            | "fewer"
                            | "than"
                            | "she"
                            | "was"
                            | "has"
                            | "farther"
                            | "faster"
                            | "longer"
                            | "plus"
                            | "moins"
                            | "combien"
                            | "les"
                            | "des"
                    )
                    && !t.split_whitespace().any(|v| v == *w)
            })
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let (ka, kb) = (key(a, b), key(b, a));
    let mut signs = Vec::new();
    for (i, h) in x.hits.iter().enumerate() {
        let id = h.sid?;
        let (mut lo, mut hi) = x.spans[id];
        if i > 0 && x.hits[i - 1].sid == Some(id) {
            let start = x.hits[i - 1].range.end;
            let between = &x.p[start..h.range.start];
            lo = start
                + between
                    .rfind([',', ';'])
                    .or_else(|| between.rfind(" and "))
                    .unwrap_or(0);
        }
        if let Some(next) = x.hits.get(i + 1).filter(|n| n.sid == Some(id)) {
            let between = &x.p[h.range.end..next.range.start];
            hi = h.range.end
                + between
                    .find([',', ';'])
                    .or_else(|| between.find(" and "))
                    .unwrap_or(between.len());
        }
        let s = words(&x.p[lo..hi]);
        let binds = |keys: &[String]| s.split_whitespace().any(|w| keys.iter().any(|v| v == w));
        signs.push(match (binds(&ka), binds(&kb)) {
            (true, false) => 1,
            (false, true) => -1,
            _ => return None,
        });
    }
    if !signs.contains(&1) || !signs.contains(&-1) {
        return None;
    }
    Some(signs)
}
fn signed(x: &Problem, u: Unit) -> Option<(Vec<i8>, bool)> {
    let q = &x.query;
    let p = &x.body;
    let n = x.hits.len();
    if has(
        p,
        &[
            "per", "each", "every", "par", "chaque", "rate", "twice", "average", "double", "daily",
            "times", "if", "except", "quarter", "half", "then",
        ],
    ) || has(
        q,
        &[
            "per", "each", "every", "average", "par", "chaque", "moyenne", "twice", "after",
            "before", "après", "avant",
        ],
    ) {
        return None;
    }
    if has(q, &["than", "que", "difference", "écart"])
        && has(
            q,
            &[
                "more",
                "fewer",
                "faster",
                "longer",
                "farther",
                "taller",
                "less",
                "shorter",
                "slower",
                "plus",
                "moins",
                "difference",
                "écart",
            ],
        )
        && !has(
            p,
            &[
                "more", "plus", "less", "moins", "taller", "faster", "older", "longer", "than",
                "que", "younger",
            ],
        )
    {
        let mut s = groups(x)?;
        if has(q, &["less", "fewer", "shorter", "moins"])
            || (u.kind == "time" && has(q, &["faster"]))
        {
            for sign in &mut s {
                *sign = -*sign;
            }
        }
        return Some((s, has(q, &["difference", "écart"])));
    }
    if u.kind == "time"
        && has(q, &["left", "remaining", "reste", "restent"])
        && !has(
            p,
            &[
                "extra",
                "more",
                "less",
                "additional",
                "another",
                "later",
                "break",
                "ago",
                "tomorrow",
                "next",
                "after",
            ],
        )
    {
        let mut totals = Vec::new();
        for (i, h) in x.hits.iter().enumerate() {
            if has(&h.after, &["total"])
                || has(
                    &h.before,
                    &[
                        "available",
                        "allotted",
                        "allowed",
                        "budget",
                        "maximum",
                        "total",
                    ],
                )
                || has(&h.before, &["has", "have", "had", "a", "dispose"])
                    && h.after.contains(" to ")
            {
                totals.push(i)
            }
        }
        let [i] = totals.as_slice() else { return None };
        let mut signs = vec![-1; n];
        signs[*i] = 1;
        return Some((signs, false));
    }
    None
}

fn binary(nodes: &mut Vec<Node>, op: Operator, left: usize, right: usize) -> usize {
    let i = nodes.len();
    nodes.push(Node::Binary { op, left, right });
    i
}
fn collect(nodes: &mut Vec<Node>, signs: &[i8], group: i8) -> Option<usize> {
    let mut ids = signs
        .iter()
        .enumerate()
        .filter(|(_, s)| **s == group)
        .map(|(i, _)| i);
    let first = ids.next()?;
    Some(ids.fold(first, |j, i| binary(nodes, Operator::Add, j, i)))
}

pub(super) fn solve(x: &Problem) -> Option<Proof> {
    solve_bound(x, None)
}
// A syntactic capacity binding must still pass the original byte-level
// literal checks and typed execution. Never rewrite a quantity or its unit.
pub(super) fn solve_bound(x: &Problem, item: Option<usize>) -> Option<Proof> {
    let u = x.hits.first()?.unit?;
    if u.kind == "calendar"
        || x.hits
            .iter()
            .any(|h| h.unit.is_none_or(|v| v.kind != u.kind))
    {
        return None;
    }
    let mut lits = x
        .hits
        .iter()
        .map(|h| literal(x, h))
        .collect::<Option<Vec<_>>>()?;
    let cap = if let Some(i) = item {
        if i > 1 || lits.len() != 2 || !matches!(u.kind, "volume" | "mass" | "length") {
            return None;
        }
        lits[i].role = Role::PerItemCapacity;
        lits[1 - i].role = Role::TotalSupply;
        Some(Operator::FullCapacity)
    } else {
        capacity(x, &mut lits)
    };
    let mut nodes = lits.iter().cloned().map(Node::Quantity).collect::<Vec<_>>();
    let base = |i: usize| x.hits[i].n.mul(x.hits[i].unit?.factor);
    let (root, value, factor, kind, formula) = if let Some(op) = cap {
        let i = lits.iter().position(|l| l.role == Role::TotalSupply)?;
        let j = 1 - i;
        let n = base(i)?.div(base(j)?)?.floor();
        if n.mul(base(j)?)? > base(i)? || n.add(N::ONE)?.mul(base(j)?)? <= base(i)? {
            return None;
        }
        (
            binary(&mut nodes, op, i, j),
            n,
            N::ONE,
            "typed_capacity",
            format!("floor(base(n{})/base(n{}))", i + 1, j + 1),
        )
    } else {
        let target = requested(&x.query, u.kind)?;
        let (signs, gap) = signed(x, u)?;
        let left = collect(&mut nodes, &signs, 1)?;
        let right = collect(&mut nodes, &signs, -1)?;
        let op = if gap { Operator::AbsGap } else { Operator::Sub };
        let mut net = N::ZERO;
        for (i, &sign) in signs.iter().enumerate() {
            net = net.add(base(i)?.mul(N::int(sign.into()))?)?
        }
        if gap {
            net = net.abs()
        }
        (
            binary(&mut nodes, op, left, right),
            net.div(target.factor)?,
            target.factor,
            "typed_measure",
            format!("base_balance({signs:?})/{}", target.factor.render()),
        )
    };
    let graph = NumericIrGraph {
        profile: Profile::TypedReference,
        french: x.fr,
        nodes,
        root,
    };
    let evaluation = graph.evaluate(x.q, x.p).ok()?;
    let dimension = if cap.is_some() {
        vec![]
    } else {
        vec![(u.kind.to_owned(), 1)]
    };
    if evaluation.dimension != dimension || evaluation.value != value.mul(factor)?.render() {
        return None;
    }
    Proof::new(value, kind, formula)
}

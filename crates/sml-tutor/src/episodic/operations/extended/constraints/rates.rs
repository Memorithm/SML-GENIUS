//! Conservation over time. Keep fixed durations (seconds) and calendar
//! durations (months) in disjoint dimensions, including in denominators.
use super::ledger::{Context, Kind};
use super::*;

pub(super) fn period(s: &str) -> Option<Unit> {
    let mut previous = "";
    let mut result = None;
    for w in s.split_whitespace() {
        if matches!(
            previous,
            "per" | "each" | "every" | "a" | "an" | "par" | "chaque" | "un" | "une"
        ) {
            if let Some(u) = Unit::from(w).filter(|u| matches!(u.kind, "calendar" | "time")) {
                if result.is_some_and(|r| r != u) {
                    return None;
                }
                result = Some(u)
            }
        }
        previous = w;
    }
    result
}
fn duration(q: &str) -> Option<Unit> {
    let mut units = q
        .split_whitespace()
        .filter(|w| w.len() > 1)
        .filter_map(Unit::from)
        .filter(|u| matches!(u.kind, "time" | "calendar"));
    let first = units.next()?;
    units.all(|u| u == first).then_some(first)
}
fn rate(x: &Problem, i: usize) -> Option<Unit> {
    let c = Context::new(x, i);
    let local = period(&c.after).or_else(|| period(&c.before));
    if local.is_some() {
        return local;
    }
    // An explicit shared period can govern a conjunction of sources.
    let id = x.hits[i].sid?;
    let (a, b) = x.spans[id];
    let group = words(&x.p[a..b]);
    if !has(&group, &["and", "et"]) || has(&group, &["but", "already", "total", "mais", "déjà"]) {
        return None;
    }
    period(&group)
}
fn base(h: &Hit) -> Option<N> {
    h.n.mul(h.unit?.factor)
}

fn progress(x: &Problem, unit: Unit) -> Option<Proof> {
    let q = &x.query;
    if !matches!(unit.kind, "time" | "volume" | "mass" | "length")
        || !has(q, &["many", "combien", "long"])
        || !has(
            &x.body,
            &[
                "required",
                "requires",
                "goal",
                "total",
                "capacity",
                "hold",
                "held",
                "contains",
                "contained",
                "objectif",
                "contient",
                "capacité",
            ],
        )
    {
        return None;
    }
    let mut goal = None;
    let mut done = N::ZERO;
    let mut pace = N::ZERO;
    let mut denom: Option<Unit> = None;
    let mut span = None;
    for (i, h) in x.hits.iter().enumerate() {
        let u = h.unit?;
        if h.sid.is_none() {
            if !matches!(u.kind, "calendar" | "time") || span.replace((u, h.n)).is_some() {
                return None;
            }
            continue;
        }
        if u.kind != unit.kind {
            return None;
        }
        let v = base(h)?;
        if let Some(t) = rate(x, i) {
            if denom.is_some_and(|d| d.kind != t.kind) {
                return None;
            }
            denom = Some(t);
            pace = pace.add(v.div(t.factor)?)?;
        } else if has(
            &h.before,
            &[
                "required",
                "requires",
                "goal",
                "total",
                "capacity",
                "hold",
                "held",
                "contains",
                "contained",
                "objectif",
                "contient",
                "capacité",
            ],
        ) || has(&h.after, &["total"])
        {
            if goal.replace(v).is_some() {
                return None;
            }
        } else if has(&x.body, &["already", "completed", "déjà", "accompli"]) {
            done = done.add(v)?
        } else {
            return None;
        }
    }
    let goal = goal?;
    let remaining = goal.sub(done)?;
    if remaining < N::ZERO {
        return None;
    }
    if let Some(t) = denom {
        let requested = duration(q)?;
        if t.kind != requested.kind || period(q).is_some() {
            return None;
        }
        let elapsed = if let Some((u, n)) = span {
            if u.kind != t.kind
                || !has(q, &["after", "remaining", "après", "reste"])
                || !has(q, &["more", "remaining", "reste", "encore"])
            {
                return None;
            }
            n.mul(u.factor)?
        } else {
            N::ZERO
        };
        let answer = remaining.div(pace)?.sub(elapsed)?.div(requested.factor)?;
        if done.add(pace.mul(elapsed.add(answer.mul(requested.factor)?)?)?)? != goal {
            return None;
        }
        Proof::new(answer, "time_to_goal", "((goal-done)/rate-elapsed)/unit")
    } else {
        let (u, n) = span?;
        let t = period(q)?;
        let target = measure::requested(q, unit.kind)?;
        let periods = u.convert(n, t)?;
        if !has(q, &["must", "need", "needs", "required", "doit", "faut"])
            || !has(
                q,
                &[
                    "goal",
                    "meet",
                    "finish",
                    "complete",
                    "terminer",
                    "objectif",
                    "atteindre",
                ],
            )
        {
            return None;
        }
        let answer = remaining.div(periods)?.div(target.factor)?;
        if done.add(answer.mul(target.factor)?.mul(periods)?)? != goal {
            return None;
        }
        Proof::new(answer, "rate_to_goal", "(goal-done)/periods/unit")
    }
}

fn cash(x: &Problem, unit: Unit) -> Option<Proof> {
    let q = &x.query;
    if !unit.money()
        || !ledger::single_account(x)
        || x.hits
            .iter()
            .any(|h| h.sid.is_none() || h.unit.is_none_or(|u| u.kind != unit.kind))
        || q.split_whitespace()
            .filter_map(Unit::from)
            .any(|u| u.money() && u.kind != unit.kind)
    {
        return None;
    }
    let mut initial = None;
    let mut periods = Vec::new();
    let mut incoming = N::ZERO;
    let mut outgoing = N::ZERO;
    for (i, h) in x.hits.iter().enumerate() {
        let c = Context::new(x, i);
        let kind = c.kind()?;
        let Some(t) = period(&c.after).or_else(|| period(&c.before)) else {
            if kind != Kind::Cost || initial.replace(base(h)?).is_some() {
                return None;
            }
            continue;
        };
        periods.push(t);
        let amount = base(h)?.div(t.factor)?;
        if kind == Kind::Cost {
            outgoing = outgoing.add(amount)?
        } else if kind == Kind::Income || has(&c.before, &["deposits", "paycheck"]) {
            incoming = incoming.add(amount)?
        } else {
            return None;
        }
    }
    let first = *periods.first()?;
    if periods.iter().any(|t| t.kind != first.kind) || incoming <= outgoing || outgoing == N::ZERO {
        return None;
    }
    let net = incoming.sub(outgoing)?;
    if let Some(cost) = initial {
        if !phrase(
            q,
            &[
                "pay back",
                "break even",
                "recover",
                "recoup",
                "amortir",
                "rembourser",
            ],
        ) {
            return None;
        }
        let t = if has(q, &["long", "temps"]) && periods.iter().all(|u| *u == first) {
            first
        } else {
            duration(q)?
        };
        if first.kind != t.kind {
            return None;
        }
        let answer = cost.div(net)?.div(t.factor)?;
        if net.mul(answer.mul(t.factor)?)? != cost {
            return None;
        }
        Proof::new(answer, "break_even", "cost/(income_rate-expense_rate)/unit")
    } else {
        if !has(
            q,
            &[
                "save",
                "saves",
                "profit",
                "net",
                "left",
                "économise",
                "bénéfice",
            ],
        ) || !has(q, &["how", "combien"])
        {
            return None;
        }
        let t = duration(q)?;
        if t.kind != first.kind {
            return None;
        }
        let factor = measure::requested(q, unit.kind).map_or(N::ONE, |u| u.factor);
        Proof::new(
            net.mul(t.factor)?.div(factor)?,
            "net_per_period",
            "(income_rate-expense_rate)*period/unit",
        )
    }
}
pub(super) fn solve(x: &Problem) -> Option<Proof> {
    let unit = x.hits.first()?.unit?;
    if x.hits
        .iter()
        .any(|h| h.unit.is_none() || h.ratio || h.percent || h.multiplier)
        || has(
            &x.body,
            &[
                "average",
                "less",
                "more",
                "extra",
                "additional",
                "double",
                "half",
                "twice",
                "discount",
                "tax",
                "interest",
                "loan",
                "except",
                "times",
                "moins",
                "plus",
                "moyenne",
            ],
        )
        || has(
            &x.query,
            &[
                "average",
                "less",
                "extra",
                "difference",
                "percent",
                "double",
                "twice",
                "than",
                "moyenne",
                "écart",
            ],
        )
    {
        return None;
    }
    if unit.money() {
        cash(x, unit)
    } else {
        progress(x, unit)
    }
}

//! Separate a state after n updates from a sum of n observations.
//! The first term of a sequence has zero preceding updates.
use super::super::rates::period;
use super::*;

fn basis(f: &Frame<'_>) -> Option<Unit> {
    let mut found = None;
    for s in [f.b, f.q] {
        let mut words = s.split_whitespace();
        while let Some(w) = words.next() {
            if !matches!(w, "each" | "every" | "chaque") {
                continue;
            }
            let Some(u) = words.next().and_then(Unit::from) else {
                continue;
            };
            if !matches!(u.kind, "time" | "calendar") {
                continue;
            }
            if found.replace(u).is_some_and(|p| p != u) {
                return None;
            }
        }
    }
    found
}
fn ordinal(s: &str) -> Option<i64> {
    let mut index = s.split_whitespace().filter_map(|w| match w {
        "second" | "deuxième" => Some(2),
        "third" | "troisième" => Some(3),
        "fourth" | "quatrième" => Some(4),
        "fifth" | "cinquième" => Some(5),
        "sixth" | "sixième" => Some(6),
        _ => None,
    });
    let x = index.next()?;
    index.next().is_none().then_some(x)
}
fn factor(f: &Frame<'_>, i: usize) -> Option<Expr> {
    let h = &f.h[i];
    if h.multiplier && h.n > N::ONE && !f.any(&["more", "less", "fewer", "moins", "plus"]) {
        return Some(src(i));
    }
    if !h.ratio || h.n >= N::ONE {
        return None;
    }
    let loss = f.any(&[
        "evaporates",
        "evaporated",
        "loses",
        "reduced",
        "shrinks",
        "decreases",
        "declines",
        "drops",
        "perd",
        "diminue",
        "évapore",
        "réduit",
    ]);
    let gain = f.any(&[
        "longer",
        "increases",
        "grows",
        "gains",
        "augmente",
        "grandit",
        "croît",
    ]);
    match (loss, gain) {
        (true, false) => Some(num(1).sub(src(i))),
        (false, true) => Some(num(1).add(src(i))),
        _ => None,
    }
}
fn geometric(f: &Frame<'_>) -> Option<Proof> {
    if f.any(&["difference", "différence", "goal", "objectif", "simple"]) {
        return None;
    }
    if let [r, initial] = f.h {
        if r.percent
            && !initial.ratio
            && f.contains(&["each generation", "chaque génération"])
            && f.contains(&["first generation", "première génération"])
            && has(f.focus, &["generation", "génération"])
        {
            return f.proof(
                "generation_value",
                src(1).mul(factor(f, 0)?.pow(num(ordinal(f.focus)? - 1))),
            );
        }
    }
    let period = basis(f)?;
    let mut spans = Vec::new();
    let mut rates = Vec::new();
    let mut other = Vec::new();
    for (i, h) in f.h.iter().enumerate() {
        if h.unit == Some(period) && h.n.whole() {
            spans.push(i)
        } else if h.multiplier || h.ratio {
            rates.push(i)
        } else {
            other.push(i)
        }
    }
    let &[r] = rates.as_slice() else { return None };
    let k = factor(f, r)?;
    if spans.len() > 2 || spans.windows(2).any(|p| f.h[p[0]].n != f.h[p[1]].n) {
        return None;
    }
    let n = if let Some(&j) = spans.last() {
        if f.h[j].n > N::int(32) {
            return None;
        }
        src(j)
    } else if has(f.focus, &["after", "après"])
        && f.focus
            .split_whitespace()
            .any(|w| Unit::from(w) == Some(period))
    {
        num(ordinal(f.focus)?)
    } else {
        return None;
    };
    let power = k.clone().pow(n);
    if other.is_empty()
        && f.h[r].percent
        && has(f.focus, &["percent", "percentage", "pourcentage"])
        && has(f.focus, &["left", "remaining", "reste", "restant"])
        && has(f.q, &["after", "après"])
    {
        return f.proof("retained_percent", num(100).mul(power));
    }
    let &[a] = other.as_slice() else { return None };
    if has(
        f.focus,
        &[
            "percent",
            "percentage",
            "pourcentage",
            "average",
            "mean",
            "moyenne",
        ],
    ) {
        return None;
    }
    if has(
        f.focus,
        &[
            "start",
            "started",
            "initially",
            "initial",
            "départ",
            "début",
            "initialement",
        ],
    ) {
        // The shared input contract excludes zero-valued hits. Require
        // an explicit origin before the first update; otherwise defer.
        if spans.is_empty()
            || !f.contains(&["after ", "après "])
            || !f.contains(&[
                "before the first",
                "before any",
                "avant le premier",
                "avant la première",
                "avant toute",
            ])
        {
            return None;
        }
        return f.proof("initial_state", src(a).div(power));
    }
    if f.contains(&[
        "first day",
        "first week",
        "premier jour",
        "première semaine",
    ]) {
        if !f.contains(&[
            "day before",
            "previous day",
            "previous week",
            "veille",
            "semaine précédente",
        ]) || !has(
            f.focus,
            &[
                "altogether",
                "all",
                "combined",
                "total",
                "tout",
                "ensemble",
                "need",
            ],
        ) || spans.is_empty()
        {
            return None;
        }
        return f.proof(
            "geometric_total",
            src(a).mul(power.sub(num(1))).div(k.sub(num(1))),
        );
    }
    if !f.any(&["total", "combined", "altogether", "together", "ensemble"])
        && has(
            f.focus,
            &["after", "après", "reach", "remaining", "left", "reste"],
        )
        && !has(
            f.focus,
            &[
                "lost",
                "perdu",
                "perdue",
                "change",
                "consumed",
                "evaporated",
            ],
        )
    {
        return f.proof("repeated_change", src(a).mul(power));
    }
    None
}

fn arithmetic(f: &Frame<'_>) -> Option<Proof> {
    if !f.plain() {
        return None;
    }
    if let [age, start, step, end] = f.h {
        if age.unit == Unit::from("year")
            && start.unit.is_some()
            && start.unit == step.unit
            && step.unit == end.unit
            && period(&f.right[2]) == age.unit
            && has(&f.left[2], &["gains", "grows", "grandit", "pousse"])
            && has(f.focus, &["old", "age", "âge"])
        {
            return f.proof(
                "age_at_threshold",
                src(0).add(src(3).sub(src(1)).div(src(2))),
            );
        }
    }
    let interval = basis(f)?;
    if let [stock, outgoing, incoming, time] = f.h {
        if stock.noun == outgoing.noun
            && stock.unit == incoming.unit
            && stock.unit == outgoing.unit
            && time.unit == Some(interval)
            && has(
                &f.right[1],
                &["die", "leave", "expire", "partent", "meurent"],
            )
            && has(
                &f.left[2],
                &["buys", "purchases", "adds", "gets", "achète", "ajoute"],
            )
            && has(&f.left[1], &["each", "every", "chaque"])
            && has(&f.right[2], &["each", "every", "chaque"])
            && f.right[2]
                .split_whitespace()
                .any(|w| super::super::text::lemma(w) == stock.noun)
            && stock.n >= outgoing.n
            && time.n.whole()
        {
            let result = f.proof(
                "periodic_balance",
                src(0).add(src(2).sub(src(1)).mul(src(3))),
            )?;
            // The outgoing flow occurs first in each period.
            if result.value >= incoming.n {
                return Some(result);
            }
        }
        if time.unit == Some(interval)
            && time.n.whole()
            && interval == Unit::from("week")?
            && stock.noun == outgoing.noun
            && period(&f.right[1]) == Unit::from("day")
            && has(
                &f.left[2],
                &["increases", "increased", "adds", "augmente", "ajoute"],
            )
            && f.contains(&["first week", "première semaine"])
            && has(f.focus, &["goal", "target", "objectif"])
        {
            let staircase = src(3).mul(src(3).sub(num(1))).div(num(2));
            let total = src(3).mul(src(1)).add(staircase.mul(src(2))).mul(num(7));
            return f.proof("progression_gap", src(0).sub(total).abs());
        }
    }
    if let [base, step, n] = f.h {
        if !n.n.whole()
            || n.n > N::int(365)
            || base.unit != step.unit
            || !f.contains(&["previous day", "day before", "veille", "jour précédent"])
            || interval != Unit::from("day")?
        {
            return None;
        }
        let up = has(
            &f.left[1],
            &["increase", "increases", "add", "adds", "augmente", "ajoute"],
        );
        let down = has(
            &f.left[1],
            &["decrease", "decreases", "subtract", "diminue", "retire"],
        );
        if up == down {
            return None;
        }
        let delta = if up { src(1) } else { num(0).sub(src(1)) };
        if has(f.b, &["yesterday", "hier"])
            && f.contains(&["day after tomorrow", "après demain"])
            && n.n == N::int(4)
        {
            return f.proof(
                "progression_term",
                src(0).add(src(2).sub(num(1)).mul(delta)),
            );
        }
        if n.unit == Some(interval)
            && f.contains(&["first day", "premier jour"])
            && has(f.focus, &["total", "altogether", "all", "tout"])
        {
            let last = src(0).add(src(2).sub(num(1)).mul(delta));
            f.proof("last", last.clone())?;
            return f.proof(
                "progression_total",
                src(0).add(last).mul(src(2)).div(num(2)),
            );
        }
    }
    None
}
pub(super) fn solve(f: &Frame<'_>) -> Option<Proof> {
    if !f.any(&["each", "every", "chaque", "per", "par"])
        || f.any(&[
            "average",
            "mean",
            "moyenne",
            "except",
            "unless",
            "instead",
            "interest",
            "intérêt",
        ])
    {
        return None;
    }
    arithmetic(f).or_else(|| geometric(f))
}

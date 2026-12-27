//! Dimension-checked addition of physical flows. For each segment, multiply
//! the rate by a duration in its own period, then add compatible amounts.
//! This is an exact rational implementation. An optional SciRust oracle
//! checks the SI algebra independently of the reader.
use super::{super::units::Unit, text, Hit, Route, N};

fn physical(u: Unit) -> bool {
    matches!(u.kind, "length" | "volume" | "mass")
}
fn flow(hit: &Hit) -> Option<(Unit, Unit)> {
    let source = hit.unit.filter(|u| physical(*u))?;
    let mut after = hit.after.split_whitespace();
    after.next()?;
    if !matches!(after.next()?, "per" | "par") {
        return None;
    }
    let period = Unit::from(after.next()?)?;
    (period.kind == "time").then_some((source, period))
}

pub(super) fn route(query: &[text::Token], hits: &[Hit]) -> Route {
    if hits.iter().filter(|h| flow(h).is_some()).count() < 2 {
        return Route::Other;
    }
    let has = |choices: &[&str]| query.iter().any(|t| choices.contains(&t.lower.as_str()));
    let mean = has(&["average", "mean", "moyen", "moyenne"]);
    if !mean
        && !has(&[
            "total",
            "totale",
            "altogether",
            "combined",
            "tout",
            "ensemble",
        ])
    {
        return Route::Other;
    }
    let mut targets = query.iter().filter_map(|t| Unit::from(&t.lower));
    let Some(target) = targets.next() else {
        return Route::Other;
    };
    if !physical(target) {
        return Route::Other;
    }
    let period = targets.next();
    if mean != period.is_some()
        || period.is_some_and(|u| u.kind != "time")
        || targets.next().is_some()
        || (mean && !has(&["per", "par"]))
        || has(&[
            "more",
            "less",
            "fewer",
            "remaining",
            "left",
            "except",
            "moins",
            "reste",
            "sauf",
            "either",
            "or",
            "not",
            "pas",
            "ou",
        ])
    {
        return Route::Refuse;
    }
    match integrate(hits, target, period) {
        Some((value, expr)) => Route::Solved(
            if mean {
                "weighted_rate"
            } else {
                "integrated_rate"
            },
            value,
            expr,
        ),
        None => Route::Refuse,
    }
}

fn scaled(expr: &str, factor: N) -> String {
    if factor == N::ONE {
        expr.to_owned()
    } else {
        format!("({expr}*({}))", factor.render())
    }
}

fn integrate(hits: &[Hit], target: Unit, period: Option<Unit>) -> Option<(N, String)> {
    if hits.len() % 2 != 0 {
        return None;
    }
    let mut amount = N::ZERO;
    let mut duration = N::ZERO;
    let mut terms = Vec::new();
    let mut times = Vec::new();
    for (i, pair) in hits.chunks_exact(2).enumerate() {
        let (a, b) = (&pair[0], &pair[1]);
        if a.sid.is_none()
            || a.sid != b.sid
            || a.percent
            || b.percent
            || a.multiplier
            || b.multiplier
        {
            return None;
        }
        let (rate, time, r, t) = if flow(a).is_some() {
            (a, b, 2 * i + 1, 2 * i + 2)
        } else {
            (b, a, 2 * i + 2, 2 * i + 1)
        };
        let (unit, denom) = flow(rate)?;
        let clock = time.unit?;
        let scale = unit
            .convert(N::ONE, target)?
            .mul(clock.convert(N::ONE, denom)?)?;
        amount = amount.add(rate.n.mul(time.n)?.mul(scale)?)?;
        terms.push(scaled(&format!("(n{r}*n{t})"), scale));
        if let Some(output) = period {
            let factor = clock.convert(N::ONE, output)?;
            duration = duration.add(time.n.mul(factor)?)?;
            times.push(scaled(&format!("n{t}"), factor));
        }
    }
    let expr = format!("({})", terms.join("+"));
    if period.is_some() {
        Some((
            amount.div(duration)?,
            format!("({expr}/({}))", times.join("+")),
        ))
    } else {
        Some((amount, expr))
    }
}

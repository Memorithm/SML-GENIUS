//! A schedule has an elapsed span and a (possibly smaller) active span.
//! Weeks are seven days. Months are never silently treated as four weeks.
use super::super::rates::period;
use super::*;

pub(super) fn weekday_span(s: &str) -> Option<i64> {
    let weekdays = [
        ("monday", "lundi"),
        ("tuesday", "mardi"),
        ("wednesday", "mercredi"),
        ("thursday", "jeudi"),
        ("friday", "vendredi"),
        ("saturday", "samedi"),
        ("sunday", "dimanche"),
    ];
    let toks = s.split_whitespace().collect::<Vec<_>>();
    let day = |s: &str| weekdays.iter().position(|&(a, b)| a == s || b == s);
    if toks.iter().filter(|w| day(w).is_some()).count() != 2 {
        return None;
    }
    toks.windows(3).find_map(|r| {
        if !matches!(r[1], "to" | "through" | "au" | "à") {
            return None;
        }
        let (a, b) = (day(r[0])?, day(r[2])?);
        (a <= b).then_some((b as i64) - (a as i64) + 1)
    })
}
fn is(t: &Hit, s: &str) -> bool {
    t.unit.is_some() && t.unit == Unit::from(s)
}
fn days(f: &Frame<'_>) -> Option<Proof> {
    let [base, other] = f.h else { return None };
    if !f.contains(&[
        "weekdays",
        "school week",
        "weekday",
        "jours de semaine",
        "jours ouvrés",
        "du lundi au vendredi",
    ]) || !f.contains(&["weekend", "week end", "samedi et dimanche"])
        || !f.contains(&[
            "each day",
            "every day",
            "each weekend day",
            "par jour",
            "chaque jour",
        ])
        || !has(f.q, &["week", "weekly", "semaine"])
        || has(
            f.q,
            &[
                "weekend",
                "weekday",
                "weekdays",
                "more",
                "less",
                "fewer",
                "average",
                "moyenne",
                "différence",
            ],
        )
    {
        return None;
    }
    if base.multiplier
        || base.ratio
        || !has(
            &format!("{} {}", f.left[1], f.right[1]),
            &["weekend", "week", "samedi"],
        )
    {
        return None;
    }
    let weekend = if other.multiplier && has(&f.right[1], &["as", "the", "autant", "plus"]) {
        src(0).mul(src(1))
    } else if base.unit == other.unit
        && !other.ratio
        && !other.multiplier
        && (base.unit.is_some() || base.noun == other.noun)
    {
        src(1)
    } else {
        return None;
    };
    let mut total = src(0).mul(num(5)).add(weekend.mul(num(2)));
    if let Some(u) = base.unit {
        if let Some(target) =
            f.q.split_whitespace()
                .filter_map(Unit::from)
                .find(|u| u.kind == "time" && u.factor < N::int(86400))
        {
            total = total.in_units(u, target)?;
        }
    }
    f.proof("weekday_weekend", total)
}
fn spread(f: &Frame<'_>) -> Option<Proof> {
    if !f.plain() {
        return None;
    }
    let [a, b] = f.h else { return None };
    if (is(a, "week") || is(a, "day"))
        && b.unit.is_none()
        && has(f.q, &["average", "mean", "moyenne"])
        && f.contains(&["each day", "every day", "daily", "chaque jour", "par jour"])
        && has(&f.left[0], &["every", "toutes", "tous"])
    {
        return f.proof(
            "daily_average",
            src(1).div(src(0).in_units(a.unit?, Unit::from("day")?)?),
        );
    }
    if a.unit.is_some_and(Unit::money)
        && a.unit == b.unit
        && has(f.q, &["profit", "benefit", "bénéfice"])
        && has(
            &f.left[0],
            &["rent", "costs", "pays", "spends", "coûte", "paie"],
        )
        && has(&f.left[1], &["earns", "makes", "gets", "gagne", "reçoit"])
    {
        let t = period(f.focus)?;
        let income_period = f.right[1].split(f.focus).next()?;
        let earn = src(1).mul(num(1).in_units(t, period(income_period)?)?);
        let cost = src(0).mul(num(1).in_units(t, period(&f.right[0])?)?);
        return f.proof("period_profit", earn.sub(cost));
    }
    None
}
fn duration(f: &Frame<'_>) -> Option<Proof> {
    if !has(f.q, &["hours", "minutes", "heures", "seconds", "secondes"])
        || !has(
            f.q,
            &[
                "altogether",
                "total",
                "together",
                "tout",
                "ensemble",
                "combined",
                "week",
                "semaine",
            ],
        )
    {
        return None;
    }
    let out =
        f.q.split_whitespace()
            .filter_map(Unit::from)
            .find(|u| u.kind == "time" && u.factor < N::int(86400))?;
    let time = |i: usize| src(i).in_units(f.h[i].unit?, out);
    let short = |h: &Hit| {
        h.unit
            .is_some_and(|u| u.kind == "time" && u.factor < N::int(86400))
    };
    if let [n, rest @ ..] = f.h {
        if is(n, "day")
            && rest.len() >= 2
            && rest.iter().all(short)
            && f.plain()
            && f.contains(&["each day", "every day", "chaque jour"])
            && !has(
                f.q,
                &["week", "semaine", "each", "per", "par", "jour", "day"],
            )
        {
            let mut active = num(0);
            for i in 1..f.h.len() {
                active = active.add(time(i)?)
            }
            return f.proof("shared_daily_span", src(0).mul(active));
        }
    }
    if f.h.len() < 4 || f.h.len() % 2 != 0 {
        return None;
    }
    let mut terms = Vec::new();
    let mut kind = None;
    for i in (0..f.h.len()).step_by(2) {
        let (a, b) = match (short(&f.h[i]), short(&f.h[i + 1])) {
            (true, false) => (i, i + 1),
            (false, true) => (i + 1, i),
            _ => return None,
        };
        let t = &f.h[b];
        let count = if t.multiplier
            && t.n.whole()
            && has(&f.right[b], &["times", "fois"])
            && period(&f.right[b]) == Unit::from("week")
            && has(f.q, &["week", "weekly", "semaine"])
        {
            if kind.replace(0) == Some(1) {
                return None;
            }
            src(b)
        } else if (is(t, "week") || is(t, "day")) && !has(f.q, &["week", "semaine"]) {
            let sid = f.h[a].sid?;
            if t.sid != Some(sid) || kind.replace(1) == Some(0) {
                return None;
            }
            let (l, r) = f.x.spans[sid];
            if !phrase(
                &words(&f.x.p[l..r]),
                &["every day", "each day", "daily", "chaque jour", "par jour"],
            ) {
                return None;
            }
            src(b).in_units(t.unit?, Unit::from("day")?)?
        } else {
            return None;
        };
        terms.push(time(a)?.mul(count));
    }
    f.proof("active_duration", sum(terms.into_iter())?)
}
fn repeat(f: &Frame<'_>) -> Option<Proof> {
    if !f.plain()
        || has(
            f.focus,
            &[
                "average",
                "moyenne",
                "profit",
                "difference",
                "remaining",
                "left",
                "remainder",
                "reste",
                "restent",
                "other",
                "share",
            ],
        )
    {
        return None;
    }
    let money = has(
        f.q,
        &[
            "cost",
            "spent",
            "spend",
            "earn",
            "earned",
            "money",
            "pay",
            "paid",
            "gagne",
            "gagné",
            "dépense",
            "dépensé",
            "coût",
            "dollars",
            "euros",
        ],
    );
    if let [a, b, c] = f.h {
        if is(b, "day")
            && is(c, "week")
            && b.n.whole()
            && b.n <= N::int(7)
            && period(&f.right[1]) == Unit::from("week")
            && !has(f.q, &["per", "each", "par", "chaque", "day", "jour"])
            && ((a.unit.is_some_and(Unit::money) && money)
                || period(&f.right[0]) == Unit::from("day"))
        {
            let mut amount = src(0);
            if let Some(u) = a.unit.filter(|u| u.money()) {
                amount = amount.mul(scale(u.factor))
            }
            return f.proof("active_days", amount.mul(src(1)).mul(src(2)));
        }
        if a.noun == b.noun
            && a.unit.is_none()
            && is(c, "week")
            && has(&f.left[0], &["every", "each", "chaque", "tous", "toutes"])
            && period(&f.right[1]) == Unit::from("week")
            && has(f.b, &["free", "reward", "gratuit", "gratuite"])
            && !f
                .q
                .split_whitespace()
                .any(|w| super::super::text::lemma(w) == a.noun)
        {
            return f.proof("earned_groups", src(1).mul(src(2)).div(src(0)).floor());
        }
    }
    if let [a, b, c, d] = f.h {
        if a.unit.is_none()
            && b.unit.is_some()
            && b.unit == d.unit
            && c.unit.is_some()
            && has(&f.left[0], &["every", "each", "chaque", "tous", "toutes"])
            && period(&f.right[1]) == c.unit
            && f.q
                .split_whitespace()
                .any(|w| super::super::text::lemma(w) == a.noun)
        {
            return f.proof(
                "source_population",
                src(3).mul(src(0)).div(src(1).mul(src(2))),
            );
        }
        if money
            && a.unit.is_some_and(Unit::money)
            && period(&f.right[0]) == Unit::from("hour")
            && is(b, "hour")
            && is(c, "hour")
            && is(d, "week")
            && d.n == N::int(2)
            && f.contains(&["last week", "semaine dernière"])
            && f.contains(&["this week", "cette semaine"])
        {
            return f.proof(
                "hourly_earnings",
                src(0).mul(scale(a.unit?.factor)).mul(src(1).add(src(2))),
            );
        }
    }
    if let [a, b, c, d, e] = f.h {
        if money
            && a.unit.is_none()
            && b.unit.is_none()
            && is(e, "week")
            && f.contains(&[
                "each day",
                "every day",
                "per day",
                "par jour",
                "chaque jour",
            ])
            && f.any(&["sells", "sell", "vend", "vendu", "vente"])
            && !f.any(&["weekdays", "weekend", "weekday", "except", "sauf"])
        {
            let (batch, price) = if c.unit.is_some_and(Unit::money)
                && d.unit.is_none()
                && f.right[2] == "a"
                && d.n == N::int(12)
                && f.any(&["dozen", "douzaine"])
            {
                (3, 2)
            } else if c.unit.is_none()
                && d.unit.is_some_and(Unit::money)
                && has(&f.right[2], &["packs", "pack", "boxes", "lot", "lots"])
            {
                (2, 3)
            } else {
                return None;
            };
            let count = src(0)
                .mul(src(1))
                .mul(src(4).in_units(e.unit?, Unit::from("day")?)?);
            let packages = f.proof("batches", count.clone().div(src(batch)))?;
            if packages.value == N::ZERO {
                return None;
            }
            return f.proof(
                "periodic_sales",
                count
                    .div(src(batch))
                    .mul(src(price))
                    .mul(scale(f.h[price].unit?.factor)),
            );
        }
    }
    None
}
pub(super) fn solve(f: &Frame<'_>) -> Option<Proof> {
    if let Some(answer) = super::tariff::solve(f) {
        return Some(answer);
    }
    if !f.any(&[
        "weekly", "day", "days", "week", "weeks", "weekday", "weekdays", "daily", "jour", "jours",
        "semaine", "semaines",
    ]) || f.any(&[
        "more",
        "less",
        "fewer",
        "longer",
        "shorter",
        "moins",
        "plus",
        "before",
        "afterwards",
        "overtime",
        "holiday",
        "holidays",
        "increase",
        "decrease",
        "instead",
        "different",
        "off",
    ]) {
        return None;
    }
    days(f)
        .or_else(|| duration(f))
        .or_else(|| spread(f))
        .or_else(|| repeat(f))
}

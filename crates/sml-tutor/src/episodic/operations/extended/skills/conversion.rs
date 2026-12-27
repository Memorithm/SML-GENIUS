//! Normalize physical units and implicit calendar periods. The scale of
//! a month is never guessed in days, and capacity is checked both ways.
use super::super::super::units::Unit;
use super::{flows::period, has, text, Hit, Proof, Task, N};
fn money(a: &Hit) -> bool {
    a.unit.is_some_and(|u| u.money() && u.factor == N::ONE)
}
pub(super) fn solve(q: &str, p: &str, h: &[Hit]) -> Option<Proof> {
    if has(
        q,
        &[
            "fewer",
            "less",
            "more",
            "difference",
            "average",
            "percent",
            "percentage",
            "change",
            "moyenne",
            "écart",
            "plus",
            "moins",
            "reste",
        ],
    ) || has(
        p,
        &[
            "extra",
            "less",
            "more",
            "fewer",
            "another",
            "remaining",
            "except",
            "back",
            "only",
            "break",
            "weekend",
            "weekends",
            "weekday",
            "weekdays",
            "other",
            "between",
            "plus",
            "moins",
            "sauf",
            "reste",
            "same",
        ],
    ) {
        return None;
    }
    if let Some(proof) = rectangle(q, p, h) {
        return Some(proof);
    }
    if h.iter().any(|a| a.multiplier || a.percent) {
        return None;
    }
    if let [a, b, c] = h {
        if money(a)
            && money(c)
            && b.unit.is_none()
            && b.n.whole()
            && b.n > N::ONE
            && has(p, &["price", "cost", "costs", "priced", "prix", "coût"])
            && has(
                p,
                &[
                    "now",
                    "new",
                    "changed",
                    "increased",
                    "decreased",
                    "maintenant",
                    "nouveau",
                ],
            )
            && has(q, &["buy", "afford", "purchase", "acheter"])
            && has(
                p,
                &[
                    "enough",
                    "budget",
                    "saved",
                    "money",
                    "saves",
                    "saving",
                    "économisé",
                ],
            )
        {
            let budget = a.n.mul(b.n)?;
            let units = budget.div(c.n)?.floor();
            return Proof::check(
                Task::PriceRatio,
                "fixed_budget",
                units,
                "floor(price*count/new_price)",
                |x| {
                    let rem = budget.sub(x.mul(c.n)?)?;
                    (rem >= N::ZERO && rem < c.n).then_some(N::ZERO)
                },
            );
        }
        if h.iter()
            .all(|v| v.unit.is_none() && !v.ratio && v.n.whole())
            && has(
                &b.before,
                &[
                    "each", "per", "contains", "holds", "every", "chaque", "contient",
                ],
            )
            && has(
                q,
                &[
                    "left",
                    "remain",
                    "remaining",
                    "drunk",
                    "used",
                    "sold",
                    "eaten",
                    "reste",
                    "consommés",
                    "vendus",
                ],
            )
            && !b.noun.is_empty()
            && c.noun == b.noun
            && a.noun != b.noun
            && q.split_whitespace().any(|w| text::lemma(w) == b.noun)
        {
            let total = a.n.mul(b.n)?;
            return Proof::check(
                Task::Bundles,
                "bundle_balance",
                total.sub(c.n)?,
                "n1*n2-n3",
                |x| x.add(c.n)?.div(b.n)?.sub(a.n),
            );
        }
    }
    if let Some(v) = capacity(q, p, h) {
        return Some(v);
    }
    calendar(q, p, h)
}
fn capacity(q: &str, p: &str, h: &[Hit]) -> Option<Proof> {
    if !has(q, &["many", "combien"])
        || has(
            q,
            &["left", "remain", "each", "per", "par", "restent", "chaque"],
        )
    {
        return None;
    }
    let (n, a, b) = match h {
        [a, b] => (N::ONE, a, b),
        [n, a, b]
            if n.unit.is_none() && n.n.whole() && has(&a.after, &["each", "chacun", "chacune"]) =>
        {
            (n.n, a, b)
        }
        _ => return None,
    };
    let (u, v) = (a.unit?, b.unit?);
    if u.kind != v.kind
        || !matches!(u.kind, "length" | "volume" | "mass")
        || u.factor == v.factor
        || !has(
            p,
            &[
                "weighs", "weigh", "hold", "holds", "contains", "contain", "each", "per", "pèse",
                "chaque", "contient",
            ],
        )
    {
        return None;
    }
    let left = a.n.mul(n)?.mul(u.factor)?;
    let right = b.n.mul(v.factor)?;
    let (capacity, size) = if n == N::ONE && right > left {
        (right, left)
    } else {
        (left, right)
    };
    Proof::check(
        Task::Capacity,
        "capacity_units",
        capacity.div(size)?,
        "normalized_total/normalized_size",
        |x| x.mul(size)?.sub(capacity),
    )
}
fn calendar(q: &str, p: &str, h: &[Hit]) -> Option<Proof> {
    if !has(
        q,
        &[
            "cost",
            "earn",
            "earns",
            "make",
            "spend",
            "paid",
            "pay",
            "money",
            "total",
            "altogether",
            "gagne",
            "dépense",
            "paie",
            "minutes",
            "hours",
            "heures",
            "miles",
            "kilometers",
            "days",
            "jours",
        ],
    ) || has(
        q,
        &["per", "each", "par", "every", "chaque", "remaining", "left"],
    ) {
        return None;
    }
    let [a, b] = h else { return None };
    let (rate, duration) = match (period(a), period(b)) {
        (Some(u), None) if b.unit.is_some_and(|v| v.kind == u.kind) => (a, b),
        (None, Some(u)) if a.unit.is_some_and(|v| v.kind == u.kind) => (b, a),
        _ => return None,
    };
    if !has(p, &["per", "each", "every", "a", "an", "chaque", "par"]) {
        return None;
    }
    let target = q
        .split_whitespace()
        .filter(|w| w.len() > 1)
        .find_map(Unit::from);
    let unit = rate.unit?;
    if has(p, &["an", "a"])
        && (p.contains("for an hour") || p.contains("for a day") || p.contains("for a week"))
    {
        return None;
    }
    let scale = match target {
        Some(t) if t.kind == unit.kind => unit.convert(N::ONE, t)?,
        None if money(rate) => N::ONE,
        _ => return None,
    };
    let times = duration
        .n
        .mul(duration.unit?.factor)?
        .div(period(rate)?.factor)?;
    if times <= N::ZERO {
        return None;
    }
    Proof::check(
        Task::Calendar,
        "rate_periods",
        rate.n.mul(times)?.mul(scale)?,
        "rate*periods*scale",
        |x| x.div(scale)?.div(times)?.sub(rate.n),
    )
}

fn rectangle(q: &str, p: &str, h: &[Hit]) -> Option<Proof> {
    let [a, b] = h else { return None };
    if !has(p, &["rectangle", "rectangular", "rectangulaire"])
        || !has(&format!("{q} {p}"), &["perimeter", "périmètre"])
    {
        return None;
    }
    let (ratio, perimeter) = match (a.multiplier, b.multiplier) {
        (true, false) => (a, b),
        (false, true) => (b, a),
        _ => return None,
    };
    if !has(&ratio.after, &["long", "length", "longueur"])
        || !has(p, &["wide", "width", "largeur"])
        || perimeter.unit.is_none_or(|u| u.kind != "length")
        || ratio.unit.is_some()
        || ratio.n <= N::ONE
        || perimeter.ratio
    {
        return None;
    }
    if q.split_whitespace()
        .filter_map(Unit::from)
        .any(|unit| Some(unit) != perimeter.unit)
    {
        return None;
    }
    let width = perimeter.n.div(N::int(2))?.div(ratio.n.add(N::ONE)?)?;
    let (val, expr) = match (
        has(q, &["length", "longueur"]),
        has(q, &["width", "largeur"]),
    ) {
        (true, false) => (width.mul(ratio.n)?, "perimeter*ratio/(2*(1+ratio))"),
        (false, true) => (width, "perimeter/(2*(1+ratio))"),
        _ => return None,
    };
    Proof::check(Task::Perimeter, "rectangle_side", val, expr, |x| {
        let other = if has(q, &["length", "longueur"]) {
            x.div(ratio.n)?
        } else {
            x.mul(ratio.n)?
        };
        x.add(other)?.mul(N::int(2))?.sub(perimeter.n)
    })
}

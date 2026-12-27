//! Typed count, price and period relations. Ratios stay exact.
use super::super::super::units::Unit;
use super::{has, Hit, Proof, Task, N};
fn cash(h: &Hit) -> bool {
    h.unit.is_some_and(|u| u.money())
}
fn clock(h: &Hit) -> bool {
    h.unit
        .is_some_and(|u| matches!(u.kind, "time" | "calendar"))
}
pub(super) fn period(h: &Hit) -> Option<Unit> {
    let mut words = h.after.split_whitespace();
    while let Some(w) = words.next() {
        if matches!(w, "a" | "an" | "per" | "every" | "each" | "par" | "chaque") {
            let name = words.next()?;
            if let Some(unit) = Unit::from(name).filter(|u| matches!(u.kind, "time" | "calendar")) {
                return Some(unit);
            }
        }
        if let Some(name) = match w {
            "weekly" => Some("week"),
            "monthly" => Some("month"),
            "daily" => Some("day"),
            "hourly" => Some("hour"),
            "annually" | "yearly" => Some("year"),
            _ => None,
        } {
            return Unit::from(name);
        }
    }
    None
}

pub(super) fn solve(q: &str, p: &str, h: &[Hit]) -> Option<Proof> {
    if h.iter().any(|a| a.ratio || a.multiplier)
        || has(
            q,
            &[
                "less",
                "more",
                "fewer",
                "than",
                "moins",
                "plus",
                "except",
                "sauf",
                "difference",
                "average",
                "moyenne",
                "profit",
                "percent",
                "percentage",
                "pourcentage",
            ],
        )
    {
        return None;
    }
    if h.iter().any(clock) {
        return durations(q, p, h);
    }
    if !h.iter().any(cash) {
        return None;
    }
    if h.iter()
        .any(|a| a.unit.is_some_and(|u| !u.money() || u.factor != N::ONE))
        || has(p, &["discount", "tax", "off", "profit", "remise", "coupon"])
    {
        return None;
    }
    let change = has(
        q,
        &[
            "change",
            "left",
            "remaining",
            "remain",
            "back",
            "restant",
            "reste",
            "monnaie",
        ],
    );
    let each = has(
        q,
        &[
            "each", "apiece", "per", "one", "single", "chaque", "par", "unité",
        ],
    );
    if change && !each {
        let (payment, items) = h.split_last()?;
        if !cash(payment)
            || !has(
                &payment.before,
                &[
                    "paid", "pay", "pays", "gave", "gives", "has", "had", "with", "paye", "paie",
                    "donne", "avec",
                ],
            )
        {
            return None;
        }
        let cost = basket(items)?;
        return Proof::check(
            Task::Change,
            "purchase_change",
            payment.n.sub(cost)?,
            "payment-sum(count*price)",
            |x| x.add(cost)?.sub(payment.n),
        );
    }
    if each
        && h.len() == 3
        && h.iter().filter(|a| cash(a)).count() == 1
        && has(
            p,
            &[
                "total",
                "altogether",
                "together",
                "paid",
                "spent",
                "cost",
                "payé",
                "dépensé",
            ],
        )
    {
        let total = h.iter().find(|a| cash(a))?;
        let mut counts = h.iter().filter(|a| !cash(a));
        let a = counts.next()?;
        let b = counts.next()?;
        if b.noun.is_empty()
            || !q
                .split_whitespace()
                .any(|w| super::text::lemma(w) == b.noun)
            || !a.n.whole()
            || !b.n.whole()
            || !has(
                p,
                &["each", "contains", "per", "every", "chaque", "contient"],
            )
        {
            return None;
        }
        return Proof::check(
            Task::UnitPrice,
            "price_per_item",
            total.n.div(a.n)?.div(b.n)?,
            "total/(groups*items)",
            |x| x.mul(b.n)?.mul(a.n)?.sub(total.n),
        );
    }
    if each
        || !has(
            q,
            &[
                "cost",
                "costs",
                "spend",
                "spent",
                "paid",
                "pay",
                "earn",
                "earned",
                "money",
                "total",
                "coûte",
                "paie",
                "payé",
                "dépensé",
            ],
        )
        || !has(
            p,
            &["each", "per", "apiece", "every", "chaque", "par", "pièce"],
        )
        || h.len() < 4
    {
        return None;
    }
    let cost = basket(h)?;
    Proof::check(
        Task::Batches,
        "priced_groups",
        cost,
        "sum(count*price)",
        |x| {
            h.chunks_exact(2)
                .rev()
                .try_fold(x, |v, pair| v.sub(pair[1].n.mul(pair[0].n)?))
        },
    )
}

fn basket(h: &[Hit]) -> Option<N> {
    if h.len() % 2 != 0 {
        return None;
    }
    h.chunks_exact(2).try_fold(N::ZERO, |z, pair| {
        let (a, b) = (&pair[0], &pair[1]);
        if cash(a) || !cash(b) || !a.n.whole() || a.sid != b.sid || a.noun.is_empty() {
            return None;
        }
        z.add(a.n.mul(b.n)?)
    })
}

fn durations(q: &str, p: &str, h: &[Hit]) -> Option<Proof> {
    if has(
        p,
        &[
            "except",
            "less",
            "more",
            "fewer",
            "remaining",
            "left",
            "minus",
            "extra",
            "break",
            "rest",
            "half",
            "overtime",
            "sauf",
            "reste",
            "plus",
            "moins",
        ],
    ) || has(
        q,
        &[
            "left",
            "remaining",
            "rest",
            "remain",
            "per",
            "each",
            "par",
            "chaque",
            "reste",
        ],
    ) {
        return None;
    }
    if has(
        p,
        &["back", "only", "weekdays", "weekend", "weekends", "other"],
    ) || p.contains("an hour") && !h.iter().any(cash)
    {
        return None;
    }
    let mut numerator = None;
    let mut exposure = None;
    let mut links = Vec::new();
    for a in h {
        match (clock(a), period(a)) {
            (false, Some(unit)) if numerator.is_none() => numerator = Some((a, unit)),
            (true, None) if exposure.is_none() => exposure = Some(a),
            (true, Some(unit)) => links.push((a, unit)),
            _ => return None,
        }
    }
    let (price, unit) = numerator?;
    let time = exposure?;
    if cash(price) {
        if !has(
            q,
            &[
                "pay", "paid", "spend", "spent", "earn", "earns", "earned", "money", "make",
                "makes", "made", "cost", "costs", "dollars", "euros", "paie", "gagne", "dépense",
                "salaire",
            ],
        ) || price.unit?.factor != N::ONE
        {
            return None;
        }
    } else if price.noun.is_empty()
        || !q
            .split_whitespace()
            .any(|s| super::text::lemma(s) == price.noun)
    {
        return None;
    }
    let mut periods = time.n;
    let mut source = time.unit?;
    if links.len() > 1 {
        return None;
    }
    if let Some((link, denominator)) = links.first() {
        if link.unit? != unit || source != *denominator {
            return None;
        }
        periods = periods.mul(link.n)?;
        source = link.unit?;
    }
    if unit.kind != source.kind {
        return None;
    }
    let duration = source.convert(periods, unit)?;
    if duration <= N::ZERO {
        return None;
    }
    let rate = price.n;
    let total = rate.mul(duration)?;
    Proof::check(
        Task::Periods,
        "period_product",
        total,
        "rate*converted_duration",
        |x| {
            let elapsed = x.div(rate)?;
            unit.convert(elapsed, source)?.sub(periods)
        },
    )
}

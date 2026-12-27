//! Integrate a tariff in the requested period. Do not mix currencies,
//! calendar months with fixed days, or one-time costs with recurring costs.
use super::super::{rates::period, text};
use super::*;
fn cash(h: &Hit, i: usize) -> Option<Expr> {
    let u = h.unit.filter(|u| u.money())?;
    Some(if u.factor == N::ONE {
        src(i)
    } else {
        src(i).mul(scale(u.factor))
    })
}
fn month_count(f: &Frame<'_>) -> Option<Expr> {
    let month = Unit::from("month")?;
    let span = |u: &Unit| u.kind == "calendar";
    let mut spans =
        f.h.iter()
            .enumerate()
            .filter(|(_, t)| t.unit.filter(span).is_some());
    if let Some((i, t)) = spans.next() {
        if spans.next().is_some() || !t.n.whole() || t.sid.is_some() {
            return None;
        }
        return src(i).in_units(t.unit?, month);
    }
    if f.contains(&[
        "a year",
        "one year",
        "each year",
        "per year",
        "un an",
        "par an",
        "chaque année",
    ]) && !has(f.focus, &["month", "monthly", "mois"])
    {
        return num(1).in_units(Unit::from("year")?, month);
    }
    None
}
fn monthly(f: &Frame<'_>) -> Option<Proof> {
    if !f.any(&["month", "monthly", "mois"])
        || !has(f.focus, &["much", "money", "combien", "coût"])
        || f.any(&[
            "average",
            "mean",
            "moyenne",
            "longer",
            "interest",
            "intérêt",
            "tax",
            "taxes",
            "discount",
            "off",
            "half",
            "double",
            "twice",
            "less",
            "more",
            "extra",
            "bonus",
            "raises",
            "increase",
            "decrease",
        ])
    {
        return None;
    }
    let months = month_count(f)?;
    let rate = |i: usize| {
        period(&f.right[i]) == Unit::from("month") || period(&f.left[i]) == Unit::from("month")
    };
    let money = |i: usize| cash(&f.h[i], i);
    match f.h {
        [fraction, _]
            if fraction.percent
                && fraction.n <= N::ONE
                && rate(1)
                && has(f.focus, &["pay", "paie", "payer"])
                && has(&f.left[0], &["pay", "payer", "paie"]) =>
        {
            f.proof("monthly_share", money(1)?.mul(src(0)).mul(months))
        }
        [a, b]
            if a.unit.is_some_and(Unit::money)
                && b.unit.is_some_and(Unit::money)
                && rate(0)
                && rate(1)
                && f.plain() =>
        {
            let gap = money(0)?.sub(money(1)?);
            if has(f.focus, &["difference", "différence", "écart"]) {
                return f.proof("annual_difference", gap.abs().mul(months));
            }
            if has(
                f.focus,
                &["save", "saves", "savings", "économise", "épargne"],
            ) && f.any(&["paycheck", "salary", "income", "salaire"])
                && has(&f.left[1], &["expenses", "spends", "dépenses", "dépense"])
            {
                return f.proof("annual_savings", gap.mul(months));
            }
            None
        }
        [a, b, c]
            if f.plain()
                && a.n.whole()
                && a.unit.is_none()
                && rate(0)
                && b.unit.is_some_and(Unit::money)
                && c.unit.is_some_and(|u| u.kind == "calendar") =>
        {
            let product = f.right[1].split_whitespace().collect::<Vec<_>>();
            if !product.windows(2).any(|s| {
                matches!(s[0], "per" | "each" | "par" | "chaque") && text::lemma(s[1]) == a.noun
            }) {
                return None;
            }
            f.proof("monthly_units", src(0).mul(money(1)?).mul(months))
        }
        [a, b, c]
            if f.plain()
                && a.n.whole()
                && a.unit.is_none()
                && rate(1)
                && rate(2)
                && b.unit.is_some_and(Unit::money)
                && c.unit.is_some_and(Unit::money)
                && has(&f.left[1], &["each", "chacun"])
                && has(&f.left[2], &["rents", "pays", "costs", "paie", "loue"])
                && has(f.focus, &["profit", "bénéfice"]) =>
        {
            f.proof(
                "monthly_margin",
                src(0).mul(money(1)?).sub(money(2)?).mul(months),
            )
        }
        [a, b, c]
            if f.plain()
                && a.unit.is_some_and(Unit::money)
                && b.unit.is_some_and(Unit::money)
                && c.unit.is_some_and(|u| u.kind == "calendar") =>
        {
            let once = |i: usize| {
                phrase(
                    &format!("{} {}", f.left[i], f.right[i]),
                    &[
                        "down payment",
                        "one time",
                        "upfront",
                        "initial fee",
                        "frais fixes",
                        "frais initiaux",
                        "acompte",
                    ],
                )
            };
            if once(0) == once(1) {
                return None;
            }
            let i = usize::from(once(0));
            if !rate(i) {
                return None;
            }
            f.proof(
                "initial_plus_recurring",
                money(i)?.mul(months).add(money(1 - i)?),
            )
        }
        _ => None,
    }
}
fn hourly(f: &Frame<'_>) -> Option<Proof> {
    let hour = Unit::from("hour")?;
    if let [a, b] = f.h {
        if a.unit.is_some_and(Unit::money)
            && b.unit.is_some_and(|u| u.kind == "time")
            && f.plain()
            && has(f.focus, &["earn", "make", "paid", "gagne", "gagner"])
            && has(&f.right[0], &["per", "par", "each", "chaque"])
            && has(&f.left[1], &["takes", "prend", "faut"])
        {
            let period = period(f.focus)?;
            let item = f.right[0]
                .split_whitespace()
                .skip_while(|w| !matches!(*w, "per" | "par" | "each" | "chaque"))
                .nth(1)?;
            if Unit::from(item).is_some() || !has(&f.right[1], &[item]) {
                return None;
            }
            return f.proof(
                "piece_rate",
                cash(a, 0)?
                    .mul(num(1).in_units(period, b.unit?)?)
                    .div(src(1)),
            );
        }
    }
    if !f.any(&["overtime", "supplémentaires"]) || period(&f.right[0]) != Some(hour) {
        return None;
    }
    let regular = cash(&f.h[0], 0)?;
    match f.h {
        [_, hours, limit, mult, goal]
            if hours.unit == Some(hour)
                && limit.unit == Some(hour)
                && mult.multiplier
                && mult.n > N::ONE
                && goal.unit.is_some_and(Unit::money)
                && has(&f.left[2], &["over", "above", "beyond", "delà"])
                && hours.n > limit.n
                && period(&f.right[1]) == Unit::from("week")
                && has(f.focus, &["weeks", "semaines"]) =>
        {
            let paid = src(2).add(src(1).sub(src(2)).mul(src(3)));
            f.proof("weeks_with_overtime", cash(goal, 4)?.div(regular.mul(paid)))
        }
        [_, premium, limit, weeks @ ..]
            if !weeks.is_empty()
                && f.plain()
                && period(&f.right[1]) == Some(hour)
                && premium.unit.is_some_and(Unit::money)
                && has(&f.left[2], &["over", "above", "beyond", "delà"])
                && (limit.unit.is_none() || limit.unit == Some(hour))
                && has(f.focus, &["earn", "make", "paid", "gagne", "gagner"])
                && has(&f.right[1], &["overtime", "supplémentaires"]) =>
        {
            let mut pay = num(0);
            for (i, h) in weeks.iter().enumerate() {
                if h.unit != Some(hour) || !has(&f.right[3 + i], &["week", "semaine"]) {
                    return None;
                }
                let weekly = if h.n > limit.n {
                    regular
                        .clone()
                        .mul(src(2))
                        .add(cash(premium, 1)?.mul(src(3 + i).sub(src(2))))
                } else {
                    regular.clone().mul(src(3 + i))
                };
                pay = pay.add(weekly);
            }
            f.proof("weekly_overtime", pay)
        }
        _ => None,
    }
}
pub(super) fn solve(f: &Frame<'_>) -> Option<Proof> {
    let mut currencies =
        f.h.iter()
            .filter_map(|a| a.unit.filter(|u| u.money()))
            .map(|t| t.kind);
    let kind = currencies.next()?;
    if !currencies.all(|u| u == kind)
        || has(f.focus, &["cents", "centimes", "pence"])
        || f.q
            .split_whitespace()
            .filter_map(Unit::from)
            .any(|u| u.money() && u.kind != kind)
    {
        return None;
    }
    monthly(f).or_else(|| hourly(f))
}

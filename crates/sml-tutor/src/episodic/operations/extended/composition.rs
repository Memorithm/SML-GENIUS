//! Compound templates use annotated roles. Never reorder operands
//! according to a proposed answer. The caller retains the original spans.
use super::{any, contains, negative, rate, result, sum, target, Args, Hit, ResultValue, Unit, N};
fn money(x: &Hit) -> bool {
    x.unit.is_some_and(Unit::money)
}
fn time(x: &Hit) -> bool {
    x.unit
        .is_some_and(|u| matches!(u.kind, "time" | "calendar"))
}

fn repeated(q: &str, p: &str, a: Args<'_>) -> ResultValue {
    let [x, y] = a else { return None };
    if !time(x) && !time(y) {
        return None;
    }
    let multiplier = if any(p, &["doubles", "doubled", "doublent"]) {
        N::int(2)
    } else if any(p, &["triples", "tripled", "triplent"]) {
        N::int(3)
    } else {
        return None;
    };
    let (base, k) = if time(x) { (y.n, x.n) } else { (x.n, y.n) };
    if !any(
        p,
        &["every", "each", "per", "daily", "weekly", "chaque", "par"],
    ) || k < N::ZERO
    {
        return None;
    }
    let scale = multiplier.pow(k)?;
    if any(
        q,
        &[
            "originally",
            "initially",
            "start",
            "beginning",
            "départ",
            "initial",
        ],
    ) {
        result("initial", base.div(scale)?)
    } else {
        result("growth", base.mul(scale)?)
    }
}

fn installments(q: &str, p: &str, a: Args<'_>) -> ResultValue {
    let [total, deposit, instalment] = a else {
        return None;
    };
    if !(any(q, &["months", "weeks", "mois", "semaines"])
        && any(
            p,
            &[
                "payment",
                "down",
                "payments",
                "deposit",
                "acompte",
                "versement",
                "installments",
                "reste",
                "rest",
            ],
        ))
    {
        return None;
    }
    let u = total.unit?;
    if !u.money() || !rate(instalment) {
        return None;
    }
    let balance = total.n.sub(deposit.unit?.convert(deposit.n, u)?)?;
    let due = instalment.unit?.convert(instalment.n, u)?;
    if balance < N::ZERO || due <= N::ZERO {
        return None;
    }
    result("installments", balance.div(due)?.ceil())
}

fn priced(q: &str, p: &str, a: Args<'_>) -> ResultValue {
    let cash: Vec<_> = a.iter().copied().filter(|x| money(x)).collect();
    let items: Vec<_> = a.iter().copied().filter(|x| !money(x)).collect();
    let unit = target(q)
        .filter(|u| u.money())
        .or_else(|| cash.first()?.unit)?;
    let value = |x: &Hit| x.unit?.convert(x.n, unit);
    if let ([first, second], [qty]) = (cash.as_slice(), items.as_slice()) {
        if any(
            p,
            &[
                "fee", "fees", "fixed", "base", "forfait", "fixe", "frais", "charge", "plus",
            ],
        ) {
            let fixed = |t: &Hit| {
                t.before
                    .split_whitespace()
                    .rev()
                    .take_while(|w| !w.starts_with(|c: char| c.is_ascii_digit()))
                    .any(|w| {
                        matches!(
                            w,
                            "fee" | "fees" | "fixed" | "base" | "forfait" | "fixe" | "frais"
                        )
                    })
            };
            // A service fee "per order" remains fixed relative to items.
            let (fee, price) = match (fixed(first), fixed(second)) {
                (true, false) => (first, second),
                (false, true) => (second, first),
                _ if rate(second) && !rate(first) => (first, second),
                _ if rate(first) && !rate(second) => (second, first),
                _ => return None,
            };
            let mut amount = qty.n;
            if time(qty) {
                let mut words = price.after.split_whitespace();
                let period = words
                    .find(|&w| {
                        matches!(w, "per" | "par" | "each" | "every" | "a" | "an" | "chaque")
                    })
                    .and_then(|_| words.next())
                    .and_then(Unit::from)?;
                amount = qty.unit?.convert(qty.n, period)?;
            }
            return result(
                "fixed_plus_variable",
                value(fee)?.add(value(price)?.mul(amount)?)?,
            );
        }
    }
    if let ([first, second], [limit, quantity]) = (cash.as_slice(), items.as_slice()) {
        if any(p, &["first", "premiers", "premières"])
            && any(
                p,
                &[
                    "remaining",
                    "rest",
                    "beyond",
                    "following",
                    "reste",
                    "suivants",
                ],
            )
            && limit.n >= N::ZERO
            && quantity.n >= N::ZERO
        {
            let lo = limit.n.min(quantity.n);
            return result(
                "tiered_price",
                lo.mul(value(first)?)?
                    .add(quantity.n.sub(lo)?.mul(value(second)?)?)?,
            );
        }
    }
    if cash.len() == items.len() + 1
        && items.len() >= 2
        && any(q, &["change", "left", "remaining", "monnaie", "reste"])
    {
        let (budget, pairs) = if money(a[0]) && !rate(a[0]) {
            (a[0], &a[1..])
        } else if money(a[a.len() - 1]) {
            (a[a.len() - 1], &a[..a.len() - 1])
        } else {
            return None;
        };
        let mut balance = value(budget)?;
        for pair in pairs.chunks_exact(2) {
            let (n, cost) = if money(pair[0]) {
                (pair[1], pair[0])
            } else {
                (pair[0], pair[1])
            };
            if money(n) || !money(cost) || n.sid != cost.sid {
                return None;
            }
            balance = balance.sub(n.n.mul(value(cost)?)?)?;
        }
        return result("purchase_balance", balance);
    }
    None
}

fn travel(q: &str, p: &str, a: Args<'_>) -> ResultValue {
    let length = |t: &Hit| t.unit.is_some_and(|u| u.kind == "length");
    let distance = |x: &Hit, d: Unit| x.unit?.convert(x.n, d);
    let hour = Unit::from("hour")?;
    if a.len() >= 4 && a.len() % 2 == 0 && any(q, &["speed", "vitesse"]) {
        let mut total = N::ZERO;
        let mut duration = N::ZERO;
        let d = q
            .split_whitespace()
            .find_map(Unit::from)
            .filter(|u| u.kind == "length")
            .or_else(|| a[0].unit)?;
        if d.kind != "length" {
            return None;
        }
        let period = target(q).filter(|u| u.kind == "time").unwrap_or(hour);
        for pair in a.chunks_exact(2) {
            let (x, y) = if length(pair[0]) {
                (pair[0], pair[1])
            } else {
                (pair[1], pair[0])
            };
            total = total.add(distance(x, d)?)?;
            duration = duration.add(distance(y, period)?)?;
        }
        return result("mean_speed", total.div(duration)?);
    }
    if let [v, h, m] = a {
        if length(v) && time(h) && time(m) && contains(p, &["per hour", "par heure", "km h"]) {
            let duration = distance(h, hour)?.add(distance(m, hour)?)?;
            let u = target(q).unwrap_or(v.unit?);
            return result("compound_duration", distance(v, u)?.mul(duration)?);
        }
    }
    if contains(q, &["round trip", "aller retour", "allers retours"]) {
        let (x, n) = match a {
            [d] => (*d, N::ONE),
            [d, count] if count.unit.is_none() => (*d, count.n),
            _ => return None,
        };
        if length(x) {
            return result(
                "round_trip",
                distance(x, target(q).unwrap_or(x.unit?))?
                    .mul(n)?
                    .mul(N::int(2))?,
            );
        }
    }
    None
}

fn sequential_shares(q: &str, p: &str, a: Args<'_>) -> ResultValue {
    let (parts, other): (Vec<_>, Vec<_>) = a.iter().copied().partition(|x| x.ratio);
    if parts.is_empty() || parts.iter().any(|t| t.n < N::ZERO || t.n > N::ONE) {
        return None;
    }
    let remain = any(
        q,
        &["remaining", "remain", "left", "reste", "restent", "restant"],
    );
    if let ([x, y], [base]) = (parts.as_slice(), other.as_slice()) {
        if remain
            && any(
                p,
                &[
                    "rest",
                    "remaining",
                    "remainder",
                    "reste",
                    "restants",
                    "restant",
                ],
            )
        {
            return result(
                "successive_remainders",
                base.n.mul(N::ONE.sub(x.n)?)?.mul(N::ONE.sub(y.n)?)?,
            );
        }
        if !remain
            && !any(
                p,
                &[
                    "tax", "discount", "off", "price", "cost", "tip", "fee", "increase", "growth",
                    "remise", "tva", "prix", "hausse", "up", "drops",
                ],
            )
            && any(p, &["of", "des", "du", "de"])
        {
            return result("nested_shares", base.n.mul(x.n)?.mul(y.n)?);
        }
    }
    if let ([part], [n, extra]) = (parts.as_slice(), other.as_slice()) {
        if remain
            && (negative(extra)
                || any(
                    &extra.before,
                    &["away", "gives", "donates", "uses", "vend", "utilise"],
                ))
        {
            return result(
                "remainder_minus",
                n.n.mul(N::ONE.sub(part.n)?)?.sub(extra.n)?,
            );
        }
        if any(p, &["each", "per", "chacun", "par", "every", "chaque"])
            && !money(n)
            && !money(extra)
            && !time(extra)
            && !time(n)
        {
            let gross = n.n.mul(extra.n)?;
            let share = if remain { N::ONE.sub(part.n)? } else { part.n };
            return result("product_share", gross.mul(share)?);
        }
    }
    None
}
pub(super) fn compose(q: &str, p: &str, a: Args<'_>) -> ResultValue {
    if a.iter().any(|x| x.ratio) {
        return sequential_shares(q, p, a);
    }
    if let Some(value) = repeated(q, p, a).or_else(|| travel(q, p, a)) {
        return Some(value);
    }
    if a.iter().any(|x| money(x)) {
        return installments(q, p, a).or_else(|| priced(q, p, a));
    }
    if let [x, y, z] = a {
        if any(p, &["empty", "vacant", "unused", "vides", "inoccupés"])
            && any(q, &["occupied", "taken", "used", "occupés", "utilisés"])
            && any(p, &["rows", "groups", "rangées", "groupes"])
        {
            return result("capacity_used", x.n.mul(y.n)?.sub(z.n)?);
        }
        if any(
            &y.before,
            &["plus", "additional", "extra", "supplémentaires"],
        ) && rate(y)
            && z.sid.is_none()
        {
            return result("fixed_plus_variable", x.n.add(y.n.mul(z.n)?)?);
        }
    }
    if let [values @ .., goal] = a {
        if values.len() >= 2
            && goal.sid.is_none()
            && any(q, &["average", "mean", "moyenne"])
            && any(
                q,
                &[
                    "required",
                    "needed",
                    "need",
                    "faut",
                    "obtenir",
                    "nécessaire",
                ],
            )
        {
            let skip =
                usize::from(values[0].spelled && values[0].n == N::int(values.len() as i64 - 1));
            let scores = &values[skip..];
            let v = scores.iter().map(|t| t.n).collect::<Vec<_>>();
            return result(
                "missing_score",
                goal.n.mul(N::int((v.len() + 1) as i64))?.sub(sum(&v)?)?,
            );
        }
    }
    None
}

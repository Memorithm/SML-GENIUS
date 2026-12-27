//! Prices, ratios and percentage changes with checked denominators.
use super::{any, common, contains, rate, result, target, Args, Hit, ResultValue, Unit, N};
const DOWN: &[&str] = &[
    "discount",
    "discounted",
    "reduced",
    "reduction",
    "decrease",
    "decreased",
    "lost",
    "drops",
    "falls",
    "drop",
    "baisse",
    "off",
    "réduction",
    "remise",
    "diminue",
    "diminution",
    "soldé",
    "rabais",
];
const UP: &[&str] = &[
    "increase",
    "increased",
    "increases",
    "markup",
    "tax",
    "taxes",
    "tip",
    "raise",
    "growth",
    "up",
    "gains",
    "rises",
    "grows",
    "interest",
    "tva",
    "taxe",
    "hausse",
    "augmente",
    "augmentation",
    "majoration",
    "intérêts",
];
fn factor(r: N, down: bool) -> Option<N> {
    if down {
        N::ONE.sub(r)
    } else {
        N::ONE.add(r)
    }
}
fn direction(s: &str) -> Option<bool> {
    let d = any(s, DOWN);
    (d != any(s, UP)).then_some(d)
}
fn local_direction(t: &Hit) -> Option<bool> {
    let (b, a) = (
        t.before.split_whitespace().next_back()?,
        t.after.split_whitespace().next().unwrap_or(""),
    );
    direction(a)
        .or_else(|| direction(b))
        .or_else(|| direction(&t.before))
        .or_else(|| direction(&t.after))
}
pub(super) fn proportions(q: &str, p: &str, a: Args<'_>) -> ResultValue {
    let (parts, base): (Vec<_>, Vec<_>) = a.iter().copied().partition(|x| x.ratio);
    if parts.is_empty() {
        if a.len() != 2 {
            return None;
        }
        let v = common(a, None)?;
        let change = any(
            q,
            &[
                "change",
                "increase",
                "growth",
                "decrease",
                "variation",
                "augmentation",
                "baisse",
            ],
        );
        let r = if change {
            let v = v[1].sub(v[0])?.div(v[0])?;
            if any(q, &["decrease", "baisse"]) {
                v.abs()
            } else {
                v
            }
        } else if contains(p, &["out of", " sur "]) || contains(q, &["out of", " sur "]) {
            v[0].div(v[1])?
        } else {
            v[1].div(v[0])?
        };
        return result("percentage", r.mul(N::int(100))?);
    }
    let remaining = any(
        q,
        &[
            "remaining",
            "left",
            "remain",
            "remains",
            "reste",
            "restent",
            "restant",
            "restante",
        ],
    );
    let amount_only = contains(
        q,
        &[
            "how much is the discount",
            "how much was the discount",
            "amount saved",
            "montant de la remise",
            "montant de la tva",
            "montant de la réduction",
        ],
    ) || any(q, &["save", "saved", "économie", "économise"]);
    if parts.len() == 1
        && base.len() == 2
        && any(
            p,
            &["each", "apiece", "chacun", "chacune", "pièce", "unité"],
        )
        && base
            .iter()
            .filter(|x| x.unit.is_some_and(Unit::money))
            .count()
            == 1
    {
        let gross = base[0].n.mul(base[1].n)?;
        let r = parts[0].n;
        if amount_only {
            return result("share", gross.mul(r)?);
        }
        return result("adjusted_product", gross.mul(factor(r, direction(p)?)?)?);
    }
    if let [r] = parts.as_slice() {
        if let [v, k] = base.as_slice() {
            if k.n.whole()
                && k.n >= N::ZERO
                && k.unit
                    .is_some_and(|u| matches!(u.kind, "time" | "calendar"))
                && any(
                    p,
                    &[
                        "yearly", "annually", "monthly", "every", "each", "par", "chaque", "per",
                    ],
                )
            {
                return result(
                    "compound_growth",
                    v.n.mul(factor(r.n, direction(p)?)?.pow(k.n)?)?,
                );
            }
        }
    }
    let [base] = base.as_slice() else { return None };
    let mut value = base.n;
    if let [t] = parts.as_slice() {
        let r = t.n;
        if amount_only {
            return result("share", value.mul(r)?);
        }
        if contains(
            q,
            &[
                "original price",
                "original value",
                "prix initial",
                "prix d origine",
                "avant la remise",
            ],
        ) {
            return result("reverse_percentage", value.div(factor(r, direction(p)?)?)?);
        }
        let adjustment = direction(p).or_else(|| direction(q));
        if remaining || adjustment == Some(true) {
            return result("decrease", value.mul(N::ONE.sub(r)?)?);
        }
        if adjustment == Some(false) {
            return result("increase", value.mul(N::ONE.add(r)?)?);
        }
        if contains(
            q,
            &[
                "how many in all",
                "how many in total",
                "combien au total",
                "total number",
            ],
        ) && contains(p, &[" is ", " are ", " représente", " représentent"])
        {
            return result("reverse_share", value.div(r)?);
        }
        if t.percent
            || any(p, &["of", "de", "des", "du", "d", "half", "moitié"])
            || any(q, &["of", "de", "des", "du", "half", "moitié"])
        {
            return result("share", value.mul(r)?);
        }
        return None;
    }
    if parts.len() > 6 {
        return None;
    }
    for t in parts {
        value = value.mul(factor(t.n, local_direction(t)?)?)?;
    }
    result("compound_percentage", value)
}

pub(super) fn monetary(q: &str, p: &str, a: Args<'_>) -> ResultValue {
    let base = a.iter().filter_map(|x| x.unit).find(|u| u.money())?;
    let unit = target(q).filter(|u| u.money()).unwrap_or(base);
    let convert = |t: &Hit| t.unit?.convert(t.n, unit);
    let (prices, counts): (Vec<_>, Vec<_>) = a
        .iter()
        .copied()
        .partition(|x| x.unit.is_some_and(Unit::money));
    let cost = any(
        q,
        &[
            "cost",
            "costs",
            "spend",
            "spent",
            "pay",
            "paid",
            "earn",
            "earns",
            "make",
            "revenue",
            "earned",
            "price",
            "money",
            "dollars",
            "euros",
            "coût",
            "coûte",
            "coûtent",
            "paie",
            "payer",
            "dépense",
            "dépensé",
            "prix",
            "gagne",
            "total",
            "amount",
        ],
    );
    let per = any(
        q,
        &[
            "per", "each", "apiece", "chacune", "chacun", "unitaire", "pièce",
        ],
    );
    let change = any(
        q,
        &["change", "left", "remain", "remaining", "reste", "monnaie"],
    );
    if prices.len() == 1 && counts.len() == 1 {
        let v = convert(prices[0])?;
        let n = counts[0].n;
        if per && !rate(prices[0]) {
            return result("unit_price", v.div(n)?);
        }
        if rate(prices[0])
            || cost
            || any(
                p,
                &["per", "each", "apiece", "pièce", "chacun", "chacune", "par"],
            )
        {
            return result("product", v.mul(n)?);
        }
    }
    if a.len() == 2
        && prices.len() == 2
        && (any(q, &["afford", "buy", "acheter", "achète"]) || q.starts_with("how many"))
    {
        let (x, y) = (convert(prices[0])?, convert(prices[1])?);
        if x < N::ZERO || y < N::ZERO {
            return None;
        }
        let (amount, price) = if rate(prices[0]) {
            (y, x)
        } else if rate(prices[1]) {
            (x, y)
        } else {
            return None;
        };
        return result("capacity", amount.div(price)?.floor());
    }
    if prices.len() == 1 && counts.len() == 2 && cost && !per {
        let price = convert(prices[0])?;
        if contains(p, &[" for ", " pour "]) && counts[1].sid.is_none() && !rate(prices[0]) {
            return result("proportion", price.div(counts[0].n)?.mul(counts[1].n)?);
        }
        if a.iter().filter(|t| rate(t)).count() >= 2
            || contains(p, &["a day", "per day", "each day", "par jour"])
        {
            return result("product_chain", price.mul(counts[0].n)?.mul(counts[1].n)?);
        }
    }
    if prices.len() == 2
        && counts.len() == 1
        && (change || any(q, &["profit", "benefit", "bénéfice"]))
    {
        let (single, total) = if rate(prices[0]) {
            (prices[0], prices[1])
        } else if rate(prices[1]) {
            (prices[1], prices[0])
        } else {
            return None;
        };
        let item = convert(single)?.mul(counts[0].n)?;
        let amount = convert(total)?;
        return result(
            "balance",
            if change {
                amount.sub(item)?
            } else {
                amount.sub(item)?.abs()
            },
        );
    }
    if a.len() >= 4 && a.len() % 2 == 0 && prices.len() == counts.len() && cost && !per {
        let mut total = N::ZERO;
        for pair in a.chunks_exact(2) {
            let (c, m) = if pair[0].unit.is_some_and(Unit::money) {
                (pair[1], pair[0])
            } else {
                (pair[0], pair[1])
            };
            if c.unit.is_some_and(Unit::money) || m.sid != c.sid {
                return None;
            }
            total = total.add(c.n.mul(convert(m)?)?)?;
        }
        return result("sum_products", total);
    }
    None
}

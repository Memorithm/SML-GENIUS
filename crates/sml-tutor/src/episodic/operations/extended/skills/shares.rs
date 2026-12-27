//! Percent denominators and ordered fractions of the remaining stock.
use super::{has, Hit, Proof, Task, N};
pub(super) fn solve(q: &str, p: &str, h: &[Hit]) -> Option<Proof> {
    if h.iter().any(|a| a.multiplier) {
        return None;
    }
    if has(q, &["percent", "percentage", "pourcentage"]) && !h.iter().any(|a| a.ratio) {
        let [a, b] = h else { return None };
        if a.unit != b.unit || a.n == b.n {
            return None;
        }
        let hundred = N::int(100);
        if has(
            q,
            &[
                "increase",
                "decrease",
                "increased",
                "decreased",
                "change",
                "growth",
                "augmentation",
                "baisse",
                "réduction",
            ],
        ) && has(
            p,
            &[
                "originally",
                "now",
                "before",
                "from",
                "increased",
                "decreased",
                "was",
                "était",
                "maintenant",
            ],
        ) {
            let change = b.n.sub(a.n)?.abs();
            return Proof::check(
                Task::Growth,
                "percentage_change",
                change.mul(hundred)?.div(a.n)?,
                "100*abs(n2-n1)/n1",
                |x| x.mul(a.n)?.div(hundred)?.sub(change),
            );
        }
        if has(
            q,
            &[
                "less",
                "more",
                "than",
                "difference",
                "remaining",
                "left",
                "profit",
                "off",
                "discount",
                "plus",
                "moins",
                "reste",
            ],
        ) || !has(q, &["of", "des", "de", "du"])
        {
            return None;
        }
        let total = a.n.max(b.n);
        let part = a.n.min(b.n);
        return Proof::check(
            Task::Percent,
            "percentage_of_total",
            part.mul(hundred)?.div(total)?,
            "100*min(n1,n2)/max(n1,n2)",
            |x| x.mul(total)?.div(hundred)?.sub(part),
        );
    }
    if let Some(proof) = price(q, p, h) {
        return Some(proof);
    }
    if !has(
        &format!("{p} {q}"),
        &[
            "rest",
            "remaining",
            "remains",
            "left",
            "remain",
            "kept",
            "reste",
            "restant",
            "restants",
            "restent",
            "reste-t-il",
        ],
    ) || has(
        q,
        &["each", "more", "less", "than", "chacun", "plus", "moins"],
    ) || !h.iter().any(|a| a.ratio)
    {
        return None;
    }
    if has(p, &["each", "per", "every", "par", "chaque"]) {
        return None;
    }
    let (start, rest) = h.split_first()?;
    if start.sid.is_none()
        || start.ratio
        || start.multiplier
        || !start.n.whole()
        || has(
            p,
            &[
                "increased",
                "grew",
                "added",
                "extra",
                "additional",
                "gained",
                "more",
                "received",
                "than",
                "double",
                "ajoute",
                "augmente",
                "plus",
            ],
        )
    {
        return None;
    }
    let mut value = start.n;
    let mut spent = N::ZERO;
    let mut program = "n1".to_string();
    let mut final_part = None;
    for (i, a) in rest.iter().enumerate() {
        let index = i + 2;
        let debit = if a.ratio {
            if a.n >= N::ONE {
                return None;
            }
            if i == 0
                || has(
                    &a.after,
                    &[
                        "remaining",
                        "remainder",
                        "rest",
                        "left",
                        "reste",
                        "restants",
                        "restant",
                    ],
                )
            {
                program = format!("({program}*(1-n{index}))");
                value.mul(a.n)?
            } else if has(
                &a.after,
                &[
                    "original",
                    "initial",
                    "all",
                    "total",
                    "originale",
                    "initiale",
                ],
            ) || (a.percent && !has(p, &["then", "after", "ensuite", "puis"]))
            {
                program = format!("({program}-(n1*n{index}))");
                start.n.mul(a.n)?
            } else {
                return None;
            }
        } else {
            if a.unit != start.unit || (a.unit.is_none() && a.noun != start.noun) || !a.n.whole() {
                return None;
            }
            program = format!("({program}-n{index})");
            a.n
        };
        if !debit.whole() && !start.unit.is_some_and(|u| u.money()) {
            return None;
        }
        if a.ratio
            && i + 1 == rest.len()
            && has(
                &a.after,
                &["remaining", "remainder", "left", "restant", "reste"],
            )
            && has(
                q,
                &[
                    "get", "receive", "pick", "eat", "take", "use", "spend", "obtient", "reçoit",
                    "prend",
                ],
            )
            && !has(
                q,
                &[
                    "left",
                    "remaining",
                    "remain",
                    "reste",
                    "restent",
                    "kept",
                    "keep",
                ],
            )
        {
            final_part = Some((value, debit, a.n));
        }
        spent = spent.add(debit)?;
        value = value.sub(debit)?;
        if value < N::ZERO {
            return None;
        }
    }
    if let Some((stock, share, factor)) = final_part {
        return Proof::check(
            Task::Remainder,
            "last_fraction",
            share,
            "remaining*last_ratio",
            |x| x.div(factor)?.sub(stock),
        );
    }
    Proof::check(Task::Remainder, "fractional_stock", value, program, |x| {
        x.add(spent)?.sub(start.n)
    })
}

fn price(q: &str, p: &str, h: &[Hit]) -> Option<Proof> {
    let [a, b] = h else { return None };
    let (price, fraction) = match (a.percent, b.percent) {
        (true, false) => (b, a),
        (false, true) => (a, b),
        _ => return None,
    };
    if !price.unit.is_some_and(|u| u.money() && u.factor == N::ONE)
        || fraction.n >= N::ONE
        || has(
            q,
            &[
                "percent",
                "percentage",
                "discount",
                "tax",
                "savings",
                "difference",
                "extra",
                "save",
                "per",
                "each",
            ],
        )
    {
        return None;
    }
    let lowered = has(
        p,
        &[
            "discount",
            "off",
            "less",
            "cheaper",
            "decrease",
            "reduction",
            "remise",
            "réduction",
            "baisse",
        ],
    );
    let raised = has(
        p,
        &[
            "more",
            "increase",
            "markup",
            "raise",
            "increased",
            "tax",
            "augmentation",
            "hausse",
        ],
    );
    if has(&price.before, &["left", "remaining", "kept"])
        && has(p, &["spent", "paid", "donated", "gave", "used"])
        && !lowered
        && !raised
    {
        let whole = price.n.div(N::ONE.sub(fraction.n)?)?;
        return Proof::check(
            Task::InverseShare,
            "recover_gross",
            whole,
            "net/(1-share)",
            |x| x.sub(x.mul(fraction.n)?)?.sub(price.n),
        );
    }
    if lowered == raised {
        return None;
    }
    let factor = if raised {
        N::ONE.add(fraction.n)?
    } else {
        N::ONE.sub(fraction.n)?
    };
    if has(
        q,
        &[
            "original",
            "originally",
            "before",
            "initial",
            "initially",
            "avant",
        ],
    ) {
        return Proof::check(
            Task::InverseShare,
            "recover_price",
            price.n.div(factor)?,
            "net/factor",
            |x| x.mul(factor)?.sub(price.n),
        );
    }
    if !has(
        q,
        &[
            "paid", "pay", "cost", "price", "spent", "spend", "spends", "now", "costs", "prix",
            "paie", "coûte", "dépense",
        ],
    ) {
        return None;
    }
    Proof::check(
        Task::AdjustedPrice,
        "adjusted_price",
        price.n.mul(factor)?,
        "price*factor",
        |x| x.div(factor)?.sub(price.n),
    )
}

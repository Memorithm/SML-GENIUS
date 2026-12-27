//! Alternate syntactic roles, opt-in. The original source, offsets,
//! dimensions, evidence and parent protection stay in force.
use super::{ledger::Context, *};

fn container(x: &Problem) -> Option<Proof> {
    let [a, b] = &x.hits[..] else { return None };
    if a.sid? == b.sid?
        || !matches!(a.unit?.kind, "volume" | "mass" | "length")
        || !has(&x.query, &["many", "combien"])
        || !phrase(
            &x.query,
            &[
                "to the top",
                "to the brim",
                "fully filled",
                "completely filled",
                "à ras bord",
                "complètement",
                "entièrement",
            ],
        )
        || has(
            &x.query,
            &[
                "more",
                "extra",
                "needed",
                "least",
                "remaining",
                "plus",
                "reste",
            ],
        )
        || has(
            &x.body,
            &[
                "another",
                "minus",
                "lost",
                "remaining",
                "removed",
                "plus",
                "moins",
                "reste",
            ],
        )
    {
        return None;
    }
    let target = x
        .query
        .split_whitespace()
        .skip_while(|w| !matches!(*w, "many" | "combien"))
        .skip(1)
        .find(|w| !matches!(*w, "de" | "des" | "d"))?
        .trim_end_matches('s');
    if target.len() < 3 {
        return None;
    }
    let mut role = None;
    let mut commodity = None;
    for i in 0..x.hits.len() {
        let ctx = Context::new(x, i);
        let tokens = ctx.after.split_whitespace().collect::<Vec<_>>();
        let name = match tokens.as_slice() {
            [_, "of" | "de" | "d", name, ..] => Some(*name),
            _ => None,
        };
        if let Some(name) = name {
            if commodity
                .replace(name.to_owned())
                .is_some_and(|s| s != name)
            {
                return None;
            }
        }
        let purpose = tokens.windows(4).any(|s| {
            matches!(
                s,
                ["to", "fill", "a" | "an", _] | ["pour", "remplir", "un" | "une", _]
            ) && s[3] == target
        });
        if purpose
            && has(
                &ctx.before,
                &["takes", "requires", "need", "needs", "faut", "nécessite"],
            )
        {
            if role.replace(i).is_some() {
                return None;
            }
        } else if !has(
            &ctx.before,
            &[
                "has",
                "have",
                "holds",
                "available",
                "stock",
                "dispose",
                "contient",
                "a",
            ],
        ) && !has(&ctx.after, &["available", "disponible", "disponibles"])
        {
            return None;
        }
    }
    measure::solve_bound(x, Some(role?))
}

fn duration(s: &str) -> Option<Unit> {
    let mut d = None;
    for w in s.split_whitespace() {
        let canonical = match w {
            "monthly" | "mensuel" | "mensuelle" | "mensuellement" => "month",
            "annually" | "yearly" | "annuel" | "annuelle" | "annuellement" => "year",
            "daily" | "quotidien" | "quotidienne" => "day",
            "weekly" | "hebdomadaire" => "week",
            _ => w,
        };
        if let Some(u) =
            Unit::from(canonical).filter(|u| matches!(u.kind, "time" | "calendar") && w.len() > 1)
        {
            if d.replace(u).is_some_and(|old| old != u) {
                return None;
            }
        }
    }
    d
}
fn savings(x: &Problem) -> Option<Proof> {
    let query = &x.query;
    if !has(query, &["how", "combien", "quelle", "what"])
        || !(has(
            query,
            &[
                "save",
                "saves",
                "savings",
                "économise",
                "économiser",
                "épargne",
            ],
        ) || phrase(query, &["put aside", "set aside", "de côté"]))
        || has(
            query,
            &[
                "more",
                "less",
                "additional",
                "extra",
                "plus",
                "moins",
                "already",
                "déjà",
            ],
        )
        || !ledger::single_account(x)
    {
        return None;
    }
    let wanted = duration(query)?;
    let period = duration(&x.body)?;
    if period.kind != wanted.kind
        || !has(
            &x.body,
            &[
                "every",
                "each",
                "per",
                "par",
                "chaque",
                "monthly",
                "mensuel",
                "mensuelle",
                "annually",
                "yearly",
                "weekly",
                "daily",
            ],
        )
    {
        return None;
    }
    let currency = x.hits.first()?.unit?;
    if !currency.money()
        || query
            .split_whitespace()
            .filter_map(Unit::from)
            .any(|u| u.money() && u.kind != currency.kind)
    {
        return None;
    }
    let mut income = None;
    let mut cost = None;
    let mut qualifier = false;
    for (i, h) in x.hits.iter().enumerate() {
        if h.sid.is_none() {
            if qualifier || !h.spelled || h.n != N::ONE || h.unit? != wanted {
                return None;
            }
            qualifier = true;
            continue;
        }
        let u = h.unit?;
        if u.kind != currency.kind {
            return None;
        }
        let ctx = Context::new(x, i);
        let (left, right) = x.spans[h.sid?];
        let clause = words(&x.p[left..right]);
        // A second sentence without a period is not a recurring expense.
        if duration(&clause) != Some(period)
            || has(
                &clause,
                &[
                    "once",
                    "initial",
                    "today",
                    "ponctuel",
                    "exceptionnel",
                    "hier",
                ],
            )
        {
            return None;
        }
        // The closest explicit role wins in “spends X out of an income of Y”.
        let slot = ctx.before.split_whitespace().rev().find_map(|w| match w {
            "earns" | "earned" | "income" | "salary" | "gagne" | "salaire" | "revenu" => Some(true),
            "expenses" | "spends" | "spent" | "dépense" | "dépenses" | "frais" => Some(false),
            _ => None,
        })?;
        let amount = h.n.mul(u.factor)?;
        let dest = if slot { &mut income } else { &mut cost };
        if dest.replace(amount).is_some() {
            return None;
        }
    }
    let net = income?.sub(cost?)?;
    let unit = measure::requested(query, currency.kind).unwrap_or(currency);
    if net <= N::ZERO {
        return None;
    }
    Proof::new(
        net.mul(wanted.factor)?
            .div(period.factor)?
            .div(unit.factor)?,
        "net_per_period",
        "(income-expense)*requested_period/source_period/unit",
    )
}

fn order(x: &Problem) -> Option<Proof> {
    if !has(
        &x.query,
        &["total", "overall", "entire", "totale", "global"],
    ) || !has(
        &x.query,
        &["cost", "price", "coût", "prix", "pay", "paid", "spent"],
    ) || has(
        &x.query,
        &[
            "each",
            "per",
            "difference",
            "more",
            "extra",
            "chaque",
            "unitaire",
            "plus",
            "remaining",
            "other",
            "autres",
        ],
    ) || !has(
        &x.body,
        &[
            "ordered",
            "bought",
            "buys",
            "purchased",
            "commande",
            "commandé",
            "achète",
            "acheté",
        ],
    ) || !ledger::single_account(x)
    {
        return None;
    }
    let mut buyers = std::collections::BTreeSet::new();
    for pair in text::tokenize(x.p).windows(2) {
        if pair[0].capital
            && matches!(
                pair[1].lower.as_str(),
                "ordered" | "commande" | "purchased" | "buys" | "achète" | "bought"
            )
        {
            buyers.insert(pair[0].lower.clone());
        }
    }
    if buyers.len() > 1 {
        return None;
    }
    let mut prices = std::collections::BTreeMap::new();
    let mut counts = std::collections::BTreeMap::new();
    let mut currency = None;
    let mut owner = None;
    for (i, h) in x.hits.iter().enumerate() {
        let id = h.sid?;
        let ctx = Context::new(x, i);
        if let Some(u) = h.unit {
            if !u.money() || currency.replace(u).is_some_and(|v| v != u) {
                return None;
            }
            let mut s = ctx.before.split_whitespace().rev();
            if !matches!(s.next()?, "costs" | "cost" | "coûte" | "vaut") {
                return None;
            }
            let name = s.next()?;
            if !matches!(s.next()?, "a" | "an" | "un" | "une" | "each" | "chaque") || name.len() < 3
            {
                return None;
            }
            if prices.insert(name.to_owned(), (i, h.n)).is_some() {
                return None;
            }
        } else {
            if !h.n.whole() || owner.replace(id).is_some_and(|v| v != id) {
                return None;
            }
            let name = ctx.after.split_whitespace().next()?.trim_end_matches('s');
            if counts.insert(name.to_owned(), (i, h.n)).is_some() {
                return None;
            }
        }
    }
    if counts.len() < 2 || counts.len() != prices.len() {
        return None;
    }
    let (left, right) = x.spans[owner?];
    if !has(
        &words(&x.p[left..right]),
        &[
            "ordered",
            "bought",
            "buys",
            "purchased",
            "commande",
            "commandé",
            "achète",
            "acheté",
        ],
    ) {
        return None;
    }
    let mut terms = Vec::new();
    let mut value = N::ZERO;
    for (name, (i, n)) in counts {
        let (j, p) = prices.remove(&name)?;
        value = value.add(n.mul(p)?)?;
        terms.push(format!("n{}*n{}", i + 1, j + 1));
    }
    let u = currency?;
    if x.query
        .split_whitespace()
        .filter_map(Unit::from)
        .any(|v| v.money() && v != u)
    {
        return None;
    }
    Proof::new(value, "transaction_balance", terms.join("+"))
}
pub(super) fn solve(x: &Problem) -> Option<Proof> {
    if x.hits.iter().any(|h| h.percent || h.ratio || h.multiplier)
        || has(
            &x.body,
            &[
                "additional",
                "other",
                "twice",
                "half",
                "discount",
                "tax",
                "taxes",
                "interest",
                "loan",
                "rest",
                "davantage",
                "remise",
                "réduction",
                "intérêt",
                "autre",
            ],
        )
    {
        return None;
    }
    let mut chosen = None;
    for proof in [container(x), savings(x), order(x), time::ranked_gap(x)]
        .into_iter()
        .flatten()
    {
        if chosen.replace(proof).is_some() {
            return None;
        }
    }
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;
    fn alternate(q: &str, p: &str) -> Option<N> {
        let problem = Problem::parse(&Reading::new(q, p))?;
        solve(&problem).map(|p| p.value)
    }
    #[test]
    fn nominal_unit_prices_must_form_a_bijection() {
        let q = "What is the total cost of the order?";
        assert_eq!(
            alternate(
                q,
                "A brush costs $3 and a ribbon costs $4. Leo ordered 7 ribbons and 2 brushes."
            ),
            None
        );
        assert_eq!(
            alternate(
                q,
                "A basket costs $3 and a ribbon costs $4. Leo ordered 7 ribbons and 2 baskets."
            ),
            Some(N::int(34))
        );
        assert_eq!(
            alternate(
                q,
                "A basket costs $3 and a ribbon costs €4. Leo ordered 7 ribbons and 2 baskets."
            ),
            None
        );
        assert_eq!(
            alternate(
                q,
                "A basket costs $3 and a ribbon costs $4. Leo ordered 7 baskets and 2 baskets."
            ),
            None
        );
        assert_eq!(alternate(q,"A basket costs $3 and a ribbon costs $4. Max ordered 7 ribbons and Leo ordered 2 baskets."),None);
    }
    #[test]
    fn nominal_rates_require_both_periods() {
        let q = "Combien Lou économise-t-elle en un an ?";
        assert_eq!(
            alternate(
                q,
                "Lou gagne 120 euros par mois. Les dépenses sont de 90 euros par mois."
            ),
            Some(N::int(360))
        );
        assert_eq!(
            alternate(
                q,
                "Lou gagne 120 euros par mois. Les dépenses sont de 90 euros."
            ),
            None
        );
        assert_eq!(
            alternate(
                q,
                "Lou gagne 120 euros par mois. Les dépenses sont de 90 euros par semaine."
            ),
            None
        );
        assert_eq!(
            alternate(
                "How much can Kim put aside annually?",
                "Each month Kim spends $30 out of a monthly income of $85."
            ),
            Some(N::int(660))
        );
    }
    #[test]
    fn infinitive_capacity_still_needs_a_container_and_compatible_units() {
        let q = "How many jars can be filled to the top?";
        assert_eq!(
            alternate(
                q,
                "It takes 450 milliliters of jam to fill a jar. A store has 4 liters of jam."
            ),
            Some(N::int(8))
        );
        for p in [
            "It takes 450 milliliters of jam to fill a jar. A store has 4 liters of juice.",
            "It takes 450 milliliters of jam to fill a jar. A store has 4 kilograms of jam.",
            "It takes 450 milliliters of jam to fill a glass. A store has 4 liters of jam in jars.",
        ] {
            assert_eq!(alternate(q, p), None);
        }
    }
    #[test]
    fn ranked_pair_needs_a_sign_and_a_known_target() {
        let p = "La différence d’âge est de 6 ans. Zoé a 28 ans. Anna est la plus jeune des deux.";
        assert_eq!(
            alternate("Il y a 3 ans, quel âge avait Anna ?", p),
            Some(N::int(19))
        );
        assert_eq!(alternate("Quel âge a Fiona ?", p), None);
        assert_eq!(
            alternate(
                "Quel âge a Anna ?",
                "La différence d’âge est de 6 ans. Zoé a 28 ans. Anna est la plus jeune des trois."
            ),
            None
        );
    }
}

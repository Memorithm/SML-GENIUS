//! Closed, bilingual two-part equations and arithmetic series.
//! All operands share the same admission and evidence checks as the ranker.
use super::{text, Hit, Route, N};

type Solution = Option<(&'static str, N, String)>;

fn words(s: &str) -> String {
    text::tokenize(s)
        .iter()
        .map(|t| t.lower.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}
fn any(s: &str, terms: &[&str]) -> bool {
    s.split_whitespace().any(|w| terms.contains(&w))
}
fn phrase(s: &str, patterns: &[&str]) -> bool {
    patterns.iter().any(|part| s.contains(part))
}
fn timed(h: &Hit) -> bool {
    h.unit
        .is_some_and(|u| matches!(u.kind, "time" | "calendar"))
}
fn same_measure(a: &Hit, b: &Hit) -> bool {
    a.unit == b.unit && !a.ratio && !b.ratio
}

pub(super) fn solve(q: &str, p: &str, hits: &[Hit]) -> Solution {
    let (q, p) = (words(q), words(p));
    if any(
        &q,
        &[
            "not",
            "or",
            "either",
            "approximately",
            "pas",
            "ou",
            "environ",
        ],
    ) {
        return None;
    }
    let result = match hits {
        [a, b] => parts(&q, &p, a, b),
        [a, b, c] => series(&q, &p, a, b, c),
        _ => None,
    }?;
    (result.1 >= N::ZERO && result.1 <= N::int(999_999)).then_some(result)
}

// A French stock followed by one acquisition or disposal. Require the
// same object, a named owner in the question and a local subject link.
// This rule must never turn a comparison or a price into a stock change.
pub(super) fn inventory(query: &[text::Token], hits: &[Hit]) -> Route {
    let [a, b] = hits else { return Route::Other };
    let [prefix, article, item, verb, tail @ .., owner] = query else {
        return Route::Other;
    };
    let possession = |w: &str| matches!(w, "possède" | "a" | "détient");
    let Some((actor, initial)) = a.before.rsplit_once(' ') else {
        return Route::Other;
    };
    if a.sid != Some(0)
        || b.sid != Some(1)
        || a.unit.is_some()
        || a.noun.is_empty()
        || prefix.lower != "combien"
        || article.lower != "de"
        || item.lemma != a.noun
        || !possession(&verb.lower)
        || !possession(initial)
        || actor.split_whitespace().next_back() != Some(&owner.lower)
        || !tail.iter().all(|w| {
            matches!(
                w.lower.as_str(),
                "le" | "la" | "l" | "alors" | "maintenant" | "désormais"
            )
        })
    {
        return Route::Other;
    }
    let mut change = b.before.split_whitespace().rev();
    let mut action = change.next();
    if matches!(action, Some("encore" | "aussi" | "ensuite")) {
        action = change.next();
    }
    let add = match action {
        Some("achète" | "gagne" | "reçoit" | "acquiert" | "récupère") => true,
        Some("vend" | "perd" | "donne" | "cède") => false,
        _ => return Route::Other,
    };
    let subject = change.next();
    if !(matches!(subject, Some("elle" | "il")) || subject == Some(&owner.lower))
        || !change.all(|w| matches!(w, "la" | "le" | "l" | "puis" | "ensuite" | "alors"))
        || any(actor, &["ne", "pas", "aucun", "chaque"])
        || a.noun != b.noun
        || b.unit.is_some()
        || [a, b].iter().any(|h| {
            h.ratio || h.multiplier || !h.n.whole() || h.after.split_whitespace().count() != 1
        })
    {
        return Route::Refuse;
    }
    let (result, formula) = if add {
        (a.n.add(b.n), "(n1+n2)")
    } else {
        (a.n.sub(b.n), "(n1-n2)")
    };
    match result {
        Some(n) if n >= N::ZERO && n <= N::int(999_999) => {
            Route::Solved("stock_change", n, formula.into())
        }
        _ => Route::Refuse,
    }
}

// Explicit request for the larger or smaller of two shares. No attempt
// to guess which named person owns the larger one.
fn parts(q: &str, p: &str, a: &Hit, b: &Hit) -> Solution {
    let large = any(
        q,
        &[
            "larger", "bigger", "greater", "older", "longer", "largest", "grand", "grande",
            "longue", "âgé",
        ],
    );
    let small = any(
        q,
        &[
            "smaller", "lesser", "younger", "shorter", "smallest", "petit", "petite", "courte",
            "jeune",
        ],
    );
    if large == small
        || !any(
            p,
            &[
                "total",
                "sum",
                "together",
                "combined",
                "altogether",
                "somme",
                "ensemble",
                "tout",
            ],
        )
    {
        return None;
    }
    let delta = |h: &Hit| {
        any(
            &h.after,
            &[
                "more", "less", "fewer", "older", "younger", "longer", "shorter", "plus", "moins",
            ],
        ) || any(&h.before, &["difference", "différence", "écart"])
    };
    for (total, part, x, y) in [(a, b, "n1", "n2"), (b, a, "n2", "n1")] {
        if total.ratio || part.ratio || total.sid.is_none() {
            continue;
        }
        if part.multiplier && !total.multiplier && part.n > N::ONE && part.unit.is_none() {
            let base = total.n.div(N::ONE.add(part.n)?)?;
            let expr = format!("({x}/(1+{y}))");
            return if large {
                Some((
                    "ratio_partition",
                    base.mul(part.n)?,
                    format!("({expr}*{y})"),
                ))
            } else {
                Some(("ratio_partition", base, expr))
            };
        }
        if same_measure(total, part)
            && total.n >= part.n
            && delta(part)
            && !part.multiplier
            && !total.multiplier
        {
            let two = N::int(2);
            return if large {
                Some((
                    "sum_difference",
                    total.n.add(part.n)?.div(two)?,
                    format!("(({x}+{y})/2)"),
                ))
            } else {
                Some((
                    "sum_difference",
                    total.n.sub(part.n)?.div(two)?,
                    format!("(({x}-{y})/2)"),
                ))
            };
        }
    }
    None
}

fn series(q: &str, p: &str, a: &Hit, b: &Hit, c: &Hit) -> Solution {
    if !phrase(
        p,
        &[
            "first day",
            "first week",
            "first month",
            "first year",
            "premier jour",
            "première semaine",
            "premier mois",
            "première année",
        ],
    ) || !phrase(
        p,
        &[
            "each day",
            "each week",
            "each month",
            "each year",
            "every day",
            "every week",
            "every month",
            "every year",
            "chaque jour",
            "chaque semaine",
            "chaque mois",
            "chaque année",
        ],
    ) {
        return None;
    }
    let (first, step, n, base, delta, period) = if timed(a) {
        (b, c, a, "n2", "n3", "n1")
    } else {
        (a, b, c, "n1", "n2", "n3")
    };
    if !timed(n)
        || !n.n.whole()
        || timed(first)
        || !same_measure(first, step)
        || first.multiplier
        || step.multiplier
    {
        return None;
    }
    let period_unit = n.unit?;
    let mut units = p
        .split_whitespace()
        .filter_map(super::super::units::Unit::from)
        .filter(|u| matches!(u.kind, "time" | "calendar"));
    if units.any(|u| u != period_unit) {
        return None;
    }
    let up = any(
        p,
        &["more", "increases", "adds", "plus", "augmente", "ajoute"],
    );
    let down = any(
        p,
        &[
            "fewer",
            "less",
            "decreases",
            "drops",
            "moins",
            "diminue",
            "réduit",
        ],
    );
    if up == down {
        return None;
    }
    let diff = step.n.mul(n.n.sub(N::ONE)?)?;
    let (last, sign) = if up {
        (first.n.add(diff)?, "+")
    } else {
        (first.n.sub(diff)?, "-")
    };
    if last < N::ZERO {
        return None;
    }
    let expr = format!("({base}{sign}({delta}*({period}-1)))");
    if any(
        q,
        &["total", "altogether", "combined", "sum", "tout", "somme"],
    ) || phrase(q, &["in all", "en tout"])
    {
        Some((
            "series_sum",
            first.n.add(last)?.mul(n.n)?.div(N::int(2))?,
            format!("(({period}*({base}+{expr}))/2)"),
        ))
    } else if any(q, &["last", "final", "dernier", "dernière"]) {
        Some(("series_last", last, expr))
    } else {
        None
    }
}

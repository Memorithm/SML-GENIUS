//! Two explicit categories with known sizes per item and a common
//! total. Eliminate one unknown exactly. Require a unique feasible pair.
use super::{text, Hit, Route, N};

fn owner(h: &Hit) -> Option<String> {
    let mut before = h.before.split_whitespace();
    before.find(|w| matches!(*w, "each" | "chaque"))?;
    Some(text::lemma(before.next()?))
}

pub(super) fn route(query: &[text::Token], hits: &[Hit]) -> Route {
    let [count, a, b, total] = hits else {
        return Route::Other;
    };
    let [prefix, article, target, tail @ ..] = query else {
        return Route::Other;
    };
    if !matches!(
        (prefix.lower.as_str(), article.lower.as_str()),
        ("how", "many") | ("combien", "de" | "d")
    ) {
        return Route::Other;
    }
    let mut group = count.after.split_whitespace();
    let (Some(first), Some("and" | "et"), Some(second)) =
        (group.next(), group.next(), group.next())
    else {
        return Route::Other;
    };
    let (first, second) = (text::lemma(first), text::lemma(second));
    if first == second || (first != target.lemma && second != target.lemma) {
        return Route::Other;
    }
    let (Some(left), Some(right)) = (owner(a), owner(b)) else {
        return Route::Other;
    };
    if !((first == left && second == right) || (first == right && second == left))
        || count.unit.is_some()
        || !hits.iter().all(|h| h.sid.is_some())
    {
        return Route::Other;
    }
    if a.noun.is_empty()
        || a.noun != b.noun
        || b.noun != total.noun
        || a.unit != b.unit
        || b.unit != total.unit
        || hits.iter().any(|h| h.ratio || h.multiplier || !h.n.whole())
        || tail.iter().any(|t| {
            matches!(
                t.lower.as_str(),
                "more"
                    | "less"
                    | "than"
                    | "not"
                    | "except"
                    | "moins"
                    | "plus"
                    | "pas"
                    | "or"
                    | "ou"
            )
        })
    {
        return Route::Refuse;
    }
    let (wanted, other, i, j) = if target.lemma == left {
        (a.n, b.n, 2, 3)
    } else {
        (b.n, a.n, 3, 2)
    };
    // x+y=count and wanted*x+other*y=total. Equal rates imply either
    // no solution or multiple solutions for a strictly positive count.
    let solve = || total.n.sub(other.mul(count.n)?)?.div(wanted.sub(other)?);
    let Some(value) =
        solve().filter(|v| v.whole() && *v >= N::ZERO && *v <= count.n && *v <= N::int(999_999))
    else {
        return Route::Refuse;
    };
    Route::Solved(
        "two_populations",
        value,
        format!("((n4-(n{j}*n1))/(n{i}-n{j}))"),
    )
}

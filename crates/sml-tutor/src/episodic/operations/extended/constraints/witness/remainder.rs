//! A share can refer to the initial population, its complement, or a
//! named subgroup. Add shares only on one base. Multiply across levels.
use super::super::text;
use super::*;
fn identifies(desc: &str, q: &str) -> bool {
    let query = text::tokenize(q);
    text::tokenize(desc).iter().any(|t| {
        !text::stop(&t.lower)
            && t.lower.len() > 2
            && !matches!(
                t.lower.as_str(),
                "the"
                    | "other"
                    | "have"
                    | "which"
                    | "their"
                    | "there"
                    | "are"
                    | "were"
                    | "was"
                    | "who"
                    | "than"
                    | "and"
                    | "that"
                    | "would"
                    | "how"
                    | "each"
                    | "has"
                    | "those"
                    | "take"
                    | "les"
                    | "des"
                    | "sont"
                    | "ont"
                    | "ces"
                    | "qui"
            )
            && query.iter().any(|u| t.lemma == u.lemma)
    })
}
fn rest(s: &str) -> Option<&str> {
    [
        "the rest ",
        "the remainder ",
        "the remaining ",
        "le reste ",
        "les autres ",
    ]
    .iter()
    .find_map(|r| s.split_once(r).map(|p| p.1))
}
fn complementary(f: &Frame<'_>, base: usize, rates: &[usize]) -> Option<Proof> {
    if rates.len() < 2
        || f.any(&[
            "each",
            "per",
            "par",
            "chaque",
            "originally",
            "both",
            "including",
            "overlap",
            "then",
            "puis",
            "ensuite",
            "after",
            "après",
        ])
    {
        return None;
    }
    if base != 0
        || f.any(&[
            "who", "which", "whose", "dont", "qui", "fifth", "sixth", "eighth", "tenth", "fourth",
        ])
        || f.contains(&[
            "of the rest",
            "of the remaining",
            "of the remainder",
            "du reste",
            "des autres",
        ])
    {
        return None;
    }
    // Each additional part must be a direct predicate on this population.
    // The complement must follow the final share, not introduce its base.
    let last = *rates.last()?;
    if rates[1..].iter().any(|&i| {
        !matches!(
            f.h[i].after.split_whitespace().next(),
            Some("are" | "were" | "own" | "have" | "take" | "sont" | "ont" | "prennent")
        )
    }) {
        return None;
    }
    let h = &f.h[last];
    let tail = if h.sid.is_some() {
        &f.x.p[h.range.end..]
    } else {
        &f.x.q[h.range.end..]
    };
    let tail = words(tail);
    let target = rest(tail.split(f.focus).next()?)?;
    if !identifies(target, f.focus) {
        return None;
    }
    let first = rates[0];
    let mut population = src(base);
    let mut from = 0;
    if f.any(&["among", "parmi"]) {
        // Binary complements are explicit; no inferred labels from numbers.
        let group = ["boys", "girls", "filles", "garçons"];
        let i = group.iter().position(|g| has(&f.right[first], &[g]))?;
        let complement = group[i ^ 1];
        if !has(f.focus, &[complement])
            || !has(&f.left[rates[1]], &["among", "parmi"])
            || !has(&f.left[rates[1]], &[complement])
            || rates.len() < 3
        {
            return None;
        }
        population = population.mul(num(1).sub(src(first)));
        from = 1;
    }
    let size = f.proof("population", population.clone())?.value;
    let mut fraction = N::ZERO;
    for &i in &rates[from..] {
        if !size.mul(f.h[i].n)?.whole() {
            return None;
        }
        fraction = fraction.add(f.h[i].n)?
    }
    if fraction > N::ONE {
        return None;
    }
    let left = num(1).sub(sum(rates[from..].iter().copied().map(src))?);
    f.proof("disjoint_shares", population.mul(left))
}
fn subgroup(f: &Frame<'_>, base: usize, a: usize, b: usize) -> Option<Proof> {
    if !(base < a && a < b) {
        return None;
    }
    let clue = &f.left[b];
    if !phrase(
        clue,
        &[
            "don t",
            "didn t",
            "do not",
            "who never",
            "remaining",
            "among the rest",
            "du reste",
            "parmi les autres",
        ],
    ) || !identifies(&f.right[b], f.focus)
    {
        return None;
    }
    let part = src(base).mul(num(1).sub(src(a))).mul(src(b));
    if has(
        f.focus,
        &["more", "fewer", "less", "than", "plus", "moins", "écart"],
    ) {
        if !identifies(&f.right[a], f.focus) {
            return None;
        }
        return f.proof("subgroup_gap", src(base).mul(src(a)).sub(part).abs());
    }
    f.proof("complement_subgroup", part)
}
fn distributed(f: &Frame<'_>) -> Option<Proof> {
    let [base, rate, group, extra @ ..] = f.h else {
        return None;
    };
    if !rate.ratio
        || rate.n >= N::ONE
        || base.ratio
        || group.ratio
        || group.unit.is_some()
        || !group.n.whole()
        || !f.any(&["rest", "remaining", "remainder", "reste"])
        || !f.any(&["divided", "split", "shared", "réparti", "partagé"])
        || !f.any(&["equally", "evenly", "equal", "également", "équitablement"])
        || !has(f.focus, &["each", "apiece", "chacun", "chacune"])
        || extra.len() > 1
        || extra
            .iter()
            .any(|t| t.n != group.n || t.noun != group.noun || t.sid.is_some() || t.ratio)
    {
        return None;
    }
    f.proof(
        "shared_remainder",
        src(0).mul(num(1).sub(src(1))).div(src(2)),
    )
}
fn changes(f: &Frame<'_>) -> Option<Proof> {
    if let [base, group, share] = f.h {
        if share.percent
            && share.sid.is_none()
            && !base.ratio
            && !group.ratio
            && has(&f.right[2], &["fewer", "more", "moins", "plus"])
            && f.right[2]
                .split_whitespace()
                .any(|w| text::lemma(w) == group.noun)
            && f.focus
                .split_whitespace()
                .any(|w| text::lemma(w) == base.noun)
            && has(
                f.focus,
                &["needed", "required", "need", "faut", "nécessaires"],
            )
        {
            let up = has(&f.right[2], &["more", "plus"]);
            return f.proof(
                "rescaled_demand",
                src(0).mul(if up {
                    num(1).add(src(2))
                } else {
                    num(1).sub(src(2))
                }),
            );
        }
        if group.percent
            && !base.ratio
            && !share.ratio
            && group.n < N::ONE
            && has(f.focus, &["now", "left", "reste", "maintenant"])
            && f.contains(&["take back", "gets back", "got back", "reprend", "récupère"])
            && has(
                &f.left[1],
                &["out", "sold", "gave", "lost", "vend", "donne", "perd"],
            )
        {
            let result = f.proof("returned_share", src(0).mul(num(1).sub(src(1))).add(src(2)))?;
            return (result.value <= base.n).then_some(result);
        }
    }
    None
}
pub(super) fn solve(f: &Frame<'_>) -> Option<Proof> {
    if !f.h.iter().any(|a| a.ratio)
        || f.h.iter().any(|a| a.multiplier || a.ratio && a.n >= N::ONE)
        || f.any(&[
            "average", "mean", "moyenne", "twice", "double", "discount", "off", "hour", "hours",
            "day", "days", "week", "weeks", "years", "months", "jours", "heures", "mois", "ans",
        ])
    {
        return None;
    }
    if let Some(p) = changes(f).or_else(|| distributed(f)) {
        return Some(p);
    }
    if f.h.iter().any(|a| a.unit.is_some()) || !has(f.focus, &["many", "combien"]) {
        return None;
    }
    let (rates, totals): (Vec<_>, Vec<_>) = (0..f.h.len()).partition(|&i| f.h[i].ratio);
    let &[base] = totals.as_slice() else {
        return None;
    };
    if !f.h[base].n.whole() {
        return None;
    }
    if let [a, b] = rates.as_slice() {
        if let Some(p) = subgroup(f, base, *a, *b) {
            return Some(p);
        }
    }
    complementary(f, base, &rates)
}

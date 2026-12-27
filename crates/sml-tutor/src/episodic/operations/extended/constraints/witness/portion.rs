//! Infer a proportion only when the population and the requested class
//! are identifiable. An incoming group changes the denominator too.
use super::*;

fn matches_class(s: &str, q: &str, excluded: &str) -> bool {
    s.split_whitespace().any(|w| {
        w.len() >= 3
            && super::super::text::lemma(w) != excluded
            && !matches!(
                w,
                "the"
                    | "les"
                    | "des"
                    | "are"
                    | "and"
                    | "ont"
                    | "est"
                    | "sont"
                    | "take"
                    | "have"
                    | "with"
                    | "for"
                    | "from"
                    | "their"
                    | "class"
                    | "une"
                    | "dans"
                    | "pour"
                    | "rest"
                    | "reste"
                    | "others"
                    | "other"
                    | "remaining"
                    | "what"
                    | "quel"
                    | "which"
                    | "how"
                    | "that"
                    | "total"
                    | "all"
                    | "both"
                    | "each"
                    | "come"
                    | "has"
                    | "new"
                    | "percent"
                    | "percentage"
                    | "pourcentage"
            )
            && has(q, &[w])
    })
}
fn ratio(f: &Frame<'_>, part: Expr, total: Expr) -> Option<Proof> {
    let p = f.proof("population_percent", part.mul(num(100)).div(total))?;
    (p.value <= N::int(100)).then_some(p)
}

fn partition(f: &Frame<'_>) -> Option<Proof> {
    let first = &f.h[0];
    if !f.plain()
        || !first.n.whole()
        || first.noun.is_empty()
        || f.any(&[
            "both",
            "overlap",
            "also",
            "including",
            "each",
            "chaque",
            "plus",
            "more",
            "less",
            "fewer",
        ])
    {
        return None;
    }
    if f.h
        .iter()
        .any(|h| h.unit != first.unit || !h.n.whole() || h.noun != first.noun)
    {
        return None;
    }
    // Inclusive categories do not justify subtraction. Bind the complement
    // to the actual question, not just the occurrence of the word "rest".
    let rest = [
        "the rest ",
        "the remainder ",
        "the remaining ",
        "le reste ",
        "les autres ",
    ];
    let last = f.h.len() - 1;
    let tail = if f.h[last].sid.is_some() {
        &f.x.p[f.h[last].range.end..]
    } else {
        &f.x.q[f.h[last].range.end..]
    };
    let tail = words(tail);
    let mut group = rest.iter().filter_map(|s| tail.split_once(s).map(|p| p.1));
    let class = group
        .next()?
        .split(" what ")
        .next()?
        .split(" quel ")
        .next()?;
    if group.next().is_some()
        || !matches_class(class, f.focus, &first.noun)
        || (!has(f.q, &["percent", "percentage", "pourcentage"])
            || !matches_class(&f.right[0], f.focus, ""))
    {
        return None;
    }
    let mut used = N::ZERO;
    for h in &f.h[1..] {
        used = used.add(h.n)?
    }
    if used > first.n {
        return None;
    }
    ratio(f, src(0).sub(sum((1..=last).map(src))?), src(0))
}

fn entrants(f: &Frame<'_>) -> Option<Proof> {
    let [base, share, change] = f.h else {
        return None;
    };
    if base.unit.is_some()
        || !base.n.whole()
        || base.ratio
        || !share.percent
        || share.n > N::ONE
        || !base.n.mul(share.n)?.whole()
        || change.unit.is_some()
        || change.ratio
        || !change.n.whole()
        || !has(
            &f.right[2],
            &[
                "join",
                "joined",
                "arrive",
                "arrived",
                "arrivent",
                "rejoignent",
            ],
        )
    {
        return None;
    }
    // Only the two mutually exclusive categories encoded below are known.
    let pair = [("girls", "boys"), ("filles", "garçons")];
    let (a, b) = pair.into_iter().find(|&(a, b)| has(&f.right[1], &[a, b]))?;
    let arriving = f.right[2]
        .split(" join")
        .next()?
        .split(" arriv")
        .next()?
        .split(" rejoign")
        .next()?;
    if [f.right[1].as_str(), arriving, f.focus]
        .iter()
        .any(|s| has(s, &[a]) == has(s, &[b]))
    {
        return None;
    }
    let mut part = src(0).mul(if has(f.focus, &[a]) == has(&f.right[1], &[a]) {
        src(1)
    } else {
        num(1).sub(src(1))
    });
    if has(f.focus, &[a]) == has(arriving, &[a]) {
        part = part.add(src(2))
    }
    ratio(f, part, src(0).add(src(2)))
}
fn repeated(f: &Frame<'_>) -> Option<Proof> {
    let [total, count, amount] = f.h else {
        return None;
    };
    if !f.plain()
        || total.noun.is_empty()
        || total.noun != amount.noun
        || total.unit != amount.unit
        || count.unit.is_some()
        || !count.n.whole()
        || !has(&f.right[0], &["total", "tout", "altogether"])
        || !has(&f.right[2], &["each", "chacun", "chacune"])
        || !matches_class(&f.right[1], f.focus, &total.noun)
    {
        return None;
    }
    ratio(f, src(1).mul(src(2)), src(0))
}
fn elapsed(f: &Frame<'_>) -> Option<Proof> {
    let n = f.h.len() - 1;
    let u = f.h[n].unit?;
    if !matches!(u.kind, "calendar" | "time")
        || !f.plain()
        || !has(f.q, &["life", "lifetime", "vie"])
        || !has(&f.left[n], &["lived", "vécu", "lives"])
        || !f.contains(&["spent", "passé", "consacré"])
        || f.any(&["simultaneously", "overlap", "same", "même"])
        || f.h[..n].iter().any(|v| v.unit != Some(u))
    {
        return None;
    }
    // Multiple periods need a common occupation explicitly queried.
    let related = f.q.split_whitespace().filter(|w| w.len() >= 6).any(|word| {
        let stem = word.chars().take(6).collect::<String>();
        f.right[..n]
            .iter()
            .all(|s| s.split_whitespace().any(|t| t.starts_with(&stem)))
    });
    if !related {
        return None;
    }
    ratio(f, sum((0..n).map(src))?, src(n))
}
pub(super) fn solve(f: &Frame<'_>) -> Option<Proof> {
    if !has(f.focus, &["percent", "percentage", "pourcentage"]) {
        return super::remainder::solve(f);
    }
    if !has(f.focus, &["what", "which", "quel", "quelle"])
        || f.any(&[
            "increase",
            "decrease",
            "chance",
            "probability",
            "difference",
            "variation",
            "probabilité",
            "discount",
            "off",
            "lost",
            "average",
            "moyenne",
        ])
    {
        return None;
    }
    entrants(f)
        .or_else(|| partition(f))
        .or_else(|| repeated(f))
        .or_else(|| elapsed(f))
}

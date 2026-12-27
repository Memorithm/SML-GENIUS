//! Conservation of the total behind a mean. A sample size is not a score.
use super::*;

const MEAN: &[&str] = &[
    "average", "averaged", "averages", "mean", "moyenne", "moyen", "moyennes",
];

fn count(t: &Hit) -> bool {
    t.n.whole()
        && !t.ratio
        && !t.multiplier
        && t.unit.is_none_or(|u| matches!(u.kind, "time" | "calendar"))
}
fn alike(a: &Hit, b: &Hit) -> bool {
    a.unit == b.unit
        && a.percent == b.percent
        && !a.multiplier
        && !b.multiplier
        && (a.percent || (!a.ratio && !b.ratio))
}
fn grouped(f: &Frame<'_>) -> Option<Proof> {
    if !has(f.q, MEAN)
        || f.any(&[
            "more",
            "less",
            "fewer",
            "higher",
            "lower",
            "difference",
            "écart",
            "reste",
            "remaining",
            "remainder",
        ])
    {
        return None;
    }
    let n = f.h.len() / 2;
    if n < 2 {
        return None;
    }
    let mut accepted = None;
    // Both word orders are supported. Reject a list with two possible bindings.
    for swap in [0, 1] {
        let pairs = (0..n)
            .map(|i| (2 * i + swap, 2 * i + 1 - swap))
            .collect::<Vec<_>>();
        let (w, v) = pairs[0];
        let mut size = N::ZERO;
        let mut valid = true;
        for &(i, j) in &pairs {
            let (a, b) = (&f.h[i], &f.h[j]);
            if !count(a)
                || a.unit != f.h[w].unit
                || a.noun != f.h[w].noun
                || !alike(b, &f.h[v])
                || !(has(&f.left[j], MEAN)
                    || has(&f.right[j], MEAN)
                    || has(&f.right[j], &["each", "chacun", "chacune", "per", "par"])
                    || (a.unit.is_some()
                        && b.unit.is_some_and(Unit::money)
                        && super::super::rates::period(&f.right[j]) == a.unit))
            {
                valid = false;
                break;
            }
            size = size.add(a.n)?;
        }
        if !valid {
            continue;
        }
        let weight = if f.h.len() % 2 == 1 {
            let total = f.h.last()?;
            if !count(total)
                || total.n != size
                || total.unit != f.h[w].unit
                || total.noun != f.h[w].noun
            {
                continue;
            }
            src(2 * n)
        } else {
            sum(pairs.iter().map(|&(i, _)| src(i)))?
        };
        let total = sum(pairs.iter().map(|&(i, j)| src(i).mul(src(j))))?;
        let mut expr = total.div(weight);
        if f.h[v].percent {
            expr = expr.mul(num(100))
        }
        if accepted.replace(expr).is_some() {
            return None;
        }
    }
    f.proof("weighted_mean", accepted?)
}

fn partial(f: &Frame<'_>) -> Option<Proof> {
    if let [a, b, c, d] = f.h {
        if count(b)
            && count(c)
            && b.n > c.n
            && !a.percent
            && alike(a, d)
            && a.noun == d.noun
            && has(&f.left[3], MEAN)
            && has(f.q, MEAN)
            && has(
                f.q,
                &["remaining", "remainder", "other", "rest", "autres", "reste"],
            )
        {
            return f.proof(
                "remaining_mean",
                src(0).sub(src(2).mul(src(3))).div(src(1).sub(src(2))),
            );
        }
    }
    if let [last, avg, previous] = f.h {
        if count(previous)
            && alike(last, avg)
            && !avg.percent
            && has(&f.left[1], MEAN)
            && has(f.q, MEAN)
            && has(f.q, &["first", "previous", "premiers", "premières"])
            && has(&f.left[0], &["scored", "got", "earned", "obtenu"])
            && previous.sid.is_none()
        {
            let ordinal = f.right[0].split_whitespace().find_map(ordinal)?;
            if previous.n.add(N::ONE)? != N::int(ordinal) {
                return None;
            }
            return f.proof(
                "prior_mean",
                src(1).mul(src(2).add(num(1))).sub(src(0)).div(src(2)),
            );
        }
    }
    None
}
fn ordinal(w: &str) -> Option<i64> {
    Some(match w {
        "second" | "deuxième" => 2,
        "third" | "troisième" => 3,
        "fourth" | "quatrième" => 4,
        "fifth" | "cinquième" => 5,
        "sixth" | "sixième" => 6,
        _ => return None,
    })
}
fn missing(f: &Frame<'_>) -> Option<Proof> {
    let last = f.h.len() - 1;
    let target = &f.h[last];
    let needed = has(
        f.q,
        &[
            "need", "needs", "required", "must", "should", "faut", "doit", "obtenir", "earned",
            "score",
        ],
    ) || has(&f.left[last], &["averaged", "moyenne"]);
    if !needed
        || !has(&f.left[last], MEAN)
        || f.any(&[
            "more",
            "less",
            "higher",
            "lower",
            "difference",
            "combined",
            "ensemble",
            "plusieurs",
        ])
    {
        return None;
    }
    // An explicit population may follow the observations or precede the list.
    let mut start = 0;
    let mut end = last;
    let mut weight = None;
    if last >= 3
        && count(&f.h[last - 1])
        && f.h[last - 1].n == N::int(last as i64)
        && has(&f.left[last], &["averaged", "moyenne"])
        && f.left[last - 1].ends_with("the")
    {
        end -= 1;
        weight = Some(src(end));
    } else if last >= 4
        && count(&f.h[0])
        && count(&f.h[1])
        && f.h[0].n == N::int((last - 1) as i64)
        && f.h[1].n == N::int((last - 2) as i64)
        && has(
            &f.left[1],
            &["past", "first", "previous", "derniers", "premiers"],
        )
    {
        start = 2;
        weight = Some(src(0));
    }
    if end - start < 2 || !f.h[start..end].iter().all(|v| alike(v, target)) {
        return None;
    }
    let size = (end - start + 1) as i64;
    let size_expr = if let Some(pop) = weight {
        pop
    } else {
        let index = f.q.split_whitespace().find_map(ordinal);
        if index.is_some_and(|i| i != size)
            || (index.is_none()
                && !has(
                    f.q,
                    &[
                        "next",
                        "last",
                        "final",
                        "prochain",
                        "dernière",
                        "dernier",
                        "prochaine",
                    ],
                ))
        {
            return None;
        }
        if !f.any(&[
            "test",
            "tests",
            "quiz",
            "quizzes",
            "grade",
            "score",
            "marks",
            "scores",
            "exam",
            "note",
            "notes",
            "examen",
            "contrôle",
            "contrôles",
        ]) {
            return None;
        }
        num(size)
    };
    let mut e = src(last).mul(size_expr).sub(sum((start..end).map(src))?);
    if target.percent {
        if f.h[start..=last].iter().any(|a| a.n > N::ONE) {
            return None;
        }
        e = e.mul(num(100))
    }
    let proof = f.proof("missing_observation", e)?;
    if target.percent && proof.value > N::int(100) {
        return None;
    }
    Some(proof)
}
pub(super) fn solve(f: &Frame<'_>) -> Option<Proof> {
    if !f.any(MEAN)
        || f.any(&[
            "drop",
            "bonus",
            "lowest",
            "except",
            "speed",
            "vitesse",
            "weighted",
            "coefficient",
            "coefficients",
            "pondérée",
            "double",
            "twice",
            "maximum",
            "minimum",
        ])
        || f.contains(&["at most", "au plus"])
    {
        return None;
    }
    partial(f).or_else(|| missing(f)).or_else(|| grouped(f))
}

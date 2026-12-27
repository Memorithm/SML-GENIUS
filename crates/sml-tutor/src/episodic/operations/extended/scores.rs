//! Explicit grading scale. A maximum is a bound, never another observation.
//! Verify the proposal by recomputing the original unweighted mean.
use super::{scan::Hit, text, N};

pub(super) fn request(q: &[text::Token]) -> bool {
    let has = |words: &[&str]| q.iter().any(|t| words.contains(&t.lower.as_str()));
    has(&["average", "mean", "moyenne"])
        && has(&[
            "need",
            "needs",
            "required",
            "needed",
            "faut",
            "obtenir",
            "nécessaire",
        ])
        && q.windows(2).any(|w| {
            matches!(
                (w[0].lower.as_str(), w[1].lower.as_str()),
                ("note", "sur") | ("score" | "grade" | "mark", "out")
            )
        })
}

pub(super) fn solve(q: &[text::Token], p: &str, hits: &[Hit], count: usize) -> Option<N> {
    if count == 0
        || count > 32
        || hits.len() != count + 2
        || hits
            .iter()
            .any(|h| h.multiplier || h.ratio || h.unit.is_some() || h.n < N::ZERO)
    {
        return None;
    }
    let words = text::tokenize(p);
    if words.iter().chain(q).any(|w| {
        matches!(
            w.lower.as_str(),
            "weighted"
                | "weights"
                | "double"
                | "weight"
                | "coefficient"
                | "coefficients"
                | "pondérée"
                | "pondéré"
                | "lowest"
                | "drop"
                | "bonus"
                | "extra"
                | "not"
                | "pas"
                | "or"
                | "ou"
                | "approximately"
                | "minimum"
                | "least"
                | "rounded"
                | "arrondie"
                | "except"
                | "sauf"
                | "different"
                | "différents"
                | "ensemble"
        )
    }) {
        return None;
    }
    if !words.iter().any(|t| {
        matches!(
            t.lower.as_str(),
            "test"
                | "tests"
                | "exam"
                | "exams"
                | "marks"
                | "grades"
                | "scores"
                | "scored"
                | "notes"
                | "contrôles"
                | "examens"
                | "épreuves"
        )
    }) {
        return None;
    }
    let (observed, query) = hits.split_at(count);
    let scale = |h: &Hit| {
        h.before.ends_with("score out of")
            || h.before.ends_with("grade out of")
            || h.before.ends_with("mark out of")
            || h.before.ends_with("note sur")
    };
    let [a, b] = query else { return None };
    let (cap, target) = match (scale(a), scale(b)) {
        (true, false) => (a, b),
        (false, true) => (b, a),
        _ => return None,
    };
    if !["average of", "mean of", "moyenne de"]
        .iter()
        .any(|s| target.before.ends_with(s))
        || cap.n <= N::ZERO
        || target.n > cap.n
    {
        return None;
    }
    let mut scores = observed;
    if matches!(
        observed[0].noun.as_str(),
        "note" | "score" | "mark" | "test" | "exam" | "grade"
    ) && observed[0]
        .before
        .split_whitespace()
        .next_back()
        .is_some_and(|s| matches!(s, "first" | "previous" | "les" | "the"))
    {
        if observed[0].n != N::int(count as i64 - 1) {
            return None;
        }
        scores = &observed[1..];
    }
    if scores.is_empty() || scores.iter().any(|h| h.n > cap.n) {
        return None;
    }
    let sum = scores.iter().try_fold(N::ZERO, |s, h| s.add(h.n))?;
    let size = N::int(scores.len() as i64 + 1);
    let value = target.n.mul(size)?.sub(sum)?;
    if value < N::ZERO || value > cap.n {
        return None;
    }
    let restored = scores
        .iter()
        .try_fold(value, |s, h| s.add(h.n))?
        .div(size)?;
    (restored == target.n).then_some(value)
}

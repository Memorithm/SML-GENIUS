//! Admission and disambiguation before the two arithmetic executors.
//! Keep the original passage and offsets for the evidence budget.
use super::{integer, text, Program, Token, ADD, GAP};

/// Join thin/nonbreaking or ordinary space groups before feature extraction.
/// Consume the complete chain even if its value exceeds the six-digit domain.
pub(super) fn tokens(s: &str) -> Vec<Token> {
    let source = text::tokenize(s);
    let mut out = Vec::with_capacity(source.len());
    let mut i = 0;
    while i < source.len() {
        let mut token = source[i].clone();
        let end = text::digit_group_end(&source, i, s);
        if end > i + 1 {
            for group in &source[i + 1..end] {
                token.lower.push_str(&group.lower);
            }
            token.hi = source[end - 1].hi;
            token.lemma.clone_from(&token.lower);
        }
        out.push(token);
        i = end;
    }
    out
}

pub(super) fn operand(s: &str, t: &Token) -> Option<u32> {
    let n = integer(&t.lower)?;
    let suffix = s[t.hi..].trim_start();
    if text::numeric_fragment(s, t.lo, t.hi) || suffix.starts_with(['%', '‰']) {
        return None;
    }
    Some(n)
}

/// Only explicit count constructions, with exactly two mentions of
/// the requested noun. Never infer the operator from operand values.
pub(super) fn intent(q: &[Token]) -> Option<(usize, &str)> {
    let words: Vec<_> = q.iter().map(|t| t.lower.as_str()).collect();
    let (op, i) = match words.as_slice() {
        ["how", "many", _, "altogether" | "combined"]
        | ["how", "many", _, "in", "total"]
        | ["combien", "de" | "d", _, "au", "total"]
        | ["combien", "de" | "d", _, "en", "tout"] => (ADD, 2),
        ["how", "many", "more" | "fewer", _, rest @ ..] if rest.contains(&"than") => (GAP, 3),
        ["combien", "de" | "d", _, rest @ ..]
            if rest
                .windows(3)
                .any(|w| matches!(w, ["de", "plus" | "moins", "que"])) =>
        {
            (GAP, 2)
        }
        _ => return None,
    };
    q[i].lower
        .chars()
        .all(char::is_alphabetic)
        .then_some((op, &q[i].lemma))
}

#[derive(Clone, Copy)]
pub(super) enum Selection {
    Ranked,
    Exact(Program),
    Unsupported,
}

pub(super) fn select(
    op: Option<(usize, &str)>,
    compatible: &[(usize, Option<String>)],
    count: usize,
    query: &[Token],
) -> Selection {
    if matches!(op, Some((GAP, _))) {
        // A named comparison must bind both owners to the requested quantities.
        // A name in a distractor sentence cannot authorise an unrelated pair.
        for owner in query.iter().skip(1).filter(|w| w.capital) {
            if !compatible
                .iter()
                .any(|(_, name)| name.as_ref() == Some(&owner.lower))
            {
                return Selection::Unsupported;
            }
        }
    }
    match (op, compatible) {
        (Some((op, _)), [(a, _), (b, _)]) => Selection::Exact(Program { op, a: *a, b: *b }),
        // More than two terms exceed the program arity. Do not mix in a
        // different noun to complete a pair. Retain the single READ case.
        (Some((ADD, _)), [_]) if count == 1 => Selection::Ranked,
        (Some(_), _) => Selection::Unsupported,
        (None, _) => Selection::Ranked,
    }
}

//! References spanning multiple words share the coordinates of the original
//! phrase. Never rewrite a quantity or turn a whole sentence into a number.
use super::super::{language, Fact, Refusal, Relation, Source};
use std::collections::BTreeSet;

type Result<T> = std::result::Result<T, Refusal>;

fn kin(a: &str, b: &str) -> bool {
    matches!(a, "his" | "her" | "His" | "Her")
        && matches!(
            b,
            "dad"
                | "mom"
                | "mother"
                | "father"
                | "sister"
                | "brother"
                | "cousin"
                | "son"
                | "daughter"
        )
}
pub(in super::super) fn relative(s: &str) -> bool {
    let mut t = s.split_whitespace();
    matches!((t.next(),t.next(),t.next()),(Some(a),Some(b),None) if kin(a,b))
}
pub(in super::super) fn tokens(s: &str) -> Result<Vec<&str>> {
    let w = s.split_whitespace().collect::<Vec<_>>();
    let mut out = vec![];
    let mut i = 0;
    while i < w.len() {
        if let Some([a, b]) = w.get(i..i + 2) {
            if kin(a, b) && !w.get(i + 2).is_some_and(|x| language::proper(x)) {
                out.push(language::join(s, &w[i..i + 2])?);
                i += 2;
                continue;
            }
        }
        out.push(w[i]);
        i += 1;
    }
    Ok(out)
}
pub(in super::super) fn key(s: &str) -> Option<String> {
    if relative(s) {
        Some(s.to_ascii_lowercase())
    } else if language::proper(s) {
        Some(s.to_owned())
    } else {
        None
    }
}

// A non-numerical introduction is permitted only for an explicitly
// coordinated pair going to an activity, not an arbitrary numberless fact.
pub(in super::super) fn scene<'a>(
    s: &'a str,
    rows: &[(&'a str, Source)],
) -> Result<Option<(String, String)>> {
    let Some((a, rest)) = s.split_once(" and ") else {
        return Ok(None);
    };
    let Some((b, activity)) = rest.split_once(" went ") else {
        return Ok(None);
    };
    if !language::proper(a) || !relative(b) || !matches!(rows.first(), Some((_, Source::Passage))) {
        return Ok(None);
    }
    let w = activity.split_whitespace().collect::<Vec<_>>();
    let verb = match w.as_slice() {
        [v] => v,
        [v, "at" | "in" | "on" | "to", "the" | "a", place]
            if matches!(
                *place,
                "lake" | "river" | "park" | "pool" | "beach" | "field" | "forest" | "pond"
            ) =>
        {
            v
        }
        _ => return Err(Refusal::Unsupported),
    };
    if !matches!(
        *verb,
        "fishing"
            | "swimming"
            | "shopping"
            | "hiking"
            | "running"
            | "walking"
            | "cycling"
            | "camping"
    ) {
        return Err(Refusal::Unsupported);
    }
    Ok(Some((a.to_owned(), b.to_ascii_lowercase())))
}

pub(in super::super) fn validate(
    names: &BTreeSet<String>,
    opening: Option<(String, String)>,
) -> Result<()> {
    if names.iter().any(|s| relative(s))
        && (names.len() != 2 || names.iter().filter(|s| relative(s)).count() != 1)
    {
        return Err(Refusal::Ambiguous);
    }
    if let Some((a, b)) = opening {
        if names.len() != 2 || !names.contains(&a) || !names.contains(&b) {
            return Err(Refusal::Conflict);
        }
    }
    Ok(())
}

pub(in super::super) fn actors(
    words: &[&str],
    names: &BTreeSet<String>,
    total: bool,
) -> Result<Vec<String>> {
    if words == ["they"] && total {
        return Ok(names.iter().cloned().collect());
    }
    let comma = words.iter().any(|s| s.ends_with(','));
    let mut result = Vec::new();
    if comma {
        if !total || words.len() < 4 || words[words.len() - 2] != "and" {
            return Err(Refusal::Ambiguous);
        }
        for (i, w) in words.iter().enumerate() {
            if i == words.len() - 2 {
                continue;
            }
            let w = if i + 3 < words.len() {
                w.strip_suffix(',').ok_or(Refusal::Source)?
            } else if i + 3 == words.len() {
                w.strip_suffix(',').unwrap_or(w)
            } else {
                w
            };
            let name = key(w).ok_or(Refusal::Missing)?;
            if !names.contains(&name) || result.contains(&name) {
                return Err(Refusal::Ambiguous);
            }
            result.push(name);
        }
    } else {
        if words.len() % 2 == 0 {
            return Err(Refusal::Missing);
        }
        for (i, w) in words.iter().enumerate() {
            if i % 2 == 1 {
                if *w != "and" {
                    return Err(Refusal::Unsupported);
                }
            } else {
                let name = key(w).ok_or(Refusal::Missing)?;
                if !names.contains(&name) || result.contains(&name) {
                    return Err(Refusal::Ambiguous);
                }
                result.push(name);
            }
        }
    }
    Ok(result)
}

// Pair counts can be compared through homogeneous ratios because a common
// unit conversion cancels. Offsets and mixed anchors cannot use this rule.
pub(in super::super) fn paired_object(w: &[&str]) -> bool {
    matches!(w,["pairs","of",s]if s.len()>1 && s.ends_with('s') && language::object(&[s]).is_ok())
}
pub(in super::super) fn pair_fact(goal: &str, label: &str, f: &Fact) -> bool {
    if f.offset.is_some() {
        return false;
    }
    match f.relation {
        Relation::Stock => label == goal,
        Relation::Scale => label == goal || goal.strip_prefix("pairs of ") == Some(label),
        _ => false,
    }
}

//! Narrow two-turn inventory updates. A bare remainder only has a referent
//! if the user gave one explicit count, with no competing object or scope.
use super::{
    calendar,
    memory::Memory,
    quantity,
    reason::{Answer, BUDGET},
    text::{self, Token},
};

fn any(words: &[&str], choices: &[&str]) -> bool {
    words.iter().any(|w| choices.contains(w))
}
fn words(t: &[Token]) -> Vec<&str> {
    t.iter().map(|t| t.lower.as_str()).collect()
}
fn counts(t: &[Token]) -> Vec<(i64, usize)> {
    let mut out = vec![];
    let mut i = 0;
    while i < t.len() {
        let w = &t[i].lower;
        if matches!(w.as_str(), "aucun" | "aucune" | "none" | "no") {
            out.push((0, i + 1));
        } else if !matches!(w.as_str(), "a" | "an" | "twice") {
            if let Some((mut n, mut end)) = quantity::cardinal(t, i) {
                if (20..=60).contains(&n)
                    && n % 10 == 0
                    && t.get(end).is_some_and(|x| x.lower == "et")
                    && t.get(end + 1)
                        .is_some_and(|x| matches!(x.lower.as_str(), "un" | "une"))
                {
                    n += 1;
                    end += 2;
                }
                out.push((n, end));
                i = end;
                continue;
            }
        }
        i += 1;
    }
    out
}
fn reply(n: i64, evidence: Vec<usize>, m: &Memory<'_>) -> Option<Answer> {
    (evidence
        .iter()
        .map(|&id| m.statements[id].text.len())
        .sum::<usize>()
        <= BUDGET)
        .then(|| Answer {
            text: n.to_string(),
            evidence,
            operator: "inventory",
        })
}
/// Outer None delegates to the original reader. Inner None is a final
/// refusal. This is intentionally restricted to short, plain journals.
pub(super) fn resolve(m: &Memory<'_>, q: &str, now: Option<i32>) -> Option<Option<Answer>> {
    if m.statements.len() > 16 {
        return None;
    }
    let tokens = text::tokenize(q);
    let query = words(&tokens);
    let after = match query.as_slice() {
        ["combien", "de" | "d", rest @ ..] | ["how", "many", rest @ ..] => rest,
        _ => return None,
    };
    let (noun, tail) = after.split_first()?;
    if quantity::unit(noun).is_some() {
        return None;
    }
    // A time stamp on the question is an upper bound, not its requested
    // period. Bind an explicit month/year before looking for a remainder.
    // Other temporal and compound scopes belong to the ordinary planner.
    let (form, month) = match tail {
        [form @ .., "in" | "en", name, year] => {
            let year = year
                .parse::<i32>()
                .ok()
                .filter(|y| (1900..2200).contains(y))?;
            (form, Some((year, calendar::month(name)?)))
        }
        _ => (tail, None),
    };
    if any(form, &["if", "si", "would", "could"]) {
        return Some(None);
    }
    match form {
        ["did", "i", "have"] | ["avais", "je"] if month.is_some() => {}
        ["do", "i", "have"]
        | ["do", "i", "have", "left"]
        | ["ai", "je"]
        | ["me", "reste", "t", "il"] => {}
        ["do", "i", "currently", "have"]
        | ["do", "i", "have", "now"]
        | ["ai", "je", "actuellement"]
        | ["ai", "je", "en", "tout"]
        | ["me", "reste", "t", "il", "exactement"]
        | ["do", "i", "have", "left", "exactly"]
        | ["did", "i", "keep"]
        | ["ai", "je", "gardé" | "gardées" | "gardés"]
            if month.is_none() => {}
        _ => return None,
    }
    let noun = *noun;
    let mut lines = Vec::new();
    for (id, s) in m.statements.iter().enumerate() {
        if !s.user || s.question || s.day.zip(now).is_some_and(|(d, n)| d > n) {
            continue;
        }
        if let Some(period) = month {
            let Some(day) = s.day else { continue };
            let (y, m, _) = calendar::civil(day);
            if (y, m) != period {
                continue;
            }
        }
        let ts = text::tokenize(&s.text);
        let w = words(&ts);
        let owner = any(&w, &["i", "j", "je", "me", "m"]);
        let corrected = any(
            &w,
            &[
                "correction",
                "rectification",
                "corrige",
                "correct",
                "actually",
                "rectifie",
                "rectify",
            ],
        );
        if !owner && !corrected {
            continue;
        }
        let explicit = w.contains(&noun);
        let remainder = any(
            &w,
            &[
                "left",
                "kept",
                "remaining",
                "remain",
                "reste",
                "restent",
                "restera",
                "gardé",
                "gardée",
                "gardés",
                "gardées",
            ],
        );
        let uncertain = s.intention
            || any(
                &w,
                &[
                    "maybe",
                    "perhaps",
                    "approximately",
                    "about",
                    "around",
                    "probably",
                    "not",
                    "didn",
                    "haven",
                    "cannot",
                    "can",
                    "unsure",
                    "never",
                    "if",
                    "would",
                    "could",
                    "will",
                    "might",
                    "si",
                    "pas",
                    "jamais",
                    "environ",
                    "probablement",
                    "doute",
                    "garantir",
                    "incertain",
                    "pense",
                    "prévois",
                    "voudrais",
                ],
            )
            || w.windows(2).any(|p| p == ["peut", "être"]);
        let possession = any(&w, &["have", "own", "ai", "possède"]);
        let values = counts(&ts);
        if uncertain && (explicit || remainder || corrected) {
            return Some(None);
        }
        if !possession && !remainder && !corrected {
            if explicit {
                return None;
            }
            continue;
        }
        if values.is_empty() && !explicit && !remainder && !corrected {
            continue;
        }
        let [(n, end)] = values[..] else {
            if explicit || remainder || corrected {
                return Some(None);
            }
            return None;
        };
        let direct = w.get(end) == Some(&noun);
        if explicit && !direct {
            return None;
        }
        let trailing = &w[end..];
        let bare = trailing.iter().all(|v| {
            matches!(
                *v,
                "of" | "them"
                    | "left"
                    | "remaining"
                    | "in"
                    | "all"
                    | "now"
                    | "aujourd"
                    | "hui"
                    | "actuellement"
                    | "encore"
                    | "seulement"
                    | "en"
                    | "tout"
            )
        });
        lines.push((id, n, direct, bare, remainder, corrected));
    }
    if lines.len() > 1 && lines.iter().all(|r| m.statements[r.0].day.is_some()) {
        lines.sort_by_key(|r| m.statements[r.0].day);
    }
    if month.is_some() && lines.is_empty() {
        return Some(None);
    }
    let &(last, n, direct, bare, remainder, corrected) = lines.last()?;
    if direct {
        if any(
            after,
            &[
                "kept", "keep", "gardées", "gardés", "gardé", "reste", "left",
            ],
        ) && !remainder
        {
            return None;
        }
        if lines.len() > 1 && !corrected && !remainder {
            return None;
        }
        return Some(reply(n, vec![last], m));
    }
    if !bare
        || !(remainder || corrected || any(after, &["left", "reste", "keep", "gardés", "gardées"]))
    {
        return None;
    }
    let [(first, start, true, _, _, _), _] = lines[..] else {
        return Some(None);
    };
    if (!corrected && n > start) || m.statements[first].turn == m.statements[last].turn {
        return Some(None);
    }
    Some(reply(n, vec![first, last], m))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn run(lines: &[&str], q: &str) -> Option<Option<Answer>> {
        let mut m = Memory::new(None);
        for (i, s) in lines.iter().enumerate() {
            m.append(i as u64, s)
        }
        resolve(&m, q, None)
    }
    #[test]
    fn month_is_applied_before_selection_and_cannot_borrow_a_referent() {
        let mut m = Memory::new(None);
        m.append(1, "2024/03/01 user I have 12 tokens.");
        m.append(2, "2025/01/01 user I have 4 tokens left.");
        let now = Some(calendar::days(2026, 1, 1));
        for q in [
            "How many tokens did I have in March 2024?",
            "Combien de tokens avais-je en mars 2024 ?",
        ] {
            let a = resolve(&m, q, now).unwrap().unwrap();
            assert_eq!(a.text, "12");
            assert_eq!(a.evidence, [0]);
        }
        assert_eq!(
            resolve(&m, "How many tokens do I have left?", now)
                .unwrap()
                .unwrap()
                .text,
            "4"
        );
        for q in [
            "How many tokens did I have in March 2023?",
            "How many tokens did I have in January 2027?",
        ] {
            assert_eq!(resolve(&m, q, now), Some(None));
        }
        for q in [
            "How many tokens did I have last month?",
            "How many tokens did I have in 2024?",
            "Combien de tokens ai-je au premier trimestre ?",
            "How many tokens did I have before March 2024?",
        ] {
            assert_eq!(resolve(&m, q, now), None);
        }
        let mut bare = Memory::new(None);
        bare.append(1, "2024/03/01 user I have 12 tokens.");
        bare.append(2, "2025/01/01 user I have 4 left.");
        assert_eq!(
            resolve(&bare, "How many tokens did I have in January 2025?", now),
            Some(None)
        );
        assert_eq!(
            resolve(
                &m,
                "How many tokens did I have in March 2024?",
                Some(calendar::days(2024, 2, 1))
            ),
            Some(None)
        );
    }

    #[test]
    fn word_remainder_has_both_sources_and_ignores_assistant() {
        for (q, start, update, want) in [
            (
                "How many tokens do I have left?",
                "I have 12 tokens.",
                "I have four left.",
                "4",
            ),
            (
                "Combien de livres me reste-t-il ?",
                "Je possède 32 livres.",
                "Il m'en reste vingt et un.",
                "21",
            ),
        ] {
            let a = run(&[start, "2025/02/04 assistant I have 8 tokens.", update], q)
                .unwrap()
                .unwrap();
            assert_eq!(a.text, want);
            assert_eq!(a.evidence, [0, 2]);
        }
    }
    #[test]
    fn ambiguous_hypothetical_and_missing_owner_are_terminal() {
        let q = "How many tokens do I have left?";
        let first = "I have 20 tokens.";
        for lines in [
            vec![first, "I have 7 pens.", "I have 3 left."],
            vec![first, "I have 21 left."],
            vec![first, "I might have 3 left."],
            vec!["2025/02/04 assistant I have 12 tokens.", "I have 3 left."],
            vec!["I have 12 tokens and 6 beads.", "I have 3 left."],
        ] {
            assert_eq!(run(&lines, q), Some(None))
        }
        assert_eq!(run(&[first, "I kept 6 pens."], q), None);
    }
}

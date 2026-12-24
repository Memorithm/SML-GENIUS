//! Personal intervals with a repeated, shortened object. Reuse A21's
//! correction ledger and calendar, never subtract message timestamps.
use super::*;
use sml_tutor::ccos::chronology::{Chronology, Clock};

pub(super) fn shared_object(
    x: &Index,
    q: &str,
    cap: usize,
    tutor: &Chronology,
    fr: bool,
) -> Option<String> {
    let query = request(q)?;
    if !matches!(query.op, Op::After | Op::Before) {
        return None;
    }
    let cue = words(q).find(|s| tutor.clock(s) == Some(Clock::Difference))?;
    if !matches!(cue.as_str(), "after" | "before" | "après") {
        return None;
    }
    let left = Key::new(query.left)?;
    let mut right = Key::new(query.right)?;
    let (a, b) = (
        left.content.first()?.as_str(),
        right.content.first()?.as_str(),
    );
    let pair = if matches!(query.op, Op::Before) {
        (b, a)
    } else {
        (a, b)
    };
    if !matches!(
        pair,
        ("send" | "order", "receive") | ("open", "close") | ("start", "finish")
    ) || [a, b]
        .iter()
        .any(|key| tutor.clock(key) != Some(Clock::Event))
    {
        return None;
    }
    // "received my file" may refer back to "sent my file for <topic>".
    // Bind every omitted qualifier, not just the head noun. A different
    // object in the second clause is never silently rewritten.
    if left.content.len() <= right.content.len()
        || right.content.len() < 2
        || !left.content[1..].starts_with(&right.content[1..])
    {
        return None;
    }
    right.content.truncate(1);
    right.content.extend_from_slice(&left.content[1..]);
    let mut first = Series::collect(x, &left, None, Mode::A22).choose(Pick::Unique);
    let mut last = Series::collect(x, &right, None, Mode::A22).choose(Pick::Unique);
    if matches!(query.op, Op::Before) {
        std::mem::swap(&mut first, &mut last);
    }
    let grounded = || -> Option<String> {
        let (mut u, v) = (first?, last?);
        if u.date >= v.date
            || u.sources
                .iter()
                .any(|i| v.sources.iter().any(|j| i.id == j.id))
        {
            return None;
        }
        let value = reason16::elapsed(u.date, v.date, query.unit, fr)?;
        u.sources.extend(v.sources);
        Some(result(&value, &u.sources, cap)?.0)
    };
    Some(grounded().unwrap_or_else(|| missing_text(fr).to_string()))
}

// Simple report of a duration. Keep the written number and unit together,
// require the complete subject in the same assertion and decline conflicts.
pub(super) fn reported(x: &Index, q: &str, cap: usize) -> Option<String> {
    let subject = strip_any(
        q,
        &[
            "how long have i been ",
            "how long have i had ",
            "depuis combien de temps je ",
            "depuis combien de temps ai-je ",
        ],
    )?;
    let key = Key::new(subject)?;
    if key.content.len() < 2 {
        return None;
    }
    let mut hits = BTreeMap::new();
    for (&id, p) in &x.docs {
        let Some(n) = note(id, p) else {
            continue;
        };
        if n.recorded.is_none() || !key.candidate(p) {
            continue;
        }
        for s in n.text.split_inclusive(['.', '?', '!', ';']) {
            if s.ends_with('?') || !key.matches(s) {
                continue;
            }
            let claim = folded(s);
            if unsafe_claim(&claim) {
                return None;
            }
            let Some((head, raw)) = claim
                .split_once(" for ")
                .or_else(|| claim.split_once(" depuis "))
            else {
                continue;
            };
            if !key.matches(head) || !words(head).any(|s| matches!(s.as_str(), "i" | "je" | "j")) {
                continue;
            }
            let parts = words(raw).collect::<Vec<_>>();
            let [num, unit, tail @ ..] = parts.as_slice() else {
                continue;
            };
            if reason16::number(num).is_none_or(|d| d <= 0)
                || !matches!(
                    unit.as_str(),
                    "days"
                        | "day"
                        | "years"
                        | "year"
                        | "month"
                        | "months"
                        | "week"
                        | "weeks"
                        | "an"
                        | "ans"
                        | "mois"
                        | "jours"
                        | "jour"
                        | "semaine"
                        | "semaines"
                )
                || !matches!(
                    tail.first().map(String::as_str),
                    None | Some("now" | "maintenant")
                )
                || tail.len() > 1
            {
                continue;
            }
            hits.insert(format!("{num} {unit}"), n);
        }
    }
    if hits.len() != 1 {
        return None;
    }
    let (answer, source) = hits.pop_first()?;
    Some(result(&answer, &[source], cap)?.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ask(rows: &[&str], q: &str) -> String {
        let mut x = Index::default();
        for r in rows {
            x.restore(frame(r, "OK", false)).unwrap();
        }
        chronology(
            &x,
            q,
            1024,
            &Chronology::profile().unwrap(),
            "I don't know.",
        )
        .unwrap_or_default()
    }
    const LEFT: &str = "2024-04-04 J’ai envoyé mon dossier pour le moteur le 28/02/2024.";
    const RIGHT: &str = "2024-04-05 J’ai reçu mon dossier pour le moteur le 01/03/2024.";
    const Q: &str =
        "Combien de jours après avoir envoyé mon dossier pour le moteur ai-je reçu mon dossier ?";
    #[test]
    fn object_specific_interval_is_cited_and_crosses_leap_day() {
        let other = "2024-04-06 J’ai reçu mon dossier pour le câble le 24/03/2024.";
        assert_eq!(ask(&[other, RIGHT, LEFT], Q), "2 jours [#2] [#1]");
        assert_eq!(ask(&[other, LEFT], Q), "Je ne sais pas.");
        let en = [
            "2024-06-11 I opened my ticket for the crane on June 2, 2024.",
            "2024-06-12 I closed my ticket for the crane on June 9, 2024.",
        ];
        assert_eq!(
            ask(
                &en,
                "How many weeks after I opened my ticket for the crane did I close my ticket?"
            ),
            "1 week [#0] [#1]"
        );
    }
    #[test]
    fn refuse_inversion_uncertain_assistant_or_duplicate_endpoint() {
        let third = "2024-04-05 J’ai reçu mon dossier pour le moteur le 02/03/2024.";
        for s in [
            "2024-04-05 J’ai reçu mon dossier pour le moteur le 27/02/2024.",
            "2024-04-05 Je n’ai pas reçu mon dossier pour le moteur le 01/03/2024.",
            "2024/04/05 (Fri) 08:04 assistant J’ai reçu mon dossier pour le moteur le 01/03/2024.",
            "2024-04-05 J’ai reçu mon dossier pour le moteur.",
            "2024-04-05 J’ai reçu mon dossier pour le moteur le 30/02/2024.",
        ] {
            assert_eq!(ask(&[LEFT, s], Q), "Je ne sais pas.");
        }
        assert_eq!(ask(&[LEFT, RIGHT, third], Q), "Je ne sais pas.");
    }
    #[test]
    fn reported_duration_is_not_inferred_from_the_age_of_a_turn() {
        let q = "How long have I been collecting glass beads?";
        let s = "2024-04-05 I've been collecting glass beads for seven weeks now.";
        assert_eq!(ask(&[s], q), "seven weeks [#0]");
        assert_eq!(
            ask(
                &[
                    s,
                    "2024-04-06 I've been collecting glass beads for five weeks."
                ],
                q
            ),
            ""
        );
        assert_eq!(
            ask(&["2024-04-05 I've been collecting glass beads."], q),
            ""
        );
    }
}

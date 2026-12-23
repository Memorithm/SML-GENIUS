//! An explicitly current observation in the visible proof set.
//! Earlier answers and assistant text never become user observations.
use super::*;

enum Kind {
    Count,
    Routine,
    Frequency,
}
struct Subject {
    kind: Kind,
    keys: Vec<String>,
}

fn stem(w: &str) -> &str {
    match w {
        "completed" | "finished" | "terminé" | "achevé" => "finish",
        _ if w.len() > 4 && w.ends_with('s') && !w.ends_with("ss") => &w[..w.len() - 1],
        _ => w,
    }
}

fn subject(q: &str) -> Option<Subject> {
    let kind = if q.starts_with("what time do i usually ")
        || q.starts_with("à quelle heure ") && q.contains("habituellement")
    {
        Kind::Routine
    } else if q.starts_with("how often do i ") || q.starts_with("à quelle fréquence ") {
        Kind::Frequency
    } else if (q.starts_with("how many ") || q.starts_with("combien de "))
        && (q.contains("currently ")
            || q.contains("actuellement")
            || q.contains("completed since ")
            || q.contains("terminé depuis "))
    {
        Kind::Count
    } else {
        return None;
    };
    if words(q).any(|s| {
        matches!(
            s.as_str(),
            "or" | "ou"
                | "and"
                | "et"
                | "not"
                | "pas"
                | "before"
                | "avant"
                | "would"
                | "if"
                | "si"
                | "previous"
                | "total"
                | "plus"
                | "more"
                | "less"
        )
    }) {
        return None;
    }
    let skip = "what how time do i my the to at in of have many has on are was it usually go often currently a an s these is see with for à quelle heure vais je habituellement mon ma mes le la les l de au aux sur des du d actuellement ai combien y a fréquence est sont dans pour";
    let keys = words(q)
        .filter(|w| !skip.split_whitespace().any(|a| a == w))
        .map(|w| stem(&w).to_owned())
        .collect::<Vec<_>>();
    if keys.is_empty() || keys.len() > 9 || !keys.iter().any(|w| w.chars().count() >= 3) {
        return None;
    }
    Some(Subject { kind, keys })
}

fn routine(s: &str) -> Option<String> {
    if !s.contains("usually ") && !s.contains("habituellement ") {
        return None;
    }
    let mut time = None;
    let parts = s
        .split_whitespace()
        .map(|t| t.trim_matches([',', '.', ')', '(']))
        .collect::<Vec<_>>();
    for (i, &w) in parts.iter().enumerate() {
        let Some((h, m)) = w.split_once(':') else {
            continue;
        };
        let suffix = parts.get(i + 1).copied().unwrap_or("");
        let half = matches!(suffix, "am" | "pm");
        if !(1..=2).contains(&h.len())
            || m.len() != 2
            || !h.bytes().chain(m.bytes()).all(|b| b.is_ascii_digit())
            || !matches!(parts.get(i.checked_sub(1)?).copied(), Some("at" | "à"))
            || m.parse::<u8>().ok()? > 59
            || !(if half { 1..=12 } else { 0..=23 }).contains(&h.parse::<u8>().ok()?)
            || time.is_some()
        {
            return None;
        }
        time = Some(if half {
            format!("{w} {suffix}")
        } else {
            w.to_owned()
        });
    }
    time
}

fn frequency(tokens: &[String]) -> Option<String> {
    let mut out = None;
    for (i, w) in tokens.iter().enumerate() {
        if !matches!(
            w.as_str(),
            "day" | "week" | "month" | "year" | "jour" | "semaine" | "mois" | "an"
        ) || i == 0
        {
            continue;
        }
        let v = |p: usize| i.checked_sub(p).map(|k| tokens[k].as_str()).unwrap_or("");
        let start = match v(1) {
            "every" | "each" | "chaque" => 1,
            "a" | "per" | "par" if matches!(v(2), "once" | "twice") => 2,
            "a" | "per" | "par"
                if matches!(v(2), "times" | "fois")
                    && reason16::number(v(3)).is_some_and(|x| x > 0) =>
            {
                3
            }
            _ => continue,
        };
        if out.replace(tokens[i - start..=i].join(" ")).is_some() {
            return None;
        }
    }
    out
}
fn count(s: &str, ts: &[String], noun: &str) -> Option<String> {
    if s.contains(['$', '%', '€', '£'])
        || s.chars().any(|c| c == '−')
        || s.as_bytes()
            .windows(2)
            .any(|b| matches!(b[0], b'-' | b'+') && b[1].is_ascii_digit())
    {
        return None;
    }
    let mut nums = ts
        .iter()
        .enumerate()
        .filter(|(_, t)| t.bytes().any(|b| b.is_ascii_digit()));
    let (i, w) = nums.next()?;
    if nums.next().is_some() {
        return None;
    }
    let at = |j: usize| ts.get(j).map(String::as_str).unwrap_or("");
    let digits = w.trim_end_matches(char::is_alphabetic);
    let n = digits.parse::<u32>().ok()?;
    if digits != w {
        let suffix = if (11..=13).contains(&(n % 100)) {
            "th"
        } else {
            match n % 10 {
                1 => "st",
                2 => "nd",
                3 => "rd",
                _ => "th",
            }
        };
        if &w[digits.len()..] != suffix || n == 0 || !ts.iter().any(|x| stem(x) == "finish") {
            return None;
        }
    }
    if stem(at(i + 1)) == noun
        || (i > 0
            && matches!(at(i - 1), "currently" | "actuellement")
            && matches!(at(i + 1), "" | "and" | "et"))
    {
        Some(n.to_string())
    } else {
        None
    }
}

// A correction can name a new count or withdraw confidence. Do not remove
// negation indiscriminately: the French restrictive "ne ... que" is positive
// only in the specific first-person construction below.
fn replacement<'a>(s: &'a str, kind: &Kind) -> Option<&'a str> {
    if !matches!(kind, Kind::Count) {
        return None;
    }
    let tail = ["correction", "rectification", "mise à jour", "update"]
        .iter()
        .find_map(|prefix| {
            let rest = s.strip_prefix(prefix)?;
            rest.starts_with([' ', ',', ':'])
                .then_some(rest.trim_start())
        })?;
    let (topic, body) = tail.split_once([',', ':'])?;
    if unsafe_claim(topic)
        || ![
            "i have ",
            "i now have ",
            "i currently have ",
            "j'ai ",
            "il me reste ",
            "il ne me reste que ",
        ]
        .iter()
        .any(|p| body.trim_start().starts_with(p))
    {
        return None;
    }
    Some(body.trim_start())
}

fn withdrawn(s: &str) -> bool {
    [
        "unconfirmed",
        "not confirmed",
        "unverified",
        "à confirmer",
        "à vérifier",
        "en attente de confirmation",
        "provisoire",
        "provisional",
        "withdraw",
        "révoque",
        "ne sais plus",
        "ne suis plus",
        "ne me souviens plus",
        "n'ai aucune idée",
        "ne peux plus",
        "ignore combien",
        "je ne connais plus",
        "plus certain",
        "plus sûre",
        "plus sûr",
        "forgot how many",
        "lost track",
        "unsure",
        "uncertain",
        "used to ",
        "auparavant ",
    ]
    .iter()
    .any(|cue| s.contains(cue))
}

pub(super) fn latest(x: &Index, q: &str, cap: usize, fr: bool) -> Option<String> {
    let query = subject(q)?;
    let mut dated: BTreeMap<i64, BTreeMap<String, Note<'_>>> = BTreeMap::new();
    let mut uncertain = None;
    let mut unowned = false;
    for (&id, p) in &x.docs {
        let Some(n) = note(id, p) else {
            continue;
        };
        let Some(day) = n.recorded else {
            continue;
        };
        if body(&p.text).1 != Some(true) {
            continue;
        }
        for phrase in n.text.split_inclusive(['.', '?', '!', ';']) {
            if phrase.ends_with('?') {
                continue;
            }
            let full = folded(phrase);
            // A scheduling preamble may describe another time. Isolate a
            // self-contained habitual clause, never a conditional one.
            let claim = if matches!(query.kind, Kind::Routine) {
                let part = full
                    .rsplit_once(" before ")
                    .or_else(|| full.rsplit_once(" avant que "));
                match part {
                    Some((pre, item))
                        if item.starts_with("i ")
                            && item.contains(", which ")
                            && !unsafe_claim(pre) =>
                    {
                        item
                    }
                    _ => full.as_str(),
                }
            } else {
                full.as_str()
            };
            let revised = replacement(claim, &query.kind);
            let tokens = words(claim).collect::<Vec<_>>();
            let pending = withdrawn(claim);
            if !query
                .keys
                .iter()
                .all(|key| tokens.iter().any(|v| stem(v) == key))
            {
                continue;
            }
            if revised.is_none()
                && !pending
                && !disowns(claim)
                && !tokens
                    .iter()
                    .any(|v| matches!(v.as_str(), "i" | "je" | "j"))
            {
                unowned = true;
                continue;
            }
            if (revised.is_none() && disowns(claim))
                || pending
                || (claim.contains(" ne ") && !claim.contains("il ne me reste que "))
            {
                uncertain = Some(uncertain.unwrap_or(0).max(day));
                continue;
            }
            let correction = revised.is_some();
            let claim = revised.unwrap_or(claim);
            let tokens = words(claim).collect::<Vec<_>>();
            if unsafe_claim(claim)
                || tokens.iter().any(|s| {
                    (s == "il" && !correction)
                        || matches!(
                            s.as_str(),
                            "he" | "she"
                                | "they"
                                | "his"
                                | "her"
                                | "their"
                                | "son"
                                | "daughter"
                                | "mother"
                                | "father"
                                | "husband"
                                | "wife"
                                | "brother"
                                | "sister"
                                | "friend"
                                | "frère"
                                | "sœur"
                                | "mère"
                                | "père"
                                | "ami"
                                | "amie"
                                | "fils"
                                | "fille"
                                | "you"
                                | "tu"
                                | "vous"
                                | "want"
                                | "aim"
                                | "souhaite"
                                | "voudrais"
                                | "future"
                                | "over"
                                | "under"
                                | "least"
                                | "maximum"
                                | "minimum"
                                | "nearly"
                                | "elle"
                                | "ils"
                                | "elles"
                                | "might"
                                | "roughly"
                                | "environ"
                                | "around"
                                | "approximately"
                                | "either"
                                | "or"
                                | "ou"
                                | "previously"
                                | "formerly"
                                | "autrefois"
                                | "yesterday"
                                | "hier"
                        )
                })
            {
                if correction {
                    uncertain = Some(uncertain.unwrap_or(0).max(day));
                }
                unowned = true;
                continue;
            }
            let value = match query.kind {
                Kind::Routine => routine(claim),
                Kind::Frequency => frequency(&tokens),
                Kind::Count => count(claim, &tokens, &query.keys[0]),
            };
            if let Some(value) = value {
                dated.entry(day).or_default().insert(value, n);
            } else if correction
                || (matches!(query.kind, Kind::Routine) && claim.contains(':'))
                || (matches!(query.kind, Kind::Count)
                    && (claim.contains("currently ") || claim.contains("actuellement ")))
            {
                uncertain = Some(uncertain.unwrap_or(0).max(day));
            }
        }
    }
    let Some((day, mut alternatives)) = dated.pop_last() else {
        // No lexical fallback from a relative's or a quoted observation.
        // A separate dated self-report can still answer the question.
        return (unowned || uncertain.is_some()).then(|| missing_text(fr).to_owned());
    };
    if alternatives.len() != 1 || uncertain.is_some_and(|latest| latest >= day) {
        return Some(missing_text(fr).to_owned());
    }
    let (answer, proof) = alternatives.pop_first()?;
    Some(result(&answer, &[proof], cap)?.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ask(rows: &[&str], q: &str) -> String {
        let mut x = Index::default();
        for r in rows {
            x.restore(frame(r, "OK", false)).unwrap();
        }
        latest(&x, q, 1024, language(q)).unwrap_or_default()
    }
    #[test]
    fn only_a_current_self_report_on_the_same_subject_can_win() {
        let q = "how many crates do i currently have";
        let a = "2024/03/06 (Wed) 10:11 user I currently have 9 crates.";
        let b = "2024/03/05 (Tue) 19:11 user I currently have 10 crates.";
        let c = "2024/03/06 (Wed) 09:11 user I currently have 8 crates.";
        let d = "2024/03/08 (Fri) 08:04 assistant I currently have 11 crates.";
        assert_eq!(ask(&[a, b, d], q), "9 [#0]");
        assert_eq!(ask(&[a, c], q), "I don't know.");
        for bad in [
            "I need at least 6 crates.",
            "My sister currently has 6 crates.",
            "I previously had 20 crates.",
            "I currently have 2 crates or 4 crates.",
            "I want 8 crates.",
            "I currently have -9 crates.",
        ] {
            let line = format!("2024/03/06 (Wed) 09:11 user {bad}");
            assert!(matches!(ask(&[&line], q).as_str(), "" | "I don't know."));
        }
    }
    #[test]
    fn third_party_alone_never_reenables_an_unqualified_answer() {
        let q = "how often do i visit the station";
        let a = "2024/03/06 (Wed) 10:11 user My sister visits the station every week.";
        let b = "2024/03/05 (Tue) 10:11 user I visit the station every month.";
        assert_eq!(ask(&[a], q), "I don't know.");
        assert_eq!(ask(&[b, a], q), "every month [#0]");
    }

    #[test]
    fn self_correction_and_retraction_are_not_evidence_for_the_old_number() {
        let q = "combien de casiers ai-je actuellement pour le dépôt";
        let a = "2024/03/06 (Wed) 10:11 user J'ai actuellement 8 casiers pour le dépôt.";
        let b = "2024/03/07 (Thu) 10:11 user Rectification pour le dépôt : il ne me reste que 5 casiers.";
        let c =
            "2024/03/08 (Fri) 11:10 user Je ne sais plus combien de casiers j'ai pour le dépôt.";
        let d =
            "2024/03/07 (Thu) 10:11 user Rectification pour le dépôt : j'ai peut-être 5 casiers.";
        let e = "2024/03/09 (Sat) 10:11 user J'ai actuellement 4 casiers pour le dépôt.";
        let f = "2024/03/09 (Sat) 10:11 user Le stock de casiers pour le dépôt est provisoire.";
        let g = "2024/03/09 (Sat) 10:11 user Le stock de casiers pour le garage est provisoire.";
        assert_eq!(ask(&[f, a], q), "Je ne sais pas.");
        assert_eq!(ask(&[g, a], q), "8 [#1]");
        assert_eq!(ask(&[a, b], q), "5 [#1]");
        assert_eq!(ask(&[c, b, a], q), "Je ne sais pas.");
        assert_eq!(ask(&[d, a], q), "Je ne sais pas.");
        assert_eq!(ask(&[b, c, e], q), "4 [#2]");
    }
    #[test]
    fn explicit_routine_and_frequency_are_distinct() {
        let q = "what time do i usually go to the depot";
        let a = "2024/03/06 (Wed) 09:11 user I usually go to the depot at 6:45 pm.";
        let b = "2024/03/08 (Fri) 09:11 user I go to the depot every week.";
        assert_eq!(ask(&[a, b], q), "6:45 pm [#0]");
        assert_eq!(
            ask(&[a, b], "how often do i go to the depot"),
            "every week [#1]"
        );
        assert_eq!(ask(&[b], q), "");
        assert_eq!(
            ask(
                &["2024/03/06 (Wed) 09:11 user I usually go to the depot at 7:70 am."],
                q
            ),
            "I don't know."
        );
        let c = "2024/03/09 (Sat) 10:34 user I usually go to the depot at 27:00.";
        assert_eq!(ask(&[a, c], q), "I don't know.");
    }
}

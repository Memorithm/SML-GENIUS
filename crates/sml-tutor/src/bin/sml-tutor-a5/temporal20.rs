//! A20 projects the surviving journal onto two dates: when an assertion
//! applies and when it was recorded. No answer is a new observation.
use super::*;
use compose::day;

#[path = "interval20.rs"]
mod interval;

#[path = "amend21.rs"]
mod amend;
#[path = "sessions21.rs"]
mod sessions;
pub(crate) use sessions::chronology;
#[cfg(test)]
#[path = "sessions21_tests.rs"]
mod sessions_tests;

type Reply20 = (String, usize);
const MAX_MATCHES: usize = 4096;

fn calendar(s: &str) -> Option<i64> {
    if let Some(d) = day(s) {
        return Some(d);
    }
    let parts: Vec<_> = s.split('/').collect();
    let [a, b, c] = parts.as_slice() else {
        return None;
    };
    if !parts.iter().all(|p| p.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }
    match (a.len(), b.len(), c.len()) {
        (4, 2, 2) => day(&format!("{a}-{b}-{c}")),
        (2, 2, 4) => day(&format!("{c}-{b}-{a}")),
        _ => None,
    }
}

// A message timestamp is a recording date. It cannot date an event by itself.
#[derive(Clone, Copy)]
struct Note<'a> {
    id: u64,
    recorded: Option<i64>,
    text: &'a str,
    bytes: usize,
}

fn note(id: u64, p: &Passage) -> Option<Note<'_>> {
    if !p.first {
        return None;
    }
    let raw = p.text.trim();
    let (mut text, role) = body(raw);
    if role == Some(false) {
        return None;
    }
    let mut recorded = None;
    if let Some((date, rest)) = raw.split_once(' ') {
        if let Some(d) = calendar(date) {
            recorded = Some(d);
            if role.is_none() {
                text = rest.trim_start();
                if text.starts_with('(') || text.starts_with("assistant ") {
                    return None;
                }
                text = text.strip_prefix("user ").unwrap_or(text);
            }
        }
    }
    Some(Note {
        id,
        recorded,
        text: text.trim().trim_end_matches(['.', ' ']),
        bytes: raw.len(),
    })
}

fn result(value: &str, notes: &[Note<'_>], cap: usize) -> Option<Reply20> {
    let used = notes
        .iter()
        .try_fold(0usize, |n, s| n.checked_add(s.bytes))?;
    if notes.is_empty() || used > cap {
        return None;
    }
    let mut out = value.to_owned();
    for n in notes {
        out.push_str(&format!(" [#{}]", n.id));
    }
    Some((out, used))
}

fn folded(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
        .replace('’', "'")
}

fn strip_any<'a>(s: &'a str, prefixes: &[&str]) -> Option<&'a str> {
    prefixes.iter().find_map(|p| s.strip_prefix(p))
}

fn clean(s: &str) -> Option<String> {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.is_empty()
        || s.len() > 128
        || !s
            .chars()
            .all(|c| c.is_alphanumeric() || " -'’%€$£".contains(c))
        || !s.chars().any(|c| c.is_alphanumeric())
        || words(&s).any(|w| {
            matches!(
                w.as_str(),
                "no" | "might"
                    | "uncertain"
                    | "possibly"
                    | "pending"
                    | "cancelled"
                    | "annulé"
                    | "annulée"
                    | "plus"
                    | "sans"
                    | "perhaps"
                    | "not"
                    | "never"
                    | "pas"
                    | "jamais"
                    | "maybe"
                    | "peut"
                    | "if"
                    | "si"
                    | "or"
                    | "ou"
                    | "unknown"
                    | "inconnu"
                    | "inconnue"
                    | "probably"
                    | "probablement"
                    | "instead"
                    | "lieu"
                    | "and"
                    | "et"
            )
        })
    {
        return None;
    }
    Some(s)
}

struct QueryDate<'a> {
    key: &'a str,
    effective: i64,
    known: Option<i64>,
}

fn question(s: &str) -> Option<QueryDate<'_>> {
    let s = strip_any(
        s,
        &[
            "which city was ",
            "in which city was ",
            "what city was ",
            "dans quelle ville se trouvait ",
            "dans quelle ville était ",
            "où se situait ",
            "où se trouvait ",
            "where was ",
            "what was ",
            "what is ",
            "where is ",
            "quel était ",
            "quelle était ",
            "où était ",
            "quel est ",
            "quelle est ",
            "où est ",
        ],
    )?;
    let (s, known) = match s
        .rsplit_once(" as known on ")
        .or_else(|| s.rsplit_once(" d'après le journal du "))
    {
        Some((head, t)) => (head, Some(calendar(t)?)),
        None => (s, None),
    };
    for sep in [
        " immediately before ",
        " juste avant le ",
        " before ",
        " avant le ",
        " as of ",
        " on ",
        " au ",
        " le ",
    ] {
        if let Some((key, date)) = s.rsplit_once(sep) {
            if let Some(d) = calendar(date) {
                let strict = sep.contains("before") || sep.contains("avant");
                return Some(QueryDate {
                    key: [" located in", " based in", " located", " based"]
                        .into_iter()
                        .find_map(|suffix| key.strip_suffix(suffix))
                        .unwrap_or(key)
                        .trim(),
                    effective: d - i64::from(strict),
                    known,
                });
            }
        }
    }
    None
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Set,
    Revise,
    Withdraw,
}

struct Change<'a> {
    note: Note<'a>,
    kind: Action,
    value: String,
    old: Option<String>,
}

fn header(s: &str) -> Option<(Action, &str, &str)> {
    // The operation may start in either case. Preserve the value verbatim.
    let prefix = |choices: &[&str]| opening(s, choices);
    let (kind, rest) = if let Some(v) = prefix(&["since ", "as of ", "depuis le ", "à partir du "])
    {
        (Action::Set, v)
    } else if let Some(v) = prefix(&["correction for ", "rectification du ", "correction du "]) {
        (Action::Revise, v)
    } else {
        (
            Action::Withdraw,
            prefix(&["withdrawal for ", "retrait du "])?,
        )
    };
    let (date, text) = if kind == Action::Set {
        let (date, text) = rest.split_once(char::is_whitespace)?;
        (date.strip_suffix(',').unwrap_or(date), text)
    } else {
        rest.split_once(':')?
    };
    Some((kind, date.trim(), text.trim()))
}

fn assignment(s: &str) -> Option<(&str, &str)> {
    [
        " is in ",
        " is located in ",
        " is based in ",
        " est à ",
        " est de ",
        " is ",
        " est ",
        " vaut ",
        " se trouve à ",
        " se situe à ",
        " has been in ",
    ]
    .into_iter()
    .filter_map(|sep| s.split_once(sep))
    .min_by_key(|(key, _)| key.len())
}

// Turn a small set of explicit location statements into the same
// (operation, effective date, complete subject, value) as the journal.
// Dates, old values, recording cutoffs and provenance still go through
// the shared resolver. A sentence about moving another object is not proof.
type Entry<'a> = (Action, &'a str, &'a str, &'a str);

fn opening<'a>(s: &'a str, choices: &[&str]) -> Option<&'a str> {
    choices.iter().find_map(|p| {
        let start = s.get(..p.len())?;
        (start.to_lowercase() == *p).then(|| &s[p.len()..])
    })
}

fn record(s: &str) -> Option<Entry<'_>> {
    let amended = opening(
        s,
        &[
            "i was mistaken, ",
            "i was wrong, ",
            "i made a mistake, ",
            "correction: ",
            "correction : ",
            "rectification : ",
            "rectification: ",
            "je me suis trompé, ",
            "je me suis trompée, ",
            "erreur de ma part, ",
        ],
    );
    let s = amended.unwrap_or(s);
    let kind = if amended.is_some() {
        Action::Revise
    } else {
        Action::Set
    };
    if let Some((action, start, body)) = header(s) {
        if action == Action::Withdraw {
            return Some((action, start, body, ""));
        }
        let (key, value) = assignment(body).unwrap_or((body, ""));
        return Some((
            if action == Action::Revise {
                action
            } else {
                kind
            },
            start,
            key,
            value,
        ));
    }
    if let Some(rest) = opening(s, &["on ", "le "]) {
        let (start, action) = rest.split_once(", ")?;
        let (key, value) =
            if let Some(en) = opening(action, &["i set up ", "i moved ", "i relocated "]) {
                en.rsplit_once(" to ").or_else(|| en.rsplit_once(" in "))?
            } else {
                let fr = opening(
                    action,
                    &[
                        "j’ai installé ",
                        "j'ai installé ",
                        "j'ai déplacé ",
                        "j’ai déplacé ",
                    ],
                )?;
                fr.rsplit_once(" à ")?
            };
        return Some((kind, start, key, value));
    }
    let (fact, start) = s
        .rsplit_once(" since ")
        .or_else(|| s.rsplit_once(" depuis le "))?;
    let (key, value) = assignment(fact.strip_suffix(',').unwrap_or(fact))?;
    Some((kind, start, key, value))
}

// A clearly signalled correction that cannot be parsed is not permission
// to confidently repeat the old value. Do not look beyond a past cutoff.
fn unresolved(s: &str, key: &str) -> bool {
    let text = folded(s);
    let signal = strip_any(
        &text,
        &[
            "correction ",
            "correction:",
            "rectification ",
            "rectification:",
            "withdrawal ",
            "retrait ",
            "je me suis trompé",
            "je me suis trompée",
            "i was mistaken",
            "i was wrong",
            "i made a mistake",
            "erreur de ma part",
            "i need to correct ",
            "je dois corriger ",
            "i take back ",
            "je retire ",
        ],
    );
    signal.is_some() && format!(" {} ", norm(&text)).contains(&format!(" {} ", norm(key)))
}

// Conflicts in one version never select a winner by insertion order.
// A correction consumes a specifically attested predecessor on that date.
fn resolve(mut changes: Vec<Change<'_>>, cap: usize) -> Option<Reply20> {
    changes.sort_by_key(|c| c.note.recorded);
    let mut active: Option<String> = None;
    let mut support = vec![];
    let mut last = None;
    let mut correction = None;
    let mut undated = false;
    for c in changes {
        let clock = c.note.recorded;
        if correction.is_some() && correction == clock {
            return None;
        }
        match c.kind {
            Action::Withdraw => return None,
            Action::Set => {
                if let Some(ref v) = active {
                    if v != &c.value {
                        return None;
                    }
                } else {
                    active = Some(c.value);
                    support.push(c.note);
                }
            }
            Action::Revise => {
                if undated
                    || last? >= clock?
                    || c.old.as_ref() != active.as_ref()
                    || c.old.as_ref() == Some(&c.value)
                {
                    return None;
                }
                active = Some(c.value);
                support.push(c.note);
                correction = clock;
            }
        }
        undated |= clock.is_none();
        last = clock;
    }
    result(&active?, &support, cap)
}

fn snapshot(
    x: &Index,
    q: &QueryDate<'_>,
    cap: usize,
    tracked: &mut bool,
    revisions: bool,
) -> Option<Reply20> {
    let key = clean(q.key)?;
    let index = words(&key)
        .filter_map(|w| x.lists.get(&w))
        .min_by_key(|s| s.len())?;
    if index.len() > MAX_MATCHES {
        *tracked = true;
        return None;
    }
    let mut latest = 0;
    let mut selected = vec![];
    for &id in index.keys() {
        let Some(n) = note(id, &x.docs[&id]) else {
            continue;
        };
        let future = matches!((q.known,n.recorded),(Some(limit),Some(when)) if when > limit);
        let rewrite = if revisions {
            match amend::normalize(n.text, &key) {
                Ok(v) => v,
                Err(()) if future => continue,
                Err(()) => {
                    *tracked = true;
                    return None;
                }
            }
        } else {
            None
        };
        let Some((kind, start, subject, raw)) = record(rewrite.as_deref().unwrap_or(n.text)) else {
            if !future && unresolved(n.text, &key) {
                *tracked = true;
                return None;
            }
            continue;
        };
        if folded(subject) != key {
            if !future && kind == Action::Revise && raw.is_empty() && unresolved(n.text, &key) {
                *tracked = true;
                return None;
            }
            continue;
        }
        *tracked = true;
        if future {
            continue;
        }
        let effective = calendar(start)?;
        if effective > q.effective || effective < latest {
            continue;
        }
        if effective > latest {
            selected.clear();
            latest = effective;
        }
        selected.push((n, kind, raw.to_owned()));
    }
    // A withdrawn or malformed old version need not poison a later independent one.
    let mut changes = Vec::new();
    for (n, kind, raw) in selected {
        if q.known.is_some() && n.recorded.is_none() {
            return None;
        }
        if x.docs.get(&(n.id + 1)).is_some_and(|p| !p.first) {
            return None;
        }
        let (value, old) = match kind {
            Action::Set => (clean(&raw)?, None),
            Action::Withdraw => (String::new(), None),
            Action::Revise => {
                let (v, old) = raw
                    .split_once(" instead of ")
                    .or_else(|| raw.split_once(" au lieu de "))
                    .or_else(|| raw.split_once(", not "))
                    .or_else(|| raw.split_once(", et non à "))
                    .or_else(|| raw.split_once(", et non "))?;
                (clean(v)?, Some(clean(old)?))
            }
        };
        changes.push(Change {
            note: n,
            kind,
            value,
            old,
        });
    }
    resolve(changes, cap)
}

pub(super) fn answer(
    x: &Index,
    q: &str,
    cap: usize,
    fr: bool,
    events: bool,
    prior: &str,
) -> Option<Reply20> {
    if q.len() > 512 || q.contains(['[', ']']) {
        return None;
    }
    let plain = q.trim().trim_end_matches('?').trim_end();
    let lower = folded(plain);
    let missing = || (missing_text(fr).to_owned(), 0);
    if let Some(query) = question(&lower) {
        let mut tracked = false;
        let reply = snapshot(x, &query, cap, &mut tracked, false);
        // Keep the older dated fact store (including /learn) reachable.
        // Never revive it behind a future observation, conflict or withdrawal.
        if !tracked
            && query.known.is_none()
            && lower.split_whitespace().last().and_then(day) == Some(query.effective)
            && prior.rsplit_once(" [").is_some_and(|(_, proof)| {
                let Some((key, rest)) = proof.split_once(" = ") else {
                    return false;
                };
                folded(key) == query.key
                    && rest
                        .strip_suffix(")]")
                        .and_then(|v| v.rsplit_once(" ("))
                        .and_then(|(_, date)| day(date))
                        .is_some_and(|d| d <= query.effective)
            })
        {
            return None;
        }
        return Some(reply.unwrap_or_else(missing));
    }
    let dated = strip_any(
        &lower,
        &[
            "which city was ",
            "in which city was ",
            "what city was ",
            "dans quelle ville se trouvait ",
            "dans quelle ville était ",
            "où se situait ",
            "où se trouvait ",
            "where was ",
            "what was ",
            "what is ",
            "where is ",
            "quel était ",
            "quelle était ",
            "où était ",
            "quel est ",
            "quelle est ",
            "où est ",
        ],
    )
    .is_some()
        && lower.split_whitespace().last().is_some_and(|s| {
            s.bytes().any(|c| c.is_ascii_digit()) && s.matches(['-', '/']).count() == 2
        });
    if dated || lower.contains(" as known on ") || lower.contains(" d'après le journal du ") {
        return Some(missing());
    }
    if events {
        return interval::read(x, &lower, cap, fr);
    }
    None
}
#[cfg(test)]
fn across(x: &Index, q: &str, cap: usize, fixes: bool) -> Option<Reply20> {
    across_mode(x, q, cap, if fixes { Mode::A21 } else { Mode::A21Link })
}

#[path = "totals22.rs"]
mod totals;
pub(super) fn across_mode(x: &Index, q: &str, cap: usize, mode: Mode) -> Option<Reply20> {
    if q.len() > 512 || q.contains(['[', ']']) {
        return None;
    }
    let q = q.trim().trim_end_matches('?').trim_end();
    let (at, q) = if let Some(mark) = q.strip_prefix('@') {
        let (day, text) = mark.split_once(' ')?;
        if !history::date(day) || x.question_day.as_deref().is_some_and(|d| d != day) {
            return Some((missing_text(language(text)).to_owned(), 0));
        }
        (Some(calendar(day)?), text.trim())
    } else {
        (x.question_day.as_deref().and_then(calendar), q)
    };
    let fr = language(q);
    let s = folded(q);
    if mode == Mode::A22 {
        if let Some(v) = totals::answer(x, &s, at, cap, fr) {
            return Some(v);
        }
    }
    if mode != Mode::A21Link {
        if let Some(mut query) = question(&s) {
            if let Some(clock) = at {
                query.known = Some(clock.min(query.known.unwrap_or(clock)));
            }
            let mut tracked = false;
            let response = snapshot(x, &query, cap, &mut tracked, true);
            if tracked {
                return Some(response.unwrap_or_else(|| (missing_text(fr).to_owned(), 0)));
            }
            return None;
        }
    }
    sessions::answer(x, &s, at, cap, fr, mode)
}

#[cfg(test)]
mod tests {
    use super::*;
    const BASE: &str = "2026-03-03 Since 2026-03-01, my lab code is Ash.";
    const REVISE: &str =
        "2026-03-07 Correction for 2026-03-01: my lab code is Lime instead of Ash.";
    const NEXT: &str = "2026-03-08 Since 2026-03-06, my lab code is Sand.";
    const Q: &str = "What was my lab code on 2026-03-05?";
    const UNKNOWN_EN: &str = "I don't know.";

    fn probe(lines: &[&str], q: &str, cap: usize) -> Option<Reply20> {
        let mut x = Index::default();
        for row in lines {
            x.restore(frame(row, "OK", false)).unwrap();
        }
        answer(&x, q, cap, language(q), true, "")
    }
    fn ask(lines: &[&str], q: &str) -> String {
        probe(lines, q, 1024).expect("A20 route").0
    }

    #[test]
    fn revision_is_retroactive_only_in_the_current_view() {
        let notes = [NEXT, REVISE, BASE];
        assert_eq!(ask(&notes, Q), "Lime [#2] [#1]");
        assert_eq!(
            ask(
                &notes,
                "What was my lab code on 2026-03-05 as known on 2026-03-02?"
            ),
            UNKNOWN_EN
        );
        assert_eq!(
            ask(
                &notes,
                "What was my lab code on 2026-03-05 as known on 2026-03-03?"
            ),
            "Ash [#2]"
        );
        assert_eq!(
            ask(
                &notes,
                "What was my lab code on 2026-03-05 as known on 2026-03-07?"
            ),
            "Lime [#2] [#1]"
        );
        assert_eq!(
            ask(
                &notes,
                "What was my lab code immediately before 2026-03-06?"
            ),
            "Lime [#2] [#1]"
        );
        assert_eq!(
            ask(&notes, "What was my lab code on 2026-03-06?"),
            "Sand [#0]"
        );
        assert_eq!(
            ask(&notes, "What was my lab code on 2026-02-28?"),
            UNKNOWN_EN
        );
    }
    #[test]
    fn provenance_chain_requires_every_original_and_its_budget() {
        let last = "2026-03-15 Correction for 2026-03-01: my lab code is Elm instead of Lime.";
        let notes = [BASE, REVISE, last];
        let cap = notes.iter().map(|n| n.len()).sum();
        assert_eq!(
            probe(&notes, Q, cap),
            Some(("Elm [#0] [#1] [#2]".into(), cap))
        );
        assert_eq!(probe(&notes, Q, cap - 1), Some((UNKNOWN_EN.into(), 0)));
        assert_eq!(ask(&[REVISE, last], Q), UNKNOWN_EN);
        assert_eq!(ask(&[BASE, last], Q), UNKNOWN_EN);
        assert_eq!(ask(&[BASE, BASE, REVISE], Q), "Lime [#0] [#2]");
    }
    #[test]
    fn same_day_disagreement_and_unsupported_replacements_are_not_tiebroken() {
        for n in [
            "2026-03-03 Since 2026-03-01, my lab code is Oak.",
            "2026-03-03 Correction for 2026-03-01: my lab code is Yew instead of Ash.",
            "2026-03-08 Correction for 2026-03-01: my lab code is Yew instead of Oak.",
            "2026-03-08 Correction for 2026-03-01: my lab code is no longer available.",
            "2026-03-04 Since 2026-03-01, my lab code is not Ash.",
            "2026-03-06 Withdrawal for 2026-03-01: my lab code.",
            "2026-03-06 Since 2026-02-29, my lab code is Lime.",
        ] {
            assert_eq!(ask(&[BASE, n], Q), UNKNOWN_EN, "{n}");
            assert_eq!(ask(&[n, BASE], Q), UNKNOWN_EN, "{n}");
        }
    }
    #[test]
    fn withdrawal_does_not_restore_an_expired_value() {
        let all = [
            BASE,
            NEXT,
            "2026-03-09 Withdrawal for 2026-03-06: my lab code.",
        ];
        assert_eq!(ask(&all, "What was my lab code on 2026-03-07?"), UNKNOWN_EN);
        assert_eq!(
            ask(
                &all,
                "What was my lab code on 2026-03-07 as known on 2026-03-08?"
            ),
            "Sand [#1]"
        );
        assert_eq!(ask(&all, Q), "Ash [#0]");
    }
    #[test]
    fn keys_are_whole_and_roles_are_distinct() {
        let notes = [
            BASE,
            "2026/03/04 (Wed) 07:10 assistant Since 2026-03-04, my lab code is Lime.",
            "2026-03-04 Since 2026-03-04, my backup lab code is Fog.",
            "2026-03-05 Since 2026-03-05, your lab code is Sand.",
        ];
        assert_eq!(ask(&notes, Q), "Ash [#0]");
        assert_eq!(
            ask(&notes, "What was my backup lab code on 2026-03-05?"),
            "Fog [#2]"
        );
        assert!(probe(&notes, "Where is my key?", 1024).is_none());
        assert_eq!(
            ask(
                &["Since 2026-03-01, my lab code is Sand."],
                "What was my lab code on 2026-03-05 as known on 2026-03-08?"
            ),
            UNKNOWN_EN
        );
    }
    #[test]
    fn french_leap_day_and_last_reported_day_are_inclusive() {
        let notes=["2024/03/02 (Sat) 09:00 user Depuis le 29/02/2024, mon dépôt est à Liège.",
            "2024/03/03 (Sun) 07:00 user Rectification du 29/02/2024 : mon dépôt est à Sète au lieu de Liège."];
        assert_eq!(
            ask(&notes, "Où était mon dépôt le 29/02/2024 ?"),
            "Sète [#0] [#1]"
        );
        assert_eq!(
            ask(
                &notes,
                "Où était mon dépôt le 29/02/2024 d’après le journal du 02/03/2024 ?"
            ),
            "Liège [#0]"
        );
        assert_eq!(
            ask(&notes, "Où était mon dépôt juste avant le 29/02/2024 ?"),
            UNKNOWN
        );
    }
    #[test]
    fn first_and_last_use_distinct_event_dates_not_statement_order() {
        let notes = [
            "2024/03/05 (Tue) 09:00 user I visited York yesterday.",
            "2024/02/29 (Thu) 09:00 user I visited York two days ago.",
            "2024/02/21 (Wed) 09:00 assistant I visited York on 2024-02-20.",
            "2024-03-06 I visited York on 2024-03-04.",
            "2024-03-07 I visited York station on 2024-02-01.",
        ];
        assert_eq!(
            ask(&notes, "When did I first visit York?"),
            "2024-02-27 [#1]"
        );
        assert_eq!(
            ask(&notes, "When did I last visit York?"),
            "2024-03-04 [#0]"
        );
        assert_eq!(ask(&notes, "When did I visit York?"), UNKNOWN_EN);
        let q = "How many days elapsed between the first and last time I visited York?";
        assert_eq!(ask(&notes, q), "6 days [#1] [#0]");
        assert_eq!(ask(&notes[..1], q), UNKNOWN_EN);
        assert_eq!(
            ask(
                &notes,
                "How many weeks elapsed between the first and last time I visited York?"
            ),
            UNKNOWN_EN
        );
    }
    #[test]
    fn exact_intervals_do_not_swap_direction_or_round() {
        let notes = [
            "I visited Bristol on 2025-03-01.",
            "I visited York on 2025-03-15.",
        ];
        assert_eq!(
            ask(
                &notes,
                "How many weeks after I visited Bristol did I visit York?"
            ),
            "2 weeks [#0] [#1]"
        );
        assert_eq!(
            ask(
                &notes,
                "How many days after I visited York did I visit Bristol?"
            ),
            UNKNOWN_EN
        );
        assert_eq!(
            ask(
                &notes,
                "How many months between when I visited York and when I visited Bristol?"
            ),
            UNKNOWN_EN
        );
        let fr = [
            "J’ai ouvert le dossier le 01/03/2026.",
            "J’ai remis le dossier le 15/03/2026.",
        ];
        assert_eq!(ask(&fr,"Combien de semaines entre le jour où j’ai ouvert le dossier et le jour où j’ai remis le dossier ?"),"2 semaines [#0] [#1]");
    }
    #[test]
    fn no_date_is_implied_by_a_message_timestamp() {
        for n in [
            "2026-03-02 I visited York.",
            "I visited York yesterday.",
            "2026-03-02 I visited York on 2026-04-04.",
            "I visited York on 2024-04-30 and 2024-06-10.",
            "I visited York on 1900-02-29.",
            "2026-03-20 I visited York on yesterday foo 2026.",
            "2026-03-20 I visited York on yesterday days ago.",
            "I would have visited York on 2024-03-10.",
        ] {
            let r = probe(&[n], "When did I first visit York?", 1024);
            assert!(r.is_none_or(|a| a.1 == 0), "{n}");
        }
    }

    #[test]
    fn unrelated_older_uncertainty_never_hides_a_later_fresh_state() {
        let notes = ["2026-03-04 since 2026-03-01, my lab code is unknown.", NEXT];
        assert_eq!(
            ask(&notes, "What was my lab code on 2026-03-08?"),
            "Sand [#1]"
        );
        assert_eq!(
            ask(
                &[
                    BASE,
                    "2026-03-07 correction for 2026-03-01: my  lab code is Elm instead of Ash."
                ],
                Q
            ),
            "Elm [#0] [#1]"
        );
        assert_eq!(
            ask(&[BASE], "What was my lab code on 2026-02-29?"),
            UNKNOWN_EN
        );
    }
    #[test]
    fn a_matching_unresolved_occurrence_does_not_leave_one_plausible_date() {
        for n in [
            "I visited York.",
            "I visited York yesterday.",
            "I visited York on 2025-02-29.",
            "2026-05-01 I visited York -3 days ago.",
            "Correction: I visited York on 2026-03-12.",
        ] {
            assert_eq!(
                ask(
                    &["I visited York on 2026-03-09.", n],
                    "When did I first visit York?"
                ),
                UNKNOWN_EN,
                "{n}"
            );
        }
        assert_eq!(
            ask(
                &[
                    "I visited York on 2026-03-09.",
                    "I visited York on 2026-03-09."
                ],
                "How many days elapsed between the first and last time I visited York?"
            ),
            UNKNOWN_EN
        );
    }

    #[test]
    fn only_dated_legacy_proof_survives_without_a_tracked_subject() {
        let prior = "Ash [my lab code = Ash (2026-02-01)]";
        let mut x = Index::default();
        assert_eq!(answer(&x, Q, 1024, false, true, prior), None);
        for other in [
            "Ash [#0]",
            "Ash [my lab code = Ash (2027-01-02)]",
            "Ash [your lab code = Ash (2026-02-01)]",
        ] {
            assert_eq!(
                answer(&x, Q, 1024, false, true, other).unwrap().0,
                UNKNOWN_EN
            );
        }
        for row in [NEXT, "2026-03-04 Withdrawal for 2026-03-02: my lab code."] {
            x.restore(frame(row, "OK", false)).unwrap();
            assert_eq!(
                answer(&x, Q, 1024, false, true, prior).unwrap().0,
                UNKNOWN_EN
            );
        }
    }

    #[test]
    fn prose_preserves_correction_cutoffs_and_requires_an_exact_old_value() {
        let start = "2024-01-03 On 2024-01-02, I set up my shop in Boston.";
        let change =
            "2024-01-08 I was mistaken, my shop has been in Salem, not Boston, since 2024-01-02.";
        let q = "Which city was my shop located in on 2024-01-06?";
        assert_eq!(ask(&[change, start], q), "Salem [#1] [#0]");
        assert_eq!(
            ask(
                &[start, change],
                "Where was my shop on 2024-01-06 as known on 2024-01-07?"
            ),
            "Boston [#0]"
        );
        assert_eq!(
            ask(&[start, &change.replace("Boston", "Chicago")], q),
            UNKNOWN_EN
        );
        assert_eq!(
            ask(&[start, &change.replace("2024-01-08", "2024-01-03")], q),
            UNKNOWN_EN
        );
        assert_eq!(
            ask(
                &[
                    start,
                    "2024-01-05 I need to correct the location of my shop."
                ],
                q
            ),
            UNKNOWN_EN
        );
        assert_eq!(
            ask(&[start, "2024-01-05 I was wrong about my workshop."], q),
            "Boston [#0]"
        );
        let fr=["2025-03-03 Le 02/03/2025, j’ai installé mon bureau à Nancy.",
            "2025-03-07 Erreur de ma part, depuis le 02/03/2025, mon bureau se trouve à Metz, et non à Nancy."];
        assert_eq!(
            ask(
                &fr,
                "Dans quelle ville se trouvait mon bureau le 05/03/2025 ?"
            ),
            "Metz [#0] [#1]"
        );
        assert_eq!(
            ask(
                &fr,
                "Où se situait mon bureau le 05/03/2025 d’après le journal du 05/03/2025 ?"
            ),
            "Nancy [#0]"
        );
    }
    #[test]
    fn visit_nouns_do_not_relax_event_evidence() {
        let t = [
            "I visited Genoa on 2025-03-08.",
            "I visited Genoa on 2025-03-07.",
        ];
        assert_eq!(
            ask(&t, "What date was my most recent visit to Genoa?"),
            "2025-03-08 [#0]"
        );
        assert_eq!(
            ask(&t, "When was my first visit to Genoa?"),
            "2025-03-07 [#1]"
        );
        let t = [
            "J’ai visité Lille le 02/05/2026.",
            "J’ai visité Lille le 03/05/2026.",
        ];
        assert_eq!(
            ask(&t, "À quelle date remonte ma dernière visite à Lille ?"),
            "2026-05-03 [#1]"
        );
        assert_eq!(ask(&t, "Quand ai-je visité Lille ?"), "Je ne sais pas.");
    }
}

#[cfg(test)]
#[path = "revision22_tests.rs"]
mod revision_tests;

//! Associate independent user observations across the surviving journal.
//! Match both event descriptions before using chronology. Dates on their own,
//! retrieval order and model replies are never evidence.
use super::*;

#[path = "dates21.rs"]
mod dates;
#[path = "lex21.rs"]
mod lex;
#[path = "revision22.rs"]
mod revision;
use lex::Key;
#[path = "duration26.rs"]
mod measured;
#[path = "status26.rs"]
mod status;

/// A separate path selected only by an authenticated A26 reader profile.
pub(crate) fn chronology(
    x: &Index,
    q: &str,
    cap: usize,
    tutor: &sml_tutor::ccos::chronology::Chronology,
    prior: &str,
) -> Option<String> {
    if q.len() > 512 || q.contains(['[', ']', '@']) || x.question_day.is_some() {
        return None;
    }
    let s = folded(q.trim().trim_end_matches('?'));
    let fr = s.starts_with("à quelle ") || language(&s);
    if let Some(answer) = measured::shared_object(x, &s, cap, tutor, fr) {
        return Some(answer);
    }
    if let Some(answer) = status::latest(x, &s, cap, fr) {
        return Some(answer);
    }
    if abstain(prior) {
        return measured::reported(x, &s, cap);
    }
    None
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pick {
    Unique,
    First,
    Last,
}
#[derive(Clone, Copy)]
enum Op {
    Date(Pick),
    Since(Pick),
    Between,
    After,
    Before,
    Choice(bool),
}
struct Request<'a> {
    op: Op,
    left: &'a str,
    right: &'a str,
    unit: &'a str,
    verb: &'a str,
}
fn request(q: &str) -> Option<Request<'_>> {
    let single = |op, left, unit| {
        Some(Request {
            op,
            left,
            right: "",
            unit,
            verb: "",
        })
    };
    let pair = |op, left, right, unit, verb| {
        Some(Request {
            op,
            left,
            right,
            unit,
            verb,
        })
    };
    if let Some(rest) = strip_any(
        q,
        &[
            "when did i ",
            "on what date did i ",
            "quand ai-je ",
            "à quelle date ai-je ",
            "à quelle date suis-je ",
            "when was my ",
        ],
    ) {
        let (pick, name) = if let Some(v) = rest
            .strip_prefix("first ")
            .or_else(|| rest.strip_suffix(" for the first time"))
            .or_else(|| rest.strip_suffix(" pour la première fois"))
        {
            (Pick::First, v)
        } else if let Some(v) = rest
            .strip_prefix("last ")
            .or_else(|| rest.strip_prefix("most recent "))
            .or_else(|| rest.strip_suffix(" for the last time"))
            .or_else(|| rest.strip_suffix(" pour la dernière fois"))
        {
            (Pick::Last, v)
        } else {
            (Pick::Unique, rest)
        };
        return single(Op::Date(pick), name, "");
    }
    if let Some(label) = q
        .strip_prefix("ma ")
        .and_then(|s| s.strip_suffix(" remonte à quand"))
    {
        let pick = if label.contains("dernière ") {
            Pick::Last
        } else if label.contains("première ") {
            Pick::First
        } else {
            Pick::Unique
        };
        return single(Op::Date(pick), label.trim_start_matches("toute "), "");
    }
    if q.starts_with("which ")
        || q.starts_with("what ")
        || q.starts_with("quel ")
        || q.starts_with("quelle ")
        || q.starts_with("qu’est")
        || q.starts_with("qu'est")
    {
        let delim = [
            " first",
            " earlier",
            " last",
            " later",
            " en premier",
            " en dernier",
            " d'abord",
        ]
        .into_iter()
        .filter_map(|s| q.split_once(s).map(|p| (s, p)))
        .min_by_key(|(_, p)| p.0.len());
        if let Some((keyword, (context, names))) = delim {
            let recent = matches!(keyword, " last" | " later" | " en dernier");
            let names = names.trim_start_matches([',', ' ', ':']);
            let (left, right) = names
                .split_once(" or ")
                .or_else(|| names.split_once(" ou "))?;
            let verb = context
                .split_once(" did i ")
                .or_else(|| context.split_once(" were "))
                .or_else(|| context.split_once(" was "))
                .map_or("", |(_, v)| v.trim());
            let verb = if matches!(verb, "held" | "it" | "there" | "earlier") {
                ""
            } else {
                verb
            };
            if left.is_empty() || right.is_empty() || verb.contains(' ') {
                return None;
            }
            return pair(Op::Choice(recent), left, right, "", verb);
        }
    }
    let rest = strip_any(q, &["how many ", "combien de ", "how long in "])?;
    let (unit, s) = rest.split_once(' ')?;
    if !matches!(
        unit,
        "days" | "weeks" | "months" | "jours" | "semaines" | "mois"
    ) {
        return None;
    }
    if let Some(key) = strip_any(
        s,
        &[
            "ago did i ",
            "have passed since i ",
            "has it been since i ",
            "have elapsed since i ",
            "se sont écoulés depuis que j'ai ",
            "se sont écoulées depuis que j'ai ",
            "depuis que j'ai ",
        ],
    ) {
        if let Some(v) = key.strip_prefix("last ") {
            return single(Op::Since(Pick::Last), v, unit);
        }
        return single(Op::Since(Pick::Unique), key, unit);
    }
    if let Some((a, b)) = s
        .split_once(" between ")
        .or_else(|| s.strip_prefix("between ").map(|v| ("", v)))
        .or_else(|| s.split_once(" entre "))
        .or_else(|| s.strip_prefix("entre ").map(|v| ("", v)))
        .or_else(|| s.strip_prefix("séparent ").map(|v| ("", v)))
    {
        if !matches!(
            a,
            "" | "passed"
                | "had passed"
                | "elapsed"
                | "were there"
                | "are there"
                | "did it take"
                | "se sont écoulés"
                | "se sont écoulées"
        ) {
            return None;
        }
        if b.starts_with("the first and last ") || b.starts_with("la première et la dernière ") {
            return None;
        }
        let (left, right) = b.split_once(" and ").or_else(|| b.split_once(" et "))?;
        return pair(Op::Between, left, right, unit, "");
    }
    if let Some(part) = s.strip_prefix("après avoir ") {
        let (a, b) = part.split_once(" ai-je ")?;
        if a.is_empty() || b.is_empty() || b.contains(" ai-je ") {
            return None;
        }
        return pair(Op::After, a, b, unit, "");
    }
    for (prefix, op) in [("after ", Op::After), ("before ", Op::Before)] {
        if let Some(part) = s.strip_prefix(prefix) {
            let (a, b) = part.split_once(" did ")?;
            return pair(op, a, b, unit, "");
        }
    }
    if let Some(part) = s.strip_prefix("had passed since ") {
        let (a, b) = part.split_once(" when ")?;
        return pair(Op::After, a, b, unit, "");
    }
    if let Some(part) = strip_any(
        s,
        &[
            "did it take me to ",
            "did it take for me to ",
            "did i wait to ",
        ],
    ) {
        let (b, a) = part.split_once(" after ")?;
        return pair(Op::After, a, b, unit, "");
    }
    None
}

// Separate the action and its own time adjunct from a coordinated or
// relative clause. Preserve the original spelling, including name boundaries.
// Never inherit the other clause's subject or date. Keep corrections intact.
fn clauses(mut phrase: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    if phrase.trim_end().ends_with('?') {
        return parts;
    }
    while !phrase.is_empty() {
        let boundary = [
            " and ",
            " et ",
            " while ",
            " then ",
            " puis ",
            " where ",
            " that ",
            " qui ",
            " que ",
            " qu’",
            " qu'",
            " dont ",
            " auquel ",
            " laquelle ",
            " où ",
            " which ",
            " quand ",
            " lorsque ",
            " when ",
            " parce que ",
            " because ",
        ]
        .iter()
        .filter_map(|s| phrase.find(s).map(|pos| (pos, s.len())))
        .min();
        let Some((pos, len)) = boundary else {
            parts.push(phrase);
            break;
        };
        let left = phrase[..pos].trim_end_matches([',', ' ']);
        let right = &phrase[pos + len..];
        // A trailing denial must not be separated from an asserted event.
        if strip_any(
            &folded(right),
            &[
                "not ",
                "never ",
                "non ",
                "pas ",
                "did not ",
                "didn't ",
                "i didn't ",
                "i did not ",
                "je n'ai pas ",
            ],
        )
        .is_some()
        {
            parts.push(phrase);
            break;
        }
        parts.push(left);
        phrase = right;
    }
    parts
}

struct Mention<'a> {
    date: i64,
    old: Option<i64>,
    note: Note<'a>,
}
#[derive(Default)]
struct Series<'a> {
    hits: Vec<Mention<'a>>,
    blocked: bool,
}
struct Chosen<'a> {
    date: i64,
    sources: Vec<Note<'a>>,
}

impl<'a> Series<'a> {
    fn collect(x: &'a Index, key: &Key, at: Option<i64>, mode: Mode) -> Self {
        let mut out = Self::default();
        // One bounded scan per key, only if a topic lacks an explicit verb.
        let conflict = std::cell::OnceCell::new();
        let competing = || *conflict.get_or_init(|| revision::competing_since(x, key));
        for (i, (&id, p)) in x.docs.iter().filter(|(_, p)| p.first).enumerate() {
            if i >= MAX_MATCHES {
                out.blocked = true;
                break;
            }
            let Some(n) = note(id, p) else { continue };
            if at.zip(n.recorded).is_some_and(|(limit, d)| d > limit) {
                continue;
            }
            // Limit the new route to time-stamped personal histories.
            let Some(anchor) = n.recorded else { continue };
            let split = x.docs.get(&(id + 1)).is_some_and(|p| !p.first);
            if mode.indirect()
                && p.terms.iter().any(|t| {
                    matches!(
                        t.as_str(),
                        "correction"
                            | "rectification"
                            | "date"
                            | "passage"
                            | "visite"
                            | "visit"
                            | "livré"
                            | "livrée"
                            | "stopped"
                            | "passed"
                    )
                })
            {
                match revision::read(key, n, anchor, split, competing) {
                    revision::Read::Other => {}
                    revision::Read::Conflict => {
                        out.blocked = true;
                        continue;
                    }
                    revision::Read::Hit(m) => {
                        out.hits.push(m);
                        continue;
                    }
                }
            }
            if !key.candidate(p) {
                continue;
            }
            let intro = folded(n.text);
            let revised = strip_any(
                &intro,
                &[
                    "correction:",
                    "correction :",
                    "rectification :",
                    "rectification:",
                    "i was wrong.",
                    "i made a mistake.",
                    "i was mistaken.",
                    "i need to correct myself.",
                    "je m'étais trompé.",
                    "je m'étais trompée.",
                    "j'ai fait une erreur.",
                    "je me suis trompé.",
                    "je me suis trompée.",
                ],
            )
            .is_some();
            for phrase in n.text.split_inclusive(['.', '!', '?', ';']).flat_map(|t| {
                if revised || (split && !t.ends_with(['.', '!', '?', ';'])) {
                    vec![t]
                } else {
                    clauses(t)
                }
            }) {
                let s = phrase.trim();
                // "et non le" separates dates in a correction, not two actions.
                let event = if revised {
                    s.split_once(", et non le ").map_or(s, |(claim, _)| claim)
                } else {
                    s
                };
                if s.is_empty() || s.ends_with('?') || !key.matches(event) {
                    continue;
                }
                if split && n.text.ends_with(s) && !s.ends_with(['.', '!', ';']) {
                    out.blocked = true;
                    continue;
                }
                let s = s.trim_end_matches(['.', '!', ';']);
                let low = folded(s);
                let text = strip_any(
                    &low,
                    &[
                        "correction: ",
                        "correction : ",
                        "rectification : ",
                        "rectification: ",
                    ],
                )
                .unwrap_or(&low);
                let pair = text
                    .split_once(" instead of ")
                    .or_else(|| text.split_once(" au lieu de "))
                    .or_else(|| text.split_once(", not "))
                    .or_else(|| text.split_once(", et non le "))
                    .or_else(|| text.split_once(", pas le "));
                let (claim, old) = match (revised, pair) {
                    (true, Some((a, b))) if mode != Mode::A21Link => {
                        if unsafe_claim(b) || b.split_whitespace().count() > 4 {
                            out.blocked = true;
                            continue;
                        }
                        let Some(d) = dates::date(b, Some(anchor)) else {
                            out.blocked = true;
                            continue;
                        };
                        (a, Some(d))
                    }
                    (false, None) => (text, None),
                    _ => {
                        out.blocked = true;
                        continue;
                    }
                };
                // A reminiscence about the same object need not describe
                // another occurrence. Only a dated conflict, a retraction or
                // an unresolved correction can invalidate a dated mention.
                let Some(d) = dates::date(claim, Some(anchor)) else {
                    if revised || has_time_marker(claim) || disowns(claim) {
                        out.blocked = true;
                    }
                    continue;
                };
                if unsafe_claim(claim) {
                    out.blocked = true;
                    continue;
                }
                if at.is_some_and(|limit| d > limit) {
                    continue;
                }
                out.hits.push(Mention {
                    date: d,
                    old,
                    note: n,
                });
            }
        }
        out
    }

    fn choose(mut self, pick: Pick) -> Option<Chosen<'a>> {
        if self.blocked {
            return None;
        }
        self.hits.sort_by_key(|m| (m.note.recorded, m.note.id));
        let mut dates: BTreeMap<i64, Vec<Note<'a>>> = BTreeMap::new();
        let mut last_revision = None;
        let mut retired = BTreeSet::new();
        let mut last_seen = None;
        for m in self.hits {
            let when = m.note.recorded?;
            if last_revision == Some(when) || retired.contains(&m.date) {
                return None;
            }
            if let Some(old) = m.old {
                if old == m.date
                    || last_seen == Some(when)
                    || dates.len() != 1
                    || dates.contains_key(&m.date)
                {
                    return None;
                }
                let mut chain = dates.remove(&old)?;
                retired.insert(old);
                chain.push(m.note);
                dates.insert(m.date, chain);
                last_revision = Some(when);
            } else {
                dates.entry(m.date).or_insert_with(|| vec![m.note]);
            }
            last_seen = Some(when);
        }
        if pick == Pick::Unique && dates.len() != 1 {
            return None;
        }
        let (date, sources) = if pick == Pick::Last {
            dates.pop_last()?
        } else {
            dates.pop_first()?
        };
        Some(Chosen { date, sources })
    }
}

fn has_time_marker(s: &str) -> bool {
    words(s).any(|w| {
        matches!(
            w.as_str(),
            "yesterday"
                | "today"
                | "ago"
                | "hier"
                | "demain"
                | "last"
                | "dernier"
                | "tomorrow"
                | "aujourd"
                | "recently"
                | "récemment"
        ) || (w.len() == 4 && w.bytes().all(|c| c.is_ascii_digit()))
            || reason16::month(&w).is_some()
    })
}

fn disowns(s: &str) -> bool {
    words(s).any(|w| {
        matches!(
            w.as_str(),
            "no" | "not"
                | "t"
                | "never"
                | "cancelled"
                | "canceled"
                | "incorrect"
                | "incorrectly"
                | "wrong"
                | "correction"
                | "retract"
                | "mistaken"
                | "mistake"
                | "pas"
                | "jamais"
                | "faux"
                | "erreur"
                | "rectification"
                | "corrige"
                | "annulé"
                | "annulée"
                | "retire"
        )
    })
}

fn unsafe_claim(s: &str) -> bool {
    let bad = concat!(
        "might would should could maybe uncertain possibly until ",
        "plan planned planning ",
        "hope hoping if tomorrow don haven will scheduled wanted want ",
        "reportedly allegedly probably unsure guess suppose think ",
        "peut pourrais pourrait prévu demain si pense probablement"
    );
    disowns(s)
        || s.contains(['[', ']', '?', '"', '“', '”'])
        || s.replace("the day before yesterday", "")
            .contains(" before ")
        || s.contains(" after ")
        || s.contains("going to ")
        || s.contains("used to ")
        || words(s).any(|t| bad.split_whitespace().any(|b| b == t))
}

pub(super) fn answer(
    x: &Index,
    q: &str,
    at: Option<i64>,
    cap: usize,
    fr: bool,
    mode: Mode,
) -> Option<Reply20> {
    let expanded = if mode.indirect() {
        revision::expand(q)
    } else {
        None
    };
    let query = request(expanded.as_deref().unwrap_or(q))?;
    let left_raw = format!("{} {}", query.verb, query.left);
    let left = Key::new(&left_raw).or_else(|| {
        // French nominal coordination shares the trailing complement.
        let (prefix, object) = query.right.split_once(" du ")?;
        if !matches!(query.op, Op::Between)
            || !matches!(
                (query.left, prefix),
                ("l'ouverture", "la fermeture") | ("le début", "la fin")
            )
        {
            return None;
        }
        Key::new(&format!("{} du {}", query.left, object))
    })?;
    let a = Series::collect(x, &left, at, mode);
    let refuse = || (missing_text(fr).to_owned(), 0);
    if let Op::Date(pick) | Op::Since(pick) = query.op {
        if at.is_none() && matches!(query.op, Op::Date(_)) && !a.blocked && a.hits.is_empty() {
            return None;
        }
        let Some(a) = a.choose(pick) else {
            return Some(refuse());
        };
        let val = if matches!(query.op, Op::Date(_)) {
            reason16::iso(a.date)
        } else {
            at.and_then(|clock| reason16::elapsed(a.date, clock, query.unit, fr))
        };
        return Some(
            val.and_then(|v| result(&v, &a.sources, cap))
                .unwrap_or_else(refuse),
        );
    }
    let right = Key::new(&format!("{} {}", query.verb, query.right))?;
    // Two bare landmarks do not identify actions. Preserve the existing
    // location-based interval reader unless an explicit cutoff is in force.
    if matches!(query.op, Op::Between) && left.content.len() == 1 && right.content.len() == 1 {
        return at.map(|_| refuse());
    }
    if left.content == right.content {
        return None;
    }
    let b = Series::collect(x, &right, at, mode);
    if at.is_none() && !a.blocked && a.hits.is_empty() && !b.blocked && b.hits.is_empty() {
        return None;
    }
    let (Some(mut u), Some(v)) = (a.choose(Pick::Unique), b.choose(Pick::Unique)) else {
        return Some(refuse());
    };
    if u.sources
        .iter()
        .any(|a| v.sources.iter().any(|b| a.id == b.id))
        || (matches!(query.op, Op::After) && u.date >= v.date)
        || (matches!(query.op, Op::Before) && u.date <= v.date)
    {
        return Some(refuse());
    }
    u.sources.extend(v.sources);
    let answer = if let Op::Choice(recent) = query.op {
        if u.date == v.date {
            return Some(refuse());
        }
        let name = if (u.date > v.date) == recent {
            query.left
        } else {
            query.right
        };
        Some(name.trim().to_owned())
    } else {
        reason16::elapsed(u.date, v.date, query.unit, fr)
    };
    Some(
        answer
            .and_then(|v| result(&v, &u.sources, cap))
            .unwrap_or_else(refuse),
    )
}

pub(super) fn absolute(s: &str) -> Option<i64> {
    let w = s
        .split_whitespace()
        .map(|t| t.trim_end_matches(','))
        .collect::<Vec<_>>();
    if w.len() != 3
        || w[2].len() != 4
        || !w[2].bytes().all(|c| c.is_ascii_digit())
        || !w[..2]
            .iter()
            .any(|t| reason16::month(&t.to_lowercase()).is_some())
    {
        return None;
    }
    dates::date(s, None)
}

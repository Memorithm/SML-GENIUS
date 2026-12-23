//! Match complete personal event descriptions and order their distinct
//! occurrence dates. Position in the conversation is not a time coordinate.
use super::*;

#[derive(Clone, Copy)]
enum Pick {
    Unique,
    First,
    Last,
}
struct Series<'a>(BTreeMap<i64, Note<'a>>);

impl<'a> Series<'a> {
    fn pick(&self, which: Pick) -> Option<(i64, Note<'a>)> {
        let (d, n) = match which {
            Pick::Unique if self.0.len() != 1 => return None,
            Pick::Last => self.0.last_key_value()?,
            _ => self.0.first_key_value()?,
        };
        Some((*d, *n))
    }
}

fn occurrence(s: &str, recorded: Option<i64>) -> Option<i64> {
    let s = s.trim();
    let date = if let Some(t) = calendar(s) {
        t
    } else {
        let w = s.split_whitespace().collect::<Vec<_>>();
        let relative = match w.as_slice() {
            ["yesterday" | "today" | "hier" | "aujourd'hui"] => true,
            [n, "day" | "days" | "week" | "weeks", "ago"]
            | ["il", "y", "a", n, "jour" | "jours" | "semaine" | "semaines"] => {
                reason16::number(n).is_some()
            }
            _ => false,
        };
        let named = w.len() == 3
            && w[2].len() == 4
            && w[2].bytes().all(|c| c.is_ascii_digit())
            && (reason16::month(w[0]).is_some() || reason16::month(w[1]).is_some());
        if !(relative || named)
            || !s
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '\'' | ','))
            || (relative && s.contains(','))
        {
            return None;
        }
        reason16::event(s, recorded)?
    };
    (recorded.is_none_or(|t| date <= t)).then_some(date)
}

fn candidates(s: &str, fr: bool) -> Option<Vec<String>> {
    if s.len() > 150 || s.contains([',', ';', '?', '!', '.', ':']) || learn::unsafe_line(s) {
        return None;
    }
    let (verb, object) = s.split_once(' ')?;
    if !verb.chars().all(char::is_alphabetic)
        || !object.chars().any(char::is_alphabetic)
        || words(object).any(|w| {
            matches!(
                w.as_str(),
                "or" | "ou" | "and" | "et" | "yesterday" | "hier" | "today" | "ago"
            )
        })
    {
        return None;
    }
    let mut keys = vec![s.to_owned()];
    if !fr && !verb.ends_with("ed") {
        let ending = if verb.ends_with('e') { "d" } else { "ed" };
        keys.push(format!("{verb}{ending} {object}"));
    }
    Some(keys)
}

// Only the user can supply a first-person event. Match a complete predicate
// adjacent to one calendar expression. A second date of the same event is
// another occurrence, never an implicit correction.
fn collect<'a>(x: &'a Index, label: &str, fr: bool) -> Option<Series<'a>> {
    let labels = candidates(label, fr)?;
    let index = words(label)
        .skip(1)
        .filter_map(|t| x.lists.get(&t))
        .min_by_key(|s| s.len())?;
    if index.len() > MAX_MATCHES {
        return None;
    }
    let mut entries = BTreeMap::new();
    let blocked = || Some(Series(BTreeMap::new()));
    for &id in index.keys() {
        let Some(n) = note(id, &x.docs[&id]) else {
            continue;
        };
        let text = folded(n.text);
        let correction = strip_any(
            &text,
            &[
                "correction: ",
                "correction : ",
                "rectification : ",
                "rectification: ",
            ],
        );
        let text = correction.unwrap_or(&text);
        let body = if fr {
            text.strip_prefix("j'ai ")
        } else {
            text.strip_prefix("i ")
        };
        let Some(body) = body else {
            continue;
        };
        if labels.iter().any(|k| body == k) {
            return blocked();
        }
        let Some(rest) = labels
            .iter()
            .find_map(|k| body.strip_prefix(k)?.strip_prefix(' '))
        else {
            continue;
        };
        let marked = strip_any(rest, &["on ", "le "]);
        let date = marked.unwrap_or(rest);
        let explicit = marked.is_some()
            || date.ends_with(" ago")
            || date.starts_with("il y a ")
            || matches!(date, "yesterday" | "today" | "hier" | "aujourd'hui")
            || calendar(date).is_some();
        if !explicit {
            continue;
        }
        if correction.is_some()
            || learn::unsafe_line(n.text)
            || x.docs.get(&(id + 1)).is_some_and(|p| !p.first)
        {
            return blocked();
        }
        let Some(d) = occurrence(date, n.recorded) else {
            return blocked();
        };
        entries.entry(d).or_insert(n);
    }
    (!entries.is_empty()).then_some(Series(entries))
}

pub(super) fn read(x: &Index, q: &str, cap: usize, fr: bool) -> Option<Reply20> {
    let missing = || (missing_text(fr).to_owned(), 0);
    let nominal = [
        ("when was my first visit to ", Pick::First),
        ("when was my last visit to ", Pick::Last),
        ("when was my most recent visit to ", Pick::Last),
        ("what date was my first visit to ", Pick::First),
        ("what date was my most recent visit to ", Pick::Last),
        ("on what date did i last visit ", Pick::Last),
        ("on what date did i first visit ", Pick::First),
        ("à quelle date remonte ma dernière visite à ", Pick::Last),
        ("à quelle date remonte ma première visite à ", Pick::First),
        ("quand a eu lieu ma première visite à ", Pick::First),
        ("quand a eu lieu ma dernière visite à ", Pick::Last),
        (
            "à quelle date ai-je visité pour la dernière fois ",
            Pick::Last,
        ),
    ]
    .into_iter()
    .find_map(|(prefix, pick)| q.strip_prefix(prefix).map(|name| (name, pick)));
    if let Some((name, pick)) = nominal {
        let verb = if fr { "visité" } else { "visited" };
        let entries = collect(x, &format!("{verb} {name}"), fr)?;
        return Some(
            entries
                .pick(pick)
                .and_then(|(d, n)| result(&reason16::iso(d)?, &[n], cap))
                .unwrap_or_else(missing),
        );
    }

    if let Some(s) = strip_any(q, &["when did i ", "quand ai-je "]) {
        let (label, pick) = if let Some(v) = s
            .strip_prefix("first ")
            .or_else(|| s.strip_suffix(" pour la première fois"))
        {
            (v, Pick::First)
        } else if let Some(v) = s
            .strip_prefix("last ")
            .or_else(|| s.strip_suffix(" pour la dernière fois"))
        {
            (v, Pick::Last)
        } else {
            (s, Pick::Unique)
        };
        let observations = collect(x, label, fr)?;
        return Some(
            observations
                .pick(pick)
                .and_then(|(d, n)| result(&reason16::iso(d)?, &[n], cap))
                .unwrap_or_else(missing),
        );
    }
    let rest = strip_any(
        q,
        &[
            "how many days ",
            "how many weeks ",
            "how many months ",
            "combien de jours ",
            "combien de semaines ",
            "combien de mois ",
        ],
    )?;
    let rest = strip_any(
        rest,
        &[
            "elapsed ",
            "passed ",
            "sont passés ",
            "se sont écoulés ",
            "se sont écoulées ",
        ],
    )
    .unwrap_or(rest);
    let units = q.split_whitespace().take(3).collect::<Vec<_>>().join(" ");
    let mut directed = false;
    let (a, b) = if let Some(s) = strip_any(
        rest,
        &[
            "between the first and last time i ",
            "entre la première et la dernière fois où j'ai ",
        ],
    ) {
        let Some(dates) = collect(x, s, fr) else {
            return Some(missing());
        };
        (dates.pick(Pick::First), dates.pick(Pick::Last))
    } else {
        let (left, right) = if let Some(s) = rest.strip_prefix("after i ") {
            directed = true;
            s.split_once(" did i ")?
        } else if let Some(s) = rest.strip_prefix("between when i ") {
            s.split_once(" and when i ")?
        } else {
            rest.strip_prefix("entre le jour où j'ai ")?
                .split_once(" et le jour où j'ai ")?
        };
        (
            collect(x, left, fr)?.pick(Pick::Unique),
            collect(x, right, fr)?.pick(Pick::Unique),
        )
    };
    let (Some((d1, n1)), Some((d2, n2))) = (a, b) else {
        return Some(missing());
    };
    if n1.id == n2.id || (directed && d2 <= d1) {
        return Some(missing());
    }
    Some(
        reason16::elapsed(d1, d2, &units, fr)
            .and_then(|v| result(&v, &[n1, n2], cap))
            .unwrap_or_else(missing),
    )
}

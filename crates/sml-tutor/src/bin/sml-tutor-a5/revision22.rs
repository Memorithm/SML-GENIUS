//! Resolve a change only inside a single user's dated message. A pronoun
//! needs a named topic. The previous value is independently checked by
//! Series::choose, including the chronological order of all corrections.
use super::*;

pub(super) enum Read<'a> {
    Other,
    Conflict,
    Hit(Mention<'a>),
}

fn old_day(s: &str, new: i64, anchor: i64) -> Option<i64> {
    let v = strip_any(s, &["le ", "the "]).unwrap_or(s);
    // A bare ordinal contrasts two days in the *same* month.
    let day = match v {
        "premier" | "1er" | "first" => 1,
        _ if v.len() <= 2 && v.bytes().all(|b| b.is_ascii_digit()) => v.parse::<usize>().ok()?,
        _ => return date_only(v, anchor),
    };
    let iso = reason16::iso(new)?;
    calendar(&format!("{}-{day:02}", iso.get(..7)?))
}

fn date_only(s: &str, anchor: i64) -> Option<i64> {
    let s = s.trim();
    let t = s.split_whitespace().collect::<Vec<_>>();
    match t.as_slice() {
        ["yesterday" | "today" | "hier" | "avant-hier" | "aujourd'hui"] => {}
        [v] => {
            calendar(v)?;
        }
        [a, b] | [a, b, _] if reason16::month(a).is_some() || reason16::month(b).is_some() => {
            if let Some(y) = t.get(2) {
                if y.len() != 4 || !y.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
            }
        }
        _ => return None,
    }
    dates::date(s, Some(anchor))
}

// No inherited month for an explicit full date. In the offset form the
// difference itself supplies a testable previous date, even across a year.
fn revision(s: &str, anchor: i64) -> Option<(i64, i64)> {
    for sep in [
        " instead of ",
        " au lieu du ",
        " au lieu de ",
        ", not ",
        ", et non ",
        " et non ",
        ", pas ",
    ] {
        if let Some((new, old)) = s.split_once(sep) {
            let d = date_only(new, anchor)?;
            return Some((d, old_day(old, d, anchor)?));
        }
    }
    let (new, delta) = s.rsplit_once(", ")?;
    let d = date_only(new, anchor)?;
    let (qty, direction) = [
        (" later than i wrote", 1),
        (" earlier than i wrote", -1),
        (" later than i said", 1),
        (" earlier than i said", -1),
        (" plus tard que je ne l'ai écrit", 1),
        (" plus tôt que je ne l'ai écrit", -1),
        (" plus tard que ce que j'ai dit", 1),
        (" plus tôt que ce que j'ai dit", -1),
    ]
    .into_iter()
    .find_map(|(end, sign)| delta.strip_suffix(end).map(|p| (p, sign)))?;
    let (number, u) = qty.split_once(' ')?;
    let n = reason16::number(number)?;
    if !(1..=366).contains(&n) || number.starts_with(['-', '+']) {
        return None;
    }
    let days = match u {
        "day" | "jour" if n == 1 => 1,
        "days" | "jours" if n > 1 => n,
        "week" | "semaine" if n == 1 => 7,
        "weeks" | "semaines" if n > 1 => n.checked_mul(7)?,
        _ => return None,
    };
    Some((d, d.checked_sub(days * direction)?))
}

fn claim(s: &str) -> Option<(Option<&str>, &str)> {
    if let Some(date) = strip_any(
        s,
        &[
            "c'était le ",
            "c'est le ",
            "it was on ",
            "it was ",
            "the date was ",
            "la date était le ",
        ],
    ) {
        return Some((None, date));
    }
    let (verb, rest) = if let Some(part) = s.strip_prefix("i ") {
        part.split_once(" it on ")?
    } else {
        strip_any(s, &["je l'ai ", "je l'avais "])?.split_once(" le ")?
    };
    let verb = match verb {
        "signée" => "signé",
        "envoyée" => "envoyé",
        "achetée" => "acheté",
        "vendue" => "vendu",
        "réservée" => "réservé",
        v => v,
    };
    let v = lex::term(verb);
    lex::action(v).then_some((Some(v), rest))
}

// For "it was" the topic supplies an object but no verb. A competing
// action on that object invalidates the anaphora, even on a different day.
pub(super) fn competing_since(x: &Index, key: &Key) -> Option<i64> {
    let mut first: Option<i64> = None;
    for (i, (&id, p)) in x.docs.iter().filter(|(_, p)| p.first).enumerate() {
        if i >= MAX_MATCHES {
            return Some(i64::MIN);
        }
        if !key.content[1..]
            .iter()
            .all(|w| p.terms.iter().any(|t| lex::term(t) == w))
        {
            continue;
        }
        let Some(n) = note(id, p) else { continue };
        let Some(d) = n.recorded else {
            continue;
        };
        for piece in n.text.split(['.', '!', ';', '?']) {
            if !words(piece).any(|w| matches!(w.as_str(), "je" | "j" | "i" | "my" | "mon" | "ma")) {
                continue;
            }
            let tokens = words(piece)
                .map(|s| lex::term(&s).to_string())
                .collect::<Vec<_>>();
            if key.content[1..].iter().all(|t| tokens.contains(t))
                && tokens.iter().any(|t| {
                    lex::action(t)
                        && !matches!(t.as_str(), "do" | "have")
                        && !key.content.contains(t)
                })
            {
                first = Some(first.map_or(d, |day| day.min(d)));
            }
        }
    }
    first
}

fn nominal<'a>(text: &str, key: &Key, note: Note<'a>, anchor: i64, split: bool) -> Read<'a> {
    let Some(rest) = strip_any(
        text,
        &[
            "mon dernier passage à ",
            "mon premier passage à ",
            "ma dernière visite à ",
            "ma première visite à ",
            "my last visit to ",
            "my first visit to ",
        ],
    ) else {
        return Read::Other;
    };
    let (object, date) = [
        " date d'",
        " date du ",
        " remonte au ",
        " était le ",
        " was on ",
        " was ",
    ]
    .into_iter()
    .find_map(|sep| rest.split_once(sep))
    .unwrap_or((rest, ""));
    let Some(k) = Key::new(object) else {
        return Read::Other;
    };
    if key.content[1..] != k.content {
        return Read::Other;
    }
    if split {
        return Read::Conflict;
    }
    match date_only(date, anchor) {
        Some(date) => Read::Hit(Mention {
            date,
            old: None,
            note,
        }),
        None => Read::Conflict,
    }
}

pub(super) fn read<'a>(
    key: &Key,
    note: Note<'a>,
    anchor: i64,
    split: bool,
    competing: impl FnOnce() -> Option<i64>,
) -> Read<'a> {
    let action = &key.content[0];
    if key.content.len() < 2 || !lex::action(action) {
        return Read::Other;
    }
    let t = folded(note.text);
    let observed = stated(&t, key, note, anchor, split);
    if !matches!(observed, Read::Other) {
        return observed;
    }
    if action == "visit" {
        let v = nominal(&t, key, note, anchor, split);
        if !matches!(v, Read::Other) {
            return v;
        }
    }
    if let Some(part) = strip_any(
        &t,
        &[
            "correction: ",
            "rectification : ",
            "correction. ",
            "rectification. ",
        ],
    ) {
        if claim(part).is_some_and(|(verb, _)| verb == Some(action.as_str())) {
            return Read::Conflict;
        }
    }
    let Some(rest) = strip_any(
        &t,
        &[
            "je reviens sur la date du ",
            "je reviens sur la date de ",
            "je reviens sur la date des ",
            "rectification concernant ",
            "correction concernant ",
            "petite correction concernant ",
            "correction au sujet de ",
            "rectification au sujet de ",
            "je retire la date du ",
            "je retire la date de ",
            "a small correction about ",
            "a correction about ",
            "correction about ",
            "correction regarding ",
            "a correction regarding ",
            "i was wrong about the date of ",
            "i retract the date of ",
        ],
    ) else {
        return Read::Other;
    };
    let (label, statement) = rest
        .split_once(". ")
        .or_else(|| rest.split_once(": "))
        .unwrap_or((rest, ""));
    let Some(k) = Key::new(label) else {
        return Read::Other;
    };
    if k.content != key.content[1..] && k.content != key.content {
        // A shorter topic cannot select one of several more specific objects.
        if k.content.len() < key.content.len() - 1
            && k.content.iter().all(|w| key.content[1..].contains(w))
        {
            return Read::Conflict;
        }
        return Read::Other;
    }
    if split || t.starts_with("je retire ") || t.starts_with("i retract ") {
        return Read::Conflict;
    }
    let Some((verb, date)) = claim(statement) else {
        return Read::Conflict;
    };
    if verb.is_some_and(|v| v != action) {
        return if k.content == key.content {
            Read::Conflict
        } else {
            Read::Other
        };
    }
    let Some((d, prior)) = revision(date, anchor) else {
        return Read::Conflict;
    };
    if verb.is_none() && k.content != key.content && competing().is_some_and(|day| day <= anchor) {
        return Read::Conflict;
    }
    Read::Hit(Mention {
        date: d,
        old: Some(prior),
        note,
    })
}

// Resolve the shared object of two nominal events. Keep unknown units and
// coordination outside these two forms on the existing path.
pub(super) fn expand(q: &str) -> Option<String> {
    if let Some(s) = q.strip_prefix("quand suis-je ") {
        return Some(format!("à quelle date suis-je {s}"));
    }
    if let Some(s) = q.strip_prefix("pour ") {
        let (obj, rest) = s.split_once(", ")?;
        let (unit, pair) =
            strip_any(rest, &["il s'est passé combien de ", "combien de "])?.split_once(" de ")?;
        let (a, b) = pair.split_once(" à ")?;
        if !single_action(a) || !single_action(b) {
            return None;
        }
        return Some(format!(
            "combien de {unit} entre {a} de {obj} et {b} de {obj}"
        ));
    }
    let (pair, question) = q.strip_prefix("entre ")?.split_once(", combien de ")?;
    let unit = question
        .strip_suffix(" se sont écoulés")
        .or_else(|| question.strip_suffix(" se sont écoulées"))?;
    let (a, b) = pair.split_once(" et ")?;
    let (verb, obj) = a.split_once(" de ")?;
    let verb2 = strip_any(b, &["sa ", "son "])?;
    if !single_action(verb) || !single_action(verb2) {
        return None;
    }
    Some(format!("combien de {unit} entre {a} et {verb2} de {obj}"))
}

fn single_action(label: &str) -> bool {
    let word = strip_any(label, &["la ", "le ", "ma ", "mon ", "l'"]).unwrap_or(label);
    lex::action(lex::term(word))
}

fn stated<'a>(text: &str, key: &Key, note: Note<'a>, anchor: i64, split: bool) -> Read<'a> {
    let role = key.content[0].as_str();
    let pair = match role {
        "visit" => strip_any(text, &["i stopped by ", "i passed through "])
            .and_then(|s| s.split_once(" on ").or_else(|| s.rsplit_once(' '))),
        "deliver" => [" m'a été livré le ", " m'a été livrée le "]
            .iter()
            .find_map(|p| text.split_once(p)),
        _ => None,
    };
    let Some((name, time)) = pair else {
        return Read::Other;
    };
    if Key::new(name).is_none_or(|k| k.content != key.content[1..]) {
        return Read::Other;
    }
    if split || unsafe_claim(name) {
        return Read::Conflict;
    }
    match date_only(time, anchor) {
        Some(date) => Read::Hit(Mention {
            date,
            old: None,
            note,
        }),
        None => Read::Conflict,
    }
}

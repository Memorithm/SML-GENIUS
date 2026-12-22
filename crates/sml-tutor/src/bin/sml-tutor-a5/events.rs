// Date arithmetic only on explicit event dates or offsets anchored to a message.
// The mere date of a conversation does not date the underlying event.
use super::*;
fn relative(s: &str) -> Option<i64> {
    let t = words(s).collect::<Vec<_>>();
    let mut anchors = BTreeSet::new();
    for (i, w) in t.iter().enumerate() {
        match w.as_str() {
            "yesterday" | "hier" => {
                anchors.insert(1);
            }
            "today" => {
                anchors.insert(0);
            }
            "days" | "day" | "weeks" | "week" | "jours" | "jour" | "semaines" | "semaine"
                if i > 0 =>
            {
                let pre = i >= 4 && t[i - 4..i - 1] == ["il", "y", "a"];
                let post = t.get(i + 1).is_some_and(|x| x == "ago");
                if !pre && !post {
                    continue;
                }
                let n = match t[i - 1].as_str() {
                    "a" | "one" | "un" | "une" => 1,
                    "two" | "deux" => 2,
                    "three" | "trois" => 3,
                    "four" | "quatre" => 4,
                    "five" | "cinq" => 5,
                    "six" => 6,
                    "seven" | "sept" => 7,
                    x => x.parse::<i64>().ok()?,
                };
                if !(0..=36500).contains(&n) {
                    return None;
                }
                anchors.insert(
                    n * if w.starts_with("week") || w.starts_with("semaine") {
                        7
                    } else {
                        1
                    },
                );
            }
            _ => {}
        }
    }
    if anchors.len() == 1 {
        anchors.pop_first()
    } else {
        None
    }
}
fn event_day(s: &str, anchor: Option<i64>) -> Option<i64> {
    if has(
        s,
        &[
            "not", "never", "pas", "jamais", "tomorrow", "demain", "would", "if", "si", "might",
            "planned", "maybe",
        ],
    ) {
        return None;
    }
    let mut dates = s
        .split_whitespace()
        .map(|t| t.trim_matches([',', '.', ':', '(', ')']))
        .filter_map(day);
    let absolute = dates.next();
    if dates.next().is_some() {
        return None;
    }
    let rel = relative(s);
    match (absolute, rel) {
        (Some(d), None) => Some(d),
        (None, Some(days)) => anchor?.checked_sub(days).filter(|d| *d > 0),
        _ => None,
    }
}
pub(super) fn focus(s: &str) -> BTreeSet<String> {
    words(s)
        .filter(|x| {
            x.len() >= 3
                && !matches!(
                    x.as_str(),
                    "the"
                        | "day"
                        | "that"
                        | "had"
                        | "days"
                        | "when"
                        | "did"
                        | "was"
                        | "and"
                        | "for"
                        | "ago"
                        | "have"
                        | "with"
                        | "from"
                        | "new"
                        | "jour"
                        | "les"
                        | "des"
                        | "une"
                        | "mon"
                        | "mes"
                        | "sur"
                        | "dans"
                        | "pour"
                        | "est"
                        | "été"
                        | "que"
                        | "avec"
                        | "par"
                        | "aux"
                        | "nous"
                        | "our"
                        | "before"
                        | "after"
                        | "out"
                        | "this"
                        | "first"
                        | "last"
                )
        })
        .map(|w| match w.as_str() {
            "réception" | "reçue" | "reçu" | "recevoir" => "reçu".into(),
            "installé" | "installée" | "installation" | "installer" => "installation".into(),
            "acheté" | "achat" | "acheter" => "achat".into(),
            "envoyé" | "envoi" | "envoyée" => "envoi".into(),
            "arrival" | "arrived" | "arrive" => "arrive".into(),
            "buy" | "bought" | "purchased" | "purchase" => "buy".into(),
            "receipt" | "receive" | "received" => "receive".into(),
            "install" | "installed" => "installation".into(),
            "order" | "ordered" => "order".into(),
            _ => w,
        })
        .collect()
}
fn find(x: &Index, ids: &[u64], label: &str) -> Option<(i64, String)> {
    let terms = focus(label);
    if terms.is_empty() {
        return None;
    }
    let mut docs = ids.iter().copied().collect::<BTreeSet<_>>();
    docs.extend(x.docs.keys().rev().take(64));
    for term in &terms {
        if let Some(matches) = x.lists.get(term) {
            docs.extend(matches.keys().rev().take(24))
        }
    }
    let mut dates = BTreeMap::new();
    for id in docs {
        let doc = &x.docs[&id].text;
        let (text, user) = body(doc);
        if user == Some(false) {
            continue;
        }
        let anchor = if user == Some(true) {
            doc.get(..10).and_then(|d| day(&d.replace('/', "-")))
        } else {
            None
        };
        for line in phrases(text) {
            let Some(d) = event_day(line, anchor) else {
                continue;
            };
            let bag = focus(line);
            if !terms.is_subset(&bag) {
                continue;
            }
            let date = if anchor.is_some() {
                format!("{} ", &doc[..10])
            } else {
                String::new()
            };
            dates
                .entry(d)
                .or_insert_with(|| format!("#{id} {date}{line}"));
            if dates.len() > 1 {
                return None;
            }
        }
    }
    dates.pop_first()
}
pub(super) fn interval(
    x: &Index,
    q: &str,
    ids: &[u64],
    cap: usize,
    fr: bool,
) -> Option<(String, usize)> {
    let lower = q.to_lowercase();
    let (sep, and) = if fr {
        (" entre ", " et ")
    } else {
        (" between ", " and ")
    };
    if !has(q, &["jours", "days", "durée", "elapsed"]) {
        return None;
    }
    let (a, b) = lower.split_once(sep)?.1.split_once(and)?;
    if b.contains(and) {
        return None;
    }
    let (left, one) = find(x, ids, a)?;
    let (right, two) = find(x, ids, b)?;
    if one == two {
        return None;
    }
    let d = (left - right).abs();
    let mut proof = Proof::default();
    proof.add(one);
    proof.add(two);
    let unit = match (fr, d == 1) {
        (true, true) => "jour",
        (true, false) => "jours",
        (false, true) => "day",
        _ => "days",
    };
    let message = if fr {
        format!("Il s’est écoulé {d} {unit} entre les deux événements.")
    } else {
        format!("{d} {unit} elapsed between the two events.")
    };
    Some(proof.render(message, cap, fr))
}

// Join independently recorded activity durations, normalizing to whole minutes.
use super::*;
fn minutes(t: &str) -> Option<i64> {
    let mut matches = vec![];
    let mut it = t
        .split_whitespace()
        .map(|w| w.trim_matches([',', '.', ':', ';', '!', '(', ')']))
        .peekable();
    while let Some(w) = it.next() {
        let Some(next) = it.peek() else { break };
        let unit = match next.to_lowercase().trim_end_matches('s') {
            "minute" | "min" => 1,
            "heure" | "hour" | "h" => 60,
            "jour" | "day" => 1440,
            _ => continue,
        };
        let (n, _) = value(w)?;
        let v = n.checked_mul(unit)?;
        if v < 0 || v % 100 != 0 {
            return None;
        }
        matches.push(v / 100);
    }
    if matches.len() != 1
        || has(
            t,
            &[
                "ago",
                "depuis",
                "not",
                "pas",
                "environ",
                "about",
                "estimated",
                "estimé",
                "moins",
                "plus",
                "almost",
                "nearly",
                "another",
                "tomorrow",
                "demain",
            ],
        )
    {
        return None;
    }
    matches.pop()
}
fn locate(x: &Index, label: &str) -> Option<(u64, i64, String)> {
    let words = events::focus(label);
    if words.is_empty() || words.len() > 10 {
        return None;
    }
    let mut docs = BTreeSet::new();
    for term in &words {
        if let Some(matches) = x.lists.get(term) {
            docs.extend(matches.keys().rev().take(36).copied());
        }
    }
    let mut choices = BTreeMap::new();
    for id in docs {
        let (text, user) = body(&x.docs[&id].text);
        if user == Some(false) {
            continue;
        }
        for line in phrases(text) {
            let Some(n) = minutes(line) else { continue };
            if !words.is_subset(&events::focus(line)) {
                continue;
            }
            choices.entry(n).or_insert((id, n, line.to_string()));
        }
    }
    if choices.len() == 1 {
        choices.into_values().next()
    } else {
        None
    }
}
pub(super) fn combine(x: &Index, q: &str, cap: usize, fr: bool) -> Option<(String, usize)> {
    let query = clean(q).to_lowercase();
    let total = has(
        &query,
        &[
            "total",
            "totale",
            "combined",
            "altogether",
            "cumulée",
            "cumulé",
            "cumul",
            "somme",
        ],
    );
    if !total
        || !has(
            &query,
            &[
                "temps", "durée", "minutes", "heures", "jours", "hours", "time", "days", "long",
                "duration",
            ],
        )
    {
        return None;
    }
    let tail = [
        " pour ", " sur ", " entre ", " for ", " on ", " in ", " of ",
    ]
    .iter()
    .filter_map(|s| query.rsplit_once(s).map(|p| p.1))
    .filter(|s| s.contains(" et ") || s.contains(" and "))
    .min_by_key(|s| s.len())?;
    let labels = tail
        .split(if fr { " et " } else { " and " })
        .flat_map(|s| s.split(','))
        .map(str::trim)
        .collect::<Vec<_>>();
    if !(2..=6).contains(&labels.len()) || labels.contains(&"") {
        return None;
    }
    let mut proof = Proof::default();
    let mut terms = vec![];
    let mut total = 0i64;
    let mut seen = BTreeSet::new();
    for label in labels {
        let (id, amount, phrase) = locate(x, label)?;
        if !seen.insert(id) {
            return Some(unknown(fr));
        }
        total = total.checked_add(amount)?;
        proof.add(format!("#{id} {phrase}"));
        terms.push(if fr {
            format!("{amount} min pour {label}")
        } else {
            format!("{amount} min for {label}")
        })
    }
    let span = if total >= 60 {
        format!("{} h {:02} min", total / 60, total % 60)
    } else {
        format!("{total} min")
    };
    let amounts = terms.join(if fr { " et " } else { " and " });
    let text = if fr {
        format!("Le cumul est de {span}. J’ai compté {amounts}.")
    } else {
        format!("The total is {span}. I counted {amounts}.")
    };
    Some(proof.render(text, cap, fr))
}

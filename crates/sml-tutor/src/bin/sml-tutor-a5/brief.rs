// Extractive fallback for open reports. Each quoted observation remains
// attributable, including when a later session updates a previous one.
use super::*;
pub(super) fn summarize(
    x: &Index,
    q: &str,
    ids: &[u64],
    fr: bool,
    cap: usize,
) -> Option<(String, usize)> {
    let terms = atoms(q)
        .into_iter()
        .filter(|x| {
            !matches!(
                x.as_str(),
                "résume"
                    | "récapitulatif"
                    | "synthétise"
                    | "analyse"
                    | "summarize"
                    | "summarise"
                    | "analyze"
                    | "report"
                    | "bilan"
                    | "notes"
                    | "mémoire"
                    | "souvenirs"
                    | "about"
                    | "propos"
                    | "sais"
                    | "fais"
                    | "moi"
                    | "tout"
                    | "all"
                    | "know"
                    | "give"
                    | "summary"
            )
        })
        .collect::<Vec<_>>();
    if terms.is_empty() {
        return None;
    }
    let mut docs = ids.iter().copied().collect::<BTreeSet<_>>();
    for t in &terms {
        if let Some(p) = x.lists.get(t) {
            docs.extend(p.keys().rev().take(10))
        }
    }
    let mut items = vec![];
    for id in docs {
        let raw = &x.docs[&id].text;
        let (s, user) = body(raw);
        if user == Some(false) {
            continue;
        }
        let when = if user.is_some() {
            raw[..10].replace('/', "-")
        } else {
            String::new()
        };
        for line in phrases(s) {
            let hits = mask(&terms, line).count_ones() as usize;
            if hits < terms.len().min(2) || 2 * hits < terms.len() {
                continue;
            }
            let bag = words(line).collect::<BTreeSet<_>>();
            items.push((hits, id, when.clone(), line, bag))
        }
    }
    items.sort_by_key(|r| std::cmp::Reverse((r.0, r.1)));
    let mut used = 0;
    let mut selected = vec![];
    let mut covered = BTreeSet::new();
    for (_, id, date, line, bag) in items {
        let text = if date.is_empty() {
            format!("« {line} » [#{id}]")
        } else {
            format!("« {line} » [{date} #{id}]")
        };
        let n = text.len() + usize::from(!selected.is_empty());
        if used + n > cap || bag.difference(&covered).count() < 2 {
            continue;
        }
        used += n;
        covered.extend(bag);
        selected.push((date, id, text));
        if selected.len() == 4 {
            break;
        }
    }
    if selected.is_empty() {
        return None;
    }
    selected.sort_by(|a, b| (&a.0, a.1).cmp(&(&b.0, b.1)));
    let n = selected.len();
    let intro = match (fr, n) {
        (true, 1) => "J’ai retrouvé une seule observation.".to_owned(),
        (false, 1) => "I found one relevant observation.".to_owned(),
        (true, _) => format!("J’ai retenu {n} observations distinctes."),
        _ => format!("I found {n} distinct observations."),
    };
    Some((
        format!(
            "{intro} {}",
            selected
                .into_iter()
                .map(|r| r.2)
                .collect::<Vec<_>>()
                .join(" ")
        ),
        used,
    ))
}

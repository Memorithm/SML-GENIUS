//! Evidence ledger for explanations, dated reports and constrained comparisons.
//! Never persist an inference, a hypothetical value or a generated answer.
use super::*;
use compose::{compact, day, parse_fact, show, value};
#[path = "brief.rs"]
mod brief;
#[path = "decision.rs"]
mod decision;
#[path = "duration.rs"]
mod duration;
#[path = "events.rs"]
mod events;
#[path = "inference.rs"]
mod inference;

type Versions = BTreeMap<String, BTreeSet<String>>;
#[derive(Default)]
struct Memory {
    facts: BTreeMap<String, Versions>,
    rules: inference::Graph,
}
fn key(s: &str) -> String {
    compact(s).join(" ")
}
fn clean(s: &str) -> &str {
    s.trim().trim_end_matches(['.', '?', '!']).trim()
}
fn has(s: &str, terms: &[&str]) -> bool {
    words(s).any(|w| terms.contains(&w.as_str()))
}
fn pair(s: &str) -> Option<(String, String, String)> {
    if let Some((k, date, v)) = parse_fact(s) {
        let qty = if s.contains(" coûte ") || s.contains(" costs ") {
            format!("coût {k}")
        } else {
            k
        };
        return Some((qty, date, v));
    }
    for (delimiter, field) in [
        (" prend ", "durée"),
        (" takes ", "duration"),
        (" dure ", "durée"),
        (" lasts ", "duration"),
    ] {
        if let Some((name, v)) = clean(s).split_once(delimiter) {
            if name.len() < 80 && value(v).is_some() {
                return Some((format!("{field} {name}"), String::new(), v.into()));
            }
        }
    }
    None
}
fn field(s: &str) -> String {
    let k = key(s);
    let parts = k.split_whitespace().collect::<Vec<_>>();
    let mut out = Vec::new();
    for &w in &parts {
        out.push(match w {
            "cost" | "price" | "prix" | "coût" | "tarif" => "cost",
            "duration" | "délai" | "durée" => "duration",
            "maximal" | "maximum" | "limite" | "limit" | "max" => "max",
            w => w,
        })
    }
    if out.len() > 1 && matches!(out.last(), Some(&"duration" | &"cost")) {
        out.rotate_right(1)
    }
    if matches!(
        out.as_slice(),
        ["max", "duration"] | ["duration", "max"] | ["deadline"]
    ) {
        return "deadline".into();
    }
    if matches!(out.as_slice(), ["max", "budget"] | ["budget", "max"]) {
        return "budget".into();
    }
    out.join(" ")
}
impl Memory {
    fn collect(x: &Index, h: Option<&history::History>, ids: &[u64], causal: bool) -> Self {
        let mut m = Self::default();
        let mut selected = x
            .keys
            .values()
            .flatten()
            .chain(x.docs.keys().rev().take(128))
            .chain(ids)
            .copied()
            .collect::<BTreeSet<_>>();
        // Follow rare terms of a retrieved explanation through the persistent
        // inverted index. Keep retrieval and the final proof separately bounded.
        if causal {
            let mut frontier = ids.iter().copied().take(10).collect::<Vec<_>>();
            for _ in 0..5 {
                let mut next = vec![];
                for id in frontier {
                    let Some(doc) = x.docs.get(&id) else { continue };
                    for postings in doc
                        .terms
                        .iter()
                        .filter_map(|s| x.lists.get(s))
                        .filter(|p| p.len() <= 12)
                    {
                        for &other in postings.keys() {
                            if next.len() < 36 && selected.insert(other) {
                                next.push(other)
                            }
                        }
                    }
                }
                frontier = next;
            }
        }
        for id in selected {
            let Some(doc) = x.docs.get(&id) else { continue };
            let (s, user) = body(&doc.text);
            if user == Some(false) {
                continue;
            }
            for line in phrases(s) {
                let line = clean(line);
                if causal {
                    m.rules.observe(line, id)
                }
                if let Some((k, when, v)) = pair(line) {
                    let label = field(&k);
                    if !label.is_empty() {
                        m.facts
                            .entry(label)
                            .or_default()
                            .entry(when)
                            .or_default()
                            .insert(v);
                    }
                }
            }
        }
        if let Some(h) = h {
            let mut explicit = BTreeSet::new();
            for (k, versions) in &h.entries {
                let label = field(k);
                if explicit.insert(label.clone()) {
                    m.facts.remove(&label);
                }
                for (d, v) in versions {
                    m.facts
                        .entry(label.clone())
                        .or_default()
                        .entry(d.clone())
                        .or_default()
                        .extend(v.iter().cloned());
                }
            }
        }
        m
    }
}
#[derive(Default)]
struct Proof {
    used: usize,
    items: Vec<String>,
}
impl Proof {
    fn add(&mut self, s: String) {
        if self.items.contains(&s) {
            return;
        }
        self.used += s.len() + usize::from(!self.items.is_empty()) * " • ".len();
        self.items.push(s);
    }
    fn render(self, answer: String, limit: usize, fr: bool) -> (String, usize) {
        if self.used > limit || self.items.is_empty() {
            return unknown(fr);
        }
        (format!("{answer} [{}]", self.items.join(" • ")), self.used)
    }
}
fn unknown(fr: bool) -> (String, usize) {
    (missing_text(fr).to_owned(), 0)
}
fn until(q: &str) -> Option<&str> {
    let mut dates = q
        .split_whitespace()
        .map(|t| t.trim_matches(['.', ',', '?']))
        .filter(|d| d.len() == 10 && d.as_bytes()[4] == b'-' && d.as_bytes()[7] == b'-');
    let date = dates.next().unwrap_or("9999-12-31");
    (history::date(date) && dates.next().is_none()).then_some(date)
}
fn date_label(iso: &str, fr: bool) -> String {
    if fr && history::date(iso) {
        format!("{}/{}/{}", &iso[8..], &iso[5..7], &iso[..4])
    } else {
        iso.into()
    }
}
fn trajectory(m: &Memory, q: &str, fr: bool, proof: &mut Proof) -> Option<String> {
    let end = until(q)?;
    let query = format!(" {} ", field(q));
    let mut found = m
        .facts
        .iter()
        .filter(|(k, _)| query.contains(&format!(" {k} ")));
    let (name, series) = found.next()?;
    if found.next().is_some() {
        return None;
    }
    let mut points = vec![];
    let mut unit = None;
    for (d, vs) in series.range(..=end.to_owned()) {
        if vs.len() != 1 || d.is_empty() || points.len() >= 12 {
            return None;
        }
        let v = vs.first()?;
        let (n, u) = value(v)?;
        if unit.as_ref().is_some_and(|x| *x != u) {
            return None;
        }
        unit = Some(u);
        proof.add(format!("{name} = {v} ({d})"));
        points.push((d, n))
    }
    let unit = unit?;
    if points.len() < 2 {
        return None;
    }
    let (start, a) = *points.first()?;
    let (stop, b) = *points.last()?;
    let elapsed = day(stop)? - day(start)?;
    let delta = b.checked_sub(a)?;
    let amount = |x| show(x, &unit, fr);
    let sign = |x| {
        if x > 0 {
            format!("+{}", amount(x))
        } else {
            amount(x)
        }
    };
    let start = date_label(start, fr);
    let stop = date_label(stop, fr);
    let mut sentences = vec![if fr {
        format!(
            "Entre le {start} et le {stop}, « {name} » passe de {} à {} en {elapsed} jours.",
            amount(a),
            amount(b)
        )
    } else {
        format!(
            "From {start} to {stop}, “{name}” went from {} to {} in {elapsed} days.",
            amount(a),
            amount(b)
        )
    }];
    let summary = if fr {
        format!("Variation nette de {}", sign(delta))
    } else {
        format!("Net change of {}", sign(delta))
    };
    let pct = if a > 0 && unit != "%" {
        let numerator = i128::from(delta) * 10000;
        let base = i128::from(a);
        let rel = i64::try_from((numerator + numerator.signum() * (base / 2)) / base).ok()?;
        format!(" ({})", show(rel, "%", fr))
    } else {
        String::new()
    };
    sentences.push(format!("{summary}{pct}."));
    if points.len() >= 3 {
        let mut swings = vec![];
        let mut ups = false;
        let mut downs = false;
        for pair in points.windows(2) {
            let step = pair[1].1.checked_sub(pair[0].1)?;
            ups |= step > 0;
            downs |= step < 0;
            swings.push((pair[1].0, step));
        }
        let changes = swings
            .iter()
            .map(|(date, n)| {
                if fr {
                    format!("{} le {}", sign(*n), date_label(date, true))
                } else {
                    format!("{} on {date}", sign(*n))
                }
            })
            .collect::<Vec<_>>()
            .join(", ");
        let trend = match (fr, ups, downs) {
            (true, true, true) => "La tendance s’est inversée au moins une fois",
            (true, true, false) => "Aucun recul entre les relevés",
            (true, false, true) => "Aucune hausse entre les relevés",
            (true, false, false) => "Les relevés sont stables",
            (false, true, true) => "The trend reversed at least once",
            (false, true, false) => "No decline between readings",
            (false, false, true) => "No increase between readings",
            (false, false, false) => "All readings were stable",
        };
        sentences.push(format!("{trend}. {changes}."));
    }
    Some(sentences.join(" "))
}
pub(super) fn run(
    x: &Index,
    h: Option<&history::History>,
    q: &str,
    ids: &[u64],
    cap: usize,
    fr: bool,
) -> Option<(String, usize)> {
    if let Some(r) = duration::combine(x, q, cap, fr) {
        return Some(r);
    }
    if let Some(r) = events::interval(x, q, ids, cap, fr) {
        return Some(r);
    }
    let causal = has(
        q,
        &[
            "why",
            "pourquoi",
            "cause",
            "causes",
            "explique",
            "explain",
            "déduire",
            "infer",
            "conclusion",
            "conséquence",
            "consequence",
        ],
    );
    let choice = has(
        q,
        &[
            "compare",
            "comparez",
            "choisir",
            "choix",
            "choisis",
            "choose",
            "recommend",
            "recommande",
            "préférer",
            "conseilles",
        ],
    );
    let report = has(
        q,
        &[
            "bilan",
            "tendance",
            "trajectoire",
            "résume",
            "récapitulatif",
            "trend",
            "summarize",
            "summarise",
            "trajectory",
            "analyse",
            "analyze",
            "synthétise",
        ],
    );
    if !causal && !choice && !report {
        return None;
    }
    let additional;
    let candidates = if choice {
        let Some(expanded) = decision::recall(x, ids) else {
            return Some(unknown(fr));
        };
        additional = expanded;
        additional.as_slice()
    } else {
        ids
    };
    let memory = Memory::collect(x, h, candidates, causal);
    let mut proof = Proof::default();
    let answer = if choice && decision::relevant(&memory, q) {
        decision::choose(&memory, q, fr, &mut proof)
    } else if causal && memory.rules.relevant(q) {
        memory.rules.explain(q, fr, &mut proof)
    } else if report
        && memory
            .facts
            .keys()
            .any(|k| format!(" {} ", field(q)).contains(&format!(" {k} ")))
    {
        trajectory(&memory, q, fr, &mut proof)
    } else if report {
        return Some(brief::summarize(x, q, ids, fr, cap).unwrap_or_else(|| unknown(fr)));
    } else {
        return None;
    };
    Some(match answer {
        Some(a) => proof.render(a, cap, fr),
        None => unknown(fr),
    })
}

//! A12. Plan each clause independently. Never feed an answer back as evidence.
use super::*;
use selector::{phrases, propose, Selector};
#[path = "reason.rs"]
mod reason;
pub(super) fn load(path: &Path) -> Result<Selector> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_file() || metadata.len() != 216 {
        return Err("invalid selector file".into());
    }
    let data = fs::read(path)?;
    if Digest::of(&data).to_hex()
        != "7d26443fa73d6f55a9039a655d97ec9c8b4f501754aa16551d9253a1b39a730b"
    {
        return Err("unrecognized A12 selector".into());
    }
    Selector::decode(&data).ok_or_else(|| "invalid A12 selector".into())
}
pub(crate) fn request(q: &str) -> bool {
    if matches!(words(q).next().as_deref(), Some("si" | "if"))
        && q.contains(", ")
        && words(q).any(|w| w == "compare")
    {
        return true;
    }
    matches!(
        words(q).next().as_deref(),
        Some(
            "compare"
                | "comparez"
                | "résume"
                | "résumez"
                | "synthétise"
                | "explique"
                | "expliquez"
                | "analyse"
                | "summarize"
                | "summarise"
                | "explain"
                | "analyze"
                | "analysez"
                | "évalue"
                | "évaluez"
        )
    )
}
pub(super) fn missing_text(fr: bool) -> &'static str {
    if fr {
        UNKNOWN
    } else {
        "I don't know."
    }
}
pub(super) fn language(q: &str) -> bool {
    let first = words(q).next();
    match first.as_deref() {
        Some(
            "how" | "what" | "who" | "where" | "when" | "why" | "which" | "explain" | "summarize"
            | "summarise" | "analyze" | "did" | "should",
        ) => false,
        Some(
            "comment" | "où" | "pourquoi" | "résume" | "explique" | "analyse" | "quelle"
            | "quelles" | "quand" | "quel" | "quels" | "qui" | "combien",
        ) => true,
        _ => french(q),
    }
}
pub(super) fn body(s: &str) -> (&str, Option<bool>) {
    if s.as_bytes().get(4) == Some(&b'/')
        && s.get(..10)
            .is_some_and(|d| history::date(&d.replace('/', "-")))
    {
        let mut parts = s.splitn(5, ' ');
        let role = parts.nth(3);
        if matches!(role, Some("user" | "assistant")) {
            return (parts.next().unwrap_or(""), Some(role == Some("user")));
        }
    }
    (s, None)
}
pub(super) fn compatible(q: &str, s: &str, span: &str) -> bool {
    let question = words(q).collect::<Vec<_>>();
    let sentence = words(s).collect::<Vec<_>>();
    if question
        .iter()
        .any(|w| w.chars().all(|c| c.is_ascii_digit()) && !sentence.contains(w))
    {
        return false;
    }
    let query = question.join(" ");
    if query.contains("how often") || query.contains("quelle fréquence") {
        if atoms(q)
            .iter()
            .filter(|w| !matches!(w.as_str(), "often" | "fréquence"))
            .any(|w| !sentence.contains(w) && !a9::variants(w).iter().any(|a| sentence.contains(a)))
        {
            return false;
        }
        let marker = [
            "every", "each", "per", "twice", "once", "daily", "weekly", "monthly", "yearly",
            "souvent", "fois", "chaque", "tous", "toutes", "jamais", "never", "always", "usually",
            "rarely",
        ];
        if !words(span).any(|w| marker.contains(&w.as_str())) {
            return false;
        }
    }
    if let Some(noun) = query
        .split_once("how many ")
        .and_then(|(_, s)| s.split_whitespace().next())
        .or_else(|| {
            query
                .split_once("combien de ")
                .and_then(|(_, s)| s.split_whitespace().next())
        })
    {
        let Some(number) = words(span).find(|w| {
            w.chars().all(|c| c.is_ascii_digit())
                || matches!(
                    w.as_str(),
                    "one"
                        | "two"
                        | "three"
                        | "four"
                        | "five"
                        | "six"
                        | "seven"
                        | "eight"
                        | "nine"
                        | "ten"
                        | "un"
                        | "deux"
                        | "trois"
                        | "quatre"
                        | "cinq"
                )
        }) else {
            return false;
        };
        if !sentence
            .windows(2)
            .any(|w| w[0] == number && w[1].trim_end_matches('s') == noun.trim_end_matches('s'))
        {
            return false;
        }
        if question.iter().any(|w| {
            matches!(
                w.as_str(),
                "started"
                    | "before"
                    | "after"
                    | "now"
                    | "currently"
                    | "originally"
                    | "avant"
                    | "après"
                    | "actuellement"
            ) && !sentence.contains(w)
        }) {
            return false;
        }
    }
    if query.starts_with("how long ") || query.starts_with("combien de temps ") {
        return words(span).any(|w| {
            matches!(
                w.trim_end_matches('s'),
                "minute"
                    | "hour"
                    | "day"
                    | "week"
                    | "month"
                    | "year"
                    | "second"
                    | "jour"
                    | "moi"
                    | "semaine"
                    | "heure"
                    | "an"
                    | "année"
            )
        });
    }
    true
}
impl Generator {
    pub(crate) fn enabled(&self) -> bool {
        self.selector.is_some()
    }
    pub(crate) fn dialogue(
        &self,
        x: &Index,
        h: Option<&history::History>,
        q: &str,
        rank: impl FnMut(&str) -> Result<Vec<u64>>,
    ) -> Result<String> {
        self.dialogue_inner(x, h, q, rank, true)
    }
    pub(crate) fn baseline_dialogue(
        &self,
        x: &Index,
        h: Option<&history::History>,
        q: &str,
        rank: impl FnMut(&str) -> Result<Vec<u64>>,
    ) -> Result<String> {
        self.dialogue_inner(x, h, q, rank, false)
    }
    fn dialogue_inner(
        &self,
        x: &Index,
        h: Option<&history::History>,
        q: &str,
        mut rank: impl FnMut(&str) -> Result<Vec<u64>>,
        trained: bool,
    ) -> Result<String> {
        let parts = prompt(q);
        let count = parts.len();
        let mut available = self.limit;
        let mut output = vec![];
        for (i, part) in parts.iter().enumerate() {
            let ids = rank(part)?;
            let cap = available / (count - i);
            let (text, used) = if let Some(decoder) = self.decoder.as_ref().filter(|_| trained) {
                let baseline = self.resolve(x, h, part, &ids, cap);
                decoder.answer(x, part, &ids, cap, baseline).verified
            } else {
                self.resolve(x, h, part, &ids, cap)
            };
            available = available.checked_sub(used).ok_or("A12 evidence overflow")?;
            if count == 1 {
                return Ok(text);
            }
            output.push(format!("{}. {text}", i + 1));
        }
        Ok(output.join(" "))
    }
    pub(crate) fn resolve(
        &self,
        x: &Index,
        h: Option<&history::History>,
        q: &str,
        ids: &[u64],
        cap: usize,
    ) -> (String, usize) {
        let fr = language(q);
        if let Some(plan) = reason::run(x, h, q, ids, cap, fr) {
            return plan;
        }
        let reference = self.protected(x, h, q, ids, cap);
        if reference.kind != Kind::Missing || request(q) {
            return (reference.text, reference.used);
        }
        if let Some(result) = self.read(x, q, ids, cap, fr) {
            return result;
        }
        (missing_text(fr).into(), 0)
    }
    fn read(
        &self,
        x: &Index,
        q: &str,
        ids: &[u64],
        cap: usize,
        fr: bool,
    ) -> Option<(String, usize)> {
        let model = self.selector.as_ref()?;
        let personal =
            words(q).any(|w| matches!(w.as_str(), "my" | "i" | "me" | "je" | "mon" | "mes" | "ma"));
        let wants_many = words(q).any(|w| {
            matches!(
                w.as_str(),
                "between"
                    | "difference"
                    | "total"
                    | "pourcentage"
                    | "somme"
                    | "solde"
                    | "différence"
                    | "ensemble"
                    | "écart"
                    | "remaining"
                    | "left"
                    | "restant"
                    | "restants"
                    | "altogether"
                    | "why"
                    | "pourquoi"
            )
        });
        if wants_many {
            return None;
        }
        let mut ranked = Vec::new();
        let mut unique = BTreeSet::new();
        for &id in ids.iter().take(12) {
            let (doc, user) = body(&x.docs[&id].text);
            if personal && user == Some(false) {
                continue;
            }
            for s in phrases(doc) {
                if s.len() > cap || !unique.insert(s) {
                    continue;
                }
                let Some(p) = propose(&self.pointer, q, s) else {
                    continue;
                };
                if p.hits < p.keys.min(2) || 2 * p.hits < p.keys || !admissible(q, s, p.span) {
                    continue;
                }
                let score = model.score(&p.features);
                if score >= model.cutoff[usize::from(fr)] {
                    ranked.push((score, id, p));
                }
            }
        }
        ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
        let (score, id, p) = ranked.first()?;
        // Never substitute a weaker, unrelated number when the leading
        // proposal fails the quantity or time checks.
        if !compatible(q, p.phrase, p.span) {
            return None;
        }
        if ranked.iter().skip(1).any(|(s, _, other)| {
            score - s < 0.25 && other.span.to_lowercase() != p.span.to_lowercase()
        }) {
            return None;
        }
        Some((format!("{} [#{id}]", p.span), p.phrase.len()))
    }
}

#[cfg(test)]
#[path = "tests12.rs"]
mod tests12;

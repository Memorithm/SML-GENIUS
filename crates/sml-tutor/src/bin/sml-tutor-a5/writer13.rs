// Constrained decoding over a learned role order and word transitions.
// In A14 an unaligned statement may be quoted verbatim with its witnessed role.
use super::*;
#[path = "compose15.rs"]
mod compose;
#[path = "flex13.rs"]
mod flex;
#[path = "roles14.rs"]
mod roles;
type Map = BTreeMap<String, u32>;
#[derive(Default)]
pub(super) struct Writer {
    roles: Option<roles::Roles>,
    slots: Option<flex::Alignment>,
    alignment: Option<flex::Alignment>,
    order: Map,
    words: BTreeMap<String, Map>,
    aliases: Vec<(String, String, String)>,
}
struct Fact<'a> {
    id: u64,
    source: &'a str,
    quotation: bool,
    value: &'a str,
}
impl Writer {
    pub(super) fn load(path: &Path, mode: Mode) -> Result<Self> {
        if !fs::symlink_metadata(path)?.is_file() || fs::metadata(path)?.len() != 17288 {
            return Err("invalid phrase model".into());
        }
        let bytes = fs::read(path)?;
        if Digest::of(&bytes).to_hex()
            != "720f9427024921a29dc670e19a97efb8a771dab710f55444cb5243d60d44ca3a"
        {
            return Err("unknown phrase model".into());
        }
        let mut m = Self::parse(std::str::from_utf8(&bytes)?)?;
        if mode.edited() || matches!(mode, Mode::A14 | Mode::A14Wide) {
            m.roles = Some(roles::Roles::fit(include_str!("roles14.txt")));
        }
        if mode.edited() {
            m.slots = Some(flex::Alignment::fit(include_str!("frames15.txt")));
            m.roles = Some(roles::Roles::fit(concat!(
                include_str!("roles14.txt"),
                "\n",
                include_str!("signals15.txt")
            )));
        }
        if mode != Mode::A13 {
            m.alignment = Some(flex::Alignment::fit(include_str!("flex13.txt")));
        }
        Ok(m)
    }
    pub(super) fn parse(text: &str) -> Result<Self> {
        let mut m = Self::default();
        let mut lines = text.lines();
        if lines.next() != Some("SML13W01") {
            return Err("bad model".into());
        }
        for l in lines {
            let (k, n) = l.rsplit_once('\t').ok_or("missing count")?;
            let n = n.parse::<u32>()?;
            match k.split('\t').collect::<Vec<_>>().as_slice() {
                ["T" | "R", _, _, _] => {
                    m.order.insert(k.into(), n);
                }
                ["W", lang, r, a, b, t] => {
                    m.words
                        .entry(format!("{lang} {r} {a} {b}"))
                        .or_default()
                        .insert(t.to_string(), n);
                }
                ["P", lang, r, s] => m.aliases.push((
                    lang.to_string(),
                    r.to_string(),
                    s.strip_suffix('$').ok_or("source alignment")?.to_owned(),
                )),
                _ => return Err("invalid record".into()),
            }
        }
        Ok(m)
    }
    fn rank(&self, lang: &str, role: &str, query: &BTreeSet<String>, previous: &str) -> u32 {
        let votes = |kind: &str, cue: &str| {
            self.order
                .get(&format!("{kind}\t{lang}\t{cue}\t{role}"))
                .copied()
                .unwrap_or(0)
        };
        // Compare per-cue average ranks so a rare request can override the default.
        let mut total = votes("R", "*") + 6 * votes("T", previous);
        for word in query {
            if matches!(
                word.as_str(),
                "le" | "the"
                    | "les"
                    | "la"
                    | "de"
                    | "du"
                    | "est"
                    | "en"
                    | "où"
                    | "projet"
                    | "project"
                    | "résume"
                    | "présente"
                    | "summarize"
                    | "summarise"
                    | "explique"
                    | "synthétise"
                    | "describe"
                    | "outline"
                    | "brief"
            ) {
                continue;
            }
            let weight = votes("R", word);
            if weight > 0 {
                let mass = self
                    .order
                    .iter()
                    .filter(|(k, _)| k.starts_with(&format!("R\t{lang}\t{word}\t")))
                    .map(|(_, n)| n)
                    .sum::<u32>();
                total += weight * 2800 / mass.max(1);
            }
        }
        total
    }
    fn render(&self, lang: &str, role: &str, name: &str, value: &str) -> Option<String> {
        // A greedy choice can lose a copy operation after a shared bigram.
        // Retain distinct paths until both alignments are satisfied.
        let mut beam = vec![(0f64, vec!["^", "^"])];
        let mut valid = Vec::new();
        for _ in 0..28 {
            let mut next = Vec::new();
            for (score, path) in beam {
                let n = path.len();
                let Some(options) =
                    self.words
                        .get(&format!("{lang} {role} {} {}", path[n - 2], path[n - 1]))
                else {
                    continue;
                };
                let mass = options.values().sum::<u32>() as f64;
                for (token, &count) in options {
                    let t = token.as_str();
                    let cost = score + (f64::from(count) / mass).ln();
                    if t == "~" {
                        if path.contains(&"@") && path.contains(&"$") && path.last() == Some(&".") {
                            valid.push((cost, path.clone()))
                        }
                    } else if !matches!(t, "@" | "$") || !path.contains(&t) {
                        let mut candidate = path.clone();
                        candidate.push(t);
                        next.push((cost, candidate))
                    }
                }
            }
            if next.is_empty() {
                break;
            }
            next.sort_by(|x, y| y.0.total_cmp(&x.0));
            next.truncate(8);
            beam = next
        }
        let (_, tokens) = valid.into_iter().max_by(|x, y| x.0.total_cmp(&y.0))?;
        let mut result = String::new();
        for token in &tokens[2..] {
            if !result.is_empty() && !matches!(*token, "." | ",") {
                result.push(' ')
            }
            result.push_str(match *token {
                "@" => name,
                "$" => value,
                t => t,
            })
        }
        Some(result)
    }
    fn plan<'a>(
        &'a self,
        x: &Index,
        q: &str,
        lang: &str,
        name: &str,
        cap: usize,
    ) -> Option<compose::Plan<'a>> {
        let mut facts = BTreeMap::<&str, Fact>::new();
        let ids = x.lists.get(&name.to_lowercase())?;
        if ids.len() > 512 {
            return None;
        }
        let query = words(q).collect::<BTreeSet<_>>();
        let focus = self.alignment.as_ref().and_then(|a| a.intent(lang, q).1);
        let patterns = self
            .aliases
            .iter()
            .filter(|(l, _, _)| l == lang)
            .map(|(_, r, p)| (r.as_str(), p.replace('@', name)))
            .collect::<Vec<_>>();
        for &id in ids.keys() {
            let (doc, user) = body(&x.docs.get(&id)?.text);
            if user == Some(false) {
                continue;
            }
            for source in selector::phrases(doc) {
                let plain = source.trim_end_matches('.');
                let legacy = patterns
                    .iter()
                    .find_map(|(r, h)| plain.strip_prefix(h).map(|v| (*r, v.trim())));
                let topic = words(source).any(|w| w == name.to_lowercase());
                let pair = legacy
                    .or_else(|| self.alignment.as_ref()?.extract(lang, name, source))
                    .or_else(|| self.slots.as_ref()?.transfer(lang, name, source));
                let quotation = pair.is_none();
                let pair = pair.or_else(|| {
                    let r = self.roles.as_ref()?.classify(lang, name, source)?;
                    Some((r, plain))
                });
                let Some((role, value)) = pair else {
                    // Unknown statements about this same topic may retract a previous fact.
                    if self.alignment.is_some() && words(source).any(|w| w == name.to_lowercase()) {
                        return None;
                    }
                    continue;
                };
                if (self.slots.is_some() && topic && compose::uncertain(source, lang, role))
                    || value.is_empty()
                    || value.len() > 200
                    || value.contains(['[', ']', '@', '$', '?', '!'])
                    || has(
                        &norm(value),
                        &[
                            "jamais",
                            "pas",
                            "incertain",
                            "peut",
                            "not",
                            "never",
                            "maybe",
                            "unknown",
                            "inconnu",
                        ],
                    )
                    || (self.alignment.is_some()
                        && has(
                            &norm(source),
                            &[
                                "ni",
                                "aucun",
                                "aucune",
                                "sans",
                                "plus",
                                "ne",
                                "no",
                                "nobody",
                                "might",
                                "could",
                                "would",
                                "if",
                                "si",
                                "unless",
                                "possibly",
                                "probablement",
                                "annulé",
                                "cancelled",
                                "perhaps",
                                "formerly",
                                "anciennement",
                            ],
                        ))
                    || facts
                        .get(role)
                        .is_some_and(|f| norm(f.value) != norm(value))
                {
                    return None;
                }
                facts.insert(
                    role,
                    Fact {
                        id,
                        value,
                        source,
                        quotation,
                    },
                );
            }
        }
        if focus.is_some_and(|f| !facts.contains_key(f)) {
            return None;
        }
        if facts.len() < 2 {
            return None;
        }
        for (r, terms) in [
            (
                "block",
                &[
                    "risque", "risques", "blocage", "blocages", "risks", "blockers", "risk",
                ][..],
            ),
            (
                "date",
                &[
                    "calendrier",
                    "date",
                    "dates",
                    "planning",
                    "schedule",
                    "deadline",
                ][..],
            ),
            (
                "result",
                &["résultats", "résultat", "results", "outcomes"][..],
            ),
            ("lead", &["responsable", "lead"][..]),
            ("next", &["suite", "prochaine", "next"][..]),
        ] {
            if terms.iter().any(|&w| query.contains(w)) && !facts.contains_key(r) {
                return None;
            }
        }
        let mut last = "^";
        let mut answer = vec![];
        let mut spent = 0;
        while !facts.is_empty() {
            let role = *facts
                .keys()
                .max_by_key(|r| (focus == Some(**r), self.rank(lang, r, &query, last)))?;
            let f = facts.remove(role)?;
            // Re-open the exact source before emitting any part of the plan.
            let witness = &x.docs.get(&f.id)?.text;
            if !witness.contains(f.source)
                || !f.source.contains(f.value)
                || !f.source.contains(name)
            {
                return None;
            }
            let sentence = if f.quotation {
                let title = self.roles.as_ref()?.title(lang, role)?;
                if lang == "fr" {
                    format!("{title} — « {} »", f.source)
                } else {
                    format!("{title} — “{}”", f.source)
                }
            } else {
                self.render(lang, role, name, f.value)?
            };
            let marked = format!("{sentence} [#{}]", f.id);
            spent += f.source.len() + format!(" [#{}]", f.id).len();
            if spent > cap {
                return None;
            }
            answer.push((role, marked));
            last = role;
        }
        Some(compose::Plan {
            name: name.into(),
            claims: answer,
            spent,
        })
    }
    pub(super) fn report(&self, x: &Index, q: &str, cap: usize) -> Option<(String, usize)> {
        let terms = norm(q);
        let explicit = has(
            &terms,
            &[
                "résume",
                "résumez",
                "synthétise",
                "présente",
                "bilan",
                "explique",
                "summarise",
                "summarize",
                "outline",
                "brief",
                "describe",
                "report",
            ],
        );
        let mut tokens = q
            .split(|c: char| !c.is_alphanumeric())
            .filter(|s| !s.is_empty());
        let prefix = tokens.find(|s| matches!(s.to_lowercase().as_str(), "projet" | "project"))?;
        let name = tokens.next()?;
        let fr = prefix.eq_ignore_ascii_case("projet");
        let lang = if fr { "fr" } else { "en" };
        let dual =
            self.slots.is_some() && has(&terms, &["compare", "comparez", "contrast", "rapproche"]);
        if !dual && !explicit && !self.alignment.as_ref().is_some_and(|a| a.intent(lang, q).0) {
            return None;
        }
        let empty = || (missing_text(fr).to_owned(), 0);
        if dual {
            let suffix = tokens.clone().collect::<Vec<_>>();
            let (and, second, other) = match suffix.as_slice() {
                [and, article, second, other]
                    if matches!(article.to_lowercase().as_str(), "le" | "the") =>
                {
                    (*and, *second, *other)
                }
                [and, second, other] => (*and, *second, *other),
                _ => return Some(empty()),
            };
            if !matches!(and.to_lowercase().as_str(), "et" | "and")
                || !second.eq_ignore_ascii_case(prefix)
                || has(
                    &terms,
                    &[
                        "moins", "plus", "coût", "budget", "durée", "choisis", "meilleur",
                        "fastest", "choose", "cheapest", "cost", "faster", "better",
                    ],
                )
            {
                return Some(empty());
            }
            let compare = || {
                let one = self.plan(x, q, lang, name, cap)?;
                let two = self.plan(x, q, lang, other, cap.checked_sub(one.spent)?)?;
                compose::join(one, two, cap)
            };
            return Some(compare().unwrap_or_else(empty));
        }
        if tokens.any(|s| matches!(s.to_lowercase().as_str(), "projet" | "project")) {
            return Some(empty());
        }
        // Preserve the extractive briefing path for unstructured notes.
        if let Some(ids) = x.lists.get(&name.to_lowercase()) {
            if ids.len() > 512 {
                return Some(empty());
            }
            let recognized = self.aliases.iter().any(|(l, _, pattern)| {
                let head = pattern.replace('@', name);
                l == lang
                    && ids.keys().any(|id| {
                        let (doc, user) = body(&x.docs[id].text);
                        user != Some(false) && selector::phrases(doc).any(|s| s.starts_with(&head))
                    })
            });
            if !recognized && self.alignment.is_none() {
                return None;
            }
        }
        Some(
            self.plan(x, q, lang, name, cap)
                .map(compose::Plan::single)
                .unwrap_or_else(empty),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn demo() -> Writer {
        // One invalid high-probability path drops the topic reference.
        let mut m = Writer::default();
        for (role, token) in [("lead", "leads"), ("goal", "guides")] {
            for (a, b, t, n) in [
                ("^", "^", "$", 1),
                ("^", "$", token, 1),
                ("$", token, "@", 1),
                ("$", token, ".", 9),
                (token, "@", ".", 1),
                ("@", ".", "~", 1),
                (token, ".", "~", 1),
            ] {
                m.words
                    .entry(format!("en {role} {a} {b}"))
                    .or_default()
                    .insert(t.into(), n);
            }
        }
        m.aliases
            .push(("en".into(), "lead".into(), "Project @ is led by ".into()));
        m.aliases
            .push(("en".into(), "goal".into(), "Project @ is guided by ".into()));
        m.order.insert("R\ten\t*\tlead".into(), 1);
        m.order.insert("R\ten\tvision\tgoal".into(), 1);
        m
    }
    fn memory() -> Index {
        let mut x = Index::default();
        for s in [
            "Project Alpha is led by Léo.",
            "Project Beta is led by Lea.",
            "Project Alpha is guided by Noor.",
        ] {
            x.restore(frame(s, "OK", false)).unwrap()
        }
        x
    }
    #[test]
    fn invalid_greedy_path_is_ignored() {
        let mut m = demo();
        assert_eq!(
            m.render("en", "lead", "Vega", "Zoé").as_deref(),
            Some("Zoé leads Vega.")
        );
        m.words.remove("en lead leads @");
        assert_eq!(m.render("en", "lead", "Vega", "Zoé"), None);
    }
    #[test]
    fn learned_order_and_grounding() {
        let m = demo();
        let x = memory();
        let q = "Summarize project Alpha.";
        let (a, n) = m.report(&x, q, 1024).unwrap();
        assert_eq!(a, "Léo leads Alpha. [#0] Noor guides Alpha. [#2]");
        assert!(m
            .report(&x, "Summarize the vision for project Alpha.", 1024)
            .unwrap()
            .0
            .starts_with("Noor"));
        assert_eq!(m.report(&x, q, n).unwrap().0, a);
        assert_eq!(m.report(&x, q, n - 1).unwrap().0, "I don't know.");
        assert_eq!(
            m.report(&x, "Summarize the risks of project Alpha.", 1024)
                .unwrap()
                .0,
            "I don't know."
        );
    }
    #[test]
    fn unresolved_or_ambiguous_evidence_is_not_rendered() {
        let mut x = memory();
        let m = demo();
        x.restore(frame("Project Alpha is led by Finn.", "OK", false))
            .unwrap();
        assert_eq!(
            m.report(&x, "Summarize project Alpha.", 1024).unwrap().0,
            "I don't know."
        );
        assert_eq!(
            m.report(&x, "Summarize project Alpha and project Beta.", 1024)
                .unwrap()
                .0,
            "I don't know."
        );
        assert!(Writer::parse("SML13W01\nwrong\t1").is_err());
    }
    #[test]
    fn alternative_notes_are_checked_against_the_original_source() {
        let mut m = demo();
        let data = "fact|en|lead|[Mia] coordinates project @\nfact|en|goal|The target for @ is [a park]\nrequest|en|summary|overview\nrequest|en|goal|target\nrequest|en|date|schedule";
        let mut x = Index::default();
        for line in [
            "Lou Chen coordinates Astra.",
            "Max coordinates Astral.",
            "The target for Astra is a new library.",
        ] {
            x.restore(frame(line, "OK", false)).unwrap();
        }
        let q = "An overview starting with the target for project Astra?";
        assert!(m.report(&x, q, 1024).is_none());
        m.alignment = Some(flex::Alignment::fit(data));
        let (s, n) = m.report(&x, q, 1024).unwrap();
        assert_eq!(
            s,
            "a new library guides Astra. [#2] Lou Chen leads Astra. [#0]"
        );
        assert_eq!(m.report(&x, q, n - 1).unwrap().0, "I don't know.");
        assert_eq!(
            m.report(
                &x,
                "An overview including the schedule for project Astra?",
                1024
            )
            .unwrap()
            .0,
            "I don't know."
        );
        x.restore(frame("Project Astra is led by Pat.", "OK", false))
            .unwrap();
        assert_eq!(m.report(&x, q, 1024).unwrap().0, "I don't know.");
    }
    #[test]
    fn alternative_notes_fail_closed_on_unrecognized_corrections() {
        let mut m = demo();
        m.alignment = Some(flex::Alignment::fit(include_str!("flex13.txt")));
        let q = "Overview of project Alpha?";
        for note in [
            "Pat runs project Alpha.",
            "Nobody runs Alpha.",
            "Alpha has changed management.",
            "Dee might run Alpha.",
        ] {
            let mut x = memory();
            assert!(m.report(&x, q, 1024).unwrap().0.contains("Léo"));
            x.restore(frame(note, "OK", false)).unwrap();
            assert_eq!(m.report(&x, q, 1024).unwrap().0, "I don't know.");
        }
    }
    #[test]
    fn mixed_report_preserves_source_and_never_uses_a_quote_as_a_slot() {
        let mut m = demo();
        m.alignment = Some(flex::Alignment::fit(include_str!("flex13.txt")));
        m.roles = Some(roles::Roles::fit(include_str!("roles14.txt")));
        let mut x = memory();
        let q = "Summarize project Alpha.";
        x.restore(frame("For Alpha the handover is due in June.", "OK", false))
            .unwrap();
        let (s, bytes) = m.report(&x, q, 1024).unwrap();
        assert!(
            s.contains("Schedule — “For Alpha the handover is due in June.” [#3]"),
            "{s}"
        );
        assert!(s.contains("Léo leads Alpha. [#0]"));
        assert_eq!(m.report(&x, q, bytes - 1).unwrap().0, "I don't know.");
        x.restore(frame("Alpha has a release by September.", "OK", false))
            .unwrap();
        assert_eq!(m.report(&x, q, 1024).unwrap().0, "I don't know.");
    }
}

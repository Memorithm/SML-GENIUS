// Memory-based classification for statements that do not match an exact slot.
// Fit bilingual prototypes over word, word-pair and Unicode subword features.
// A winning label authorizes a quotation only, never slot substitution.
use super::{has, norm};
use std::collections::{BTreeMap, BTreeSet};
struct Example {
    lang: &'static str,
    role: &'static str,
    features: BTreeSet<String>,
}
pub(super) struct Roles {
    rows: Vec<Example>,
    weight: BTreeMap<String, f32>,
    titles: BTreeMap<(&'static str, &'static str), &'static str>,
}
fn features(s: &str) -> BTreeSet<String> {
    let s = norm(s);
    let mut keys = BTreeSet::new();
    let mut previous = "";
    for w in s.split_whitespace() {
        if w.chars().all(|c| c.is_ascii_digit()) {
            keys.insert("w#".into());
            continue;
        }
        if matches!(
            w,
            "le" | "la"
                | "les"
                | "de"
                | "des"
                | "du"
                | "un"
                | "une"
                | "ce"
                | "au"
                | "en"
                | "à"
                | "qui"
                | "que"
                | "se"
                | "a"
                | "est"
                | "sont"
                | "nous"
                | "notre"
                | "leur"
                | "pour"
                | "sur"
                | "dans"
                | "par"
                | "the"
                | "an"
                | "we"
                | "i"
                | "on"
                | "our"
                | "us"
                | "to"
                | "is"
                | "it"
                | "of"
                | "by"
                | "in"
                | "at"
                | "has"
                | "and"
                | "for"
                | "with"
                | "will"
                | "projet"
                | "project"
        ) {
            continue;
        }
        if w.chars().count() < 3 {
            continue;
        }
        keys.insert(format!("w{w}"));
        if !previous.is_empty() {
            keys.insert(format!("b{previous} {w}"));
        }
        previous = w;
        let chars = format!("_{w}_").chars().collect::<Vec<_>>();
        for gram in chars.windows(4) {
            keys.insert(format!("g{}", gram.iter().collect::<String>()));
        }
    }
    keys
}
impl Roles {
    pub(super) fn fit(data: &'static str) -> Self {
        let mut rows = vec![];
        let mut titles = BTreeMap::new();
        let mut freq = BTreeMap::new();
        for row in data
            .lines()
            .filter(|s| !s.starts_with('#') && !s.is_empty())
        {
            let mut fields = row.split('|');
            let lang = fields.next().unwrap();
            let role = fields.next().unwrap();
            titles.insert((lang, role), fields.next().unwrap());
            for text in fields {
                let features = features(text);
                for k in &features {
                    *freq.entry(k.clone()).or_insert(0usize) += 1;
                }
                rows.push(Example {
                    lang,
                    role,
                    features,
                });
            }
        }
        let weight = freq
            .into_iter()
            .map(|(k, f)| {
                let scale = if k.starts_with('g') { 0.19 } else { 1.0 };
                (k, scale * ((rows.len() + 1) as f32 / (f + 1) as f32).ln())
            })
            .collect();
        Self {
            rows,
            weight,
            titles,
        }
    }
    pub(super) fn title(&self, lang: &str, role: &str) -> Option<&str> {
        self.titles
            .iter()
            .find(|((l, r), _)| *l == lang && *r == role)
            .map(|(_, t)| *t)
    }
    pub(super) fn classify(&self, lang: &str, name: &str, s: &str) -> Option<&'static str> {
        if s.len() > 256
            || s.contains(['[', ']', '@', '$', '?', '!'])
            || s.split(|c: char| !c.is_alphanumeric())
                .filter(|w| *w == name)
                .count()
                != 1
        {
            return None;
        }
        let clean = s
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| *w != name)
            .collect::<Vec<_>>()
            .join(" ");
        if has(
            &norm(&clean),
            &[
                "annule",
                "annulée",
                "retire",
                "remplace",
                "démissionné",
                "changé",
                "modifiée",
                "correction",
                "resigned",
                "changed",
                "retired",
                "replaced",
                "obsolete",
                "instead",
                "retracted",
                "delayed",
                "cancelled",
                "canceled",
                "possibly",
                "revised",
                "ignore",
                "oublie",
                "rumeur",
                "semble",
                "aurait",
                "pourrait",
            ],
        ) {
            return None;
        }
        let q = features(&clean);
        let mass = |v: &BTreeSet<String>| {
            v.iter()
                .map(|k| {
                    self.weight
                        .get(k)
                        .copied()
                        .unwrap_or(if k.starts_with('g') { 0.6 } else { 2. })
                })
                .sum::<f32>()
        };
        let total = mass(&q);
        let mut votes = BTreeMap::<&'static str, f32>::new();
        for row in &self.rows {
            if row.lang != lang {
                continue;
            }
            let mut same = 0.;
            let mut whole = false;
            for key in q.intersection(&row.features) {
                whole |= !key.starts_with('g');
                same += self.weight[key];
            }
            if !whole && same < 3.0 {
                continue;
            }
            let score = same / (total * mass(&row.features)).max(1.).sqrt();
            let best = votes.entry(row.role).or_default();
            *best = best.max(score);
        }
        let mut choices = votes.into_iter().collect::<Vec<_>>();
        choices.sort_by(|x, y| y.1.total_cmp(&x.1));
        let &(role, top) = choices.first()?;
        if role == "reject" || top < 0.205 || choices.get(1).is_some_and(|x| top - x.1 < 0.075) {
            return None;
        }
        Some(role)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ambiguous_notes_and_retractions_are_rejected() {
        let roles = Roles::fit(include_str!("roles14.txt"));
        for text in [
            "Thym est autour de nous.",
            "Thym a changé de direction.",
            "Mila quitte la direction de Thym après avoir démissionné.",
            "La livraison de Thym est annulée.",
            "Thym et Thym sont liés.",
            "La livraison de Thym est fixée au 17 avril [#15].",
        ] {
            assert_eq!(roles.classify("fr", "Thym", text), None);
        }
        assert_eq!(
            roles.classify("en", "Sage", "Sage has changed management."),
            None
        );
    }
    #[test]
    fn equal_votes_are_not_resolved_by_label_order() {
        let roles=Roles::fit("en|lead|Lead|word example\nen|place|Site|word example\nen|reject|Other|a different statement");
        assert_eq!(roles.classify("en", "Cedar", "Cedar word example."), None);
    }
}

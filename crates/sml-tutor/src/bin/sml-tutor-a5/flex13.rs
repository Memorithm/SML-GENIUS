// Example-based bilingual alignment. Fit only when the explicit chat option is used.
// Keep both sides of the labeled slot. A stem or a bare entity is never sufficient
// to justify a value. The final slice still points into the original witness.
use super::norm;

struct Frame {
    lang: &'static str,
    role: &'static str,
    left: Vec<String>,
    right: Vec<String>,
}
#[derive(Default)]
pub(super) struct Alignment {
    frames: Vec<Frame>,
    cues: Vec<(&'static str, &'static str, String)>,
}

fn parts(s: &str) -> Vec<(usize, usize)> {
    let mut bounds = vec![];
    let mut begin = None;
    for (i, c) in s.char_indices() {
        if c.is_alphanumeric() {
            begin.get_or_insert(i);
        } else if let Some(start) = begin.take() {
            bounds.push((start, i));
        }
    }
    if let Some(start) = begin {
        bounds.push((start, s.len()));
    }
    bounds
}

// The same determiner transformation is used for fitted frames and observations.
// Only contract a label immediately before the exact project token.
fn topic_prefix(terms: &mut Vec<String>) {
    if !matches!(terms.last().map(String::as_str), Some("project" | "projet")) {
        return;
    }
    terms.pop();
    match terms.last().map(String::as_str) {
        Some("le" | "the") => {
            terms.pop();
        }
        Some("du") => {
            *terms.last_mut().unwrap() = "de".into();
        }
        Some("au") => {
            *terms.last_mut().unwrap() = "à".into();
        }
        _ => (),
    }
}
fn frame_side(s: &str) -> Vec<String> {
    let mut terms = Vec::new();
    for token in norm(&s.replace('@', "smltopic")).split_whitespace() {
        if token == "smltopic" {
            topic_prefix(&mut terms);
        }
        terms.push(String::from(token));
    }
    terms
}

fn equivalent(a: &str, b: &str) -> bool {
    const GROUPS: &[&[&str]] = &[
        &[
            "ambition",
            "mission",
            "raison",
            "vocation",
            "finalité",
            "intention",
        ],
        &["souhaitons", "voulons", "espérons", "entendons"],
        &["est", "reste", "demeure"],
        &[
            "remise",
            "sortie",
            "livraison",
            "ouverture",
            "inauguration",
            "parution",
        ],
        &["prévue", "programmée", "fixée", "attendue", "annoncée"],
        &["frein", "obstacle", "blocage"],
        &["freine", "ralentit", "bloque", "retarde"],
        &["manettes", "commandes"],
        &["dirige", "supervise", "pilote", "coordonne", "chapeaute"],
        &["mission", "purpose", "aim", "goal", "objective"],
        &[
            "launch", "release", "rollout", "delivery", "handover", "opening",
        ],
        &["scheduled", "planned", "set", "expected"],
        &["greatest", "biggest", "main", "primary"],
        &["hurdle", "obstacle", "obstruction"],
        &["leads", "manages", "runs", "heads", "oversees"],
        &["designed", "meant", "intended"],
    ];
    GROUPS
        .iter()
        .any(|set| set.contains(&a) && set.contains(&b))
}
impl Alignment {
    // Align familiar relation words even when the subject has moved or
    // an optional modifier was inserted. Omitted words must not be part
    // of the returned value. Ties across two different extractions fail.
    pub(super) fn transfer<'a>(
        &self,
        lang: &str,
        name: &str,
        s: &'a str,
    ) -> Option<(&'static str, &'a str)> {
        if s.len() > 512 || s.contains(['[', ']', '@', '$', '?', '!']) {
            return None;
        }
        let parts = parts(s);
        let mut tokens = vec![];
        let mut offsets = vec![];
        let mut topic = 0;
        for (i, (a, b)) in parts.iter().copied().enumerate() {
            let w = &s[a..b];
            let mut word = w.to_lowercase();
            if word == "smltopic" {
                return None;
            }
            if name == w {
                topic += 1;
                topic_prefix(&mut tokens);
                offsets.truncate(tokens.len());
                word = "smltopic".into();
            } else if matches!(
                word.as_str(),
                "actuellement"
                    | "désormais"
                    | "directement"
                    | "personnellement"
                    | "personally"
                    | "currently"
                    | "now"
                    | "directly"
            ) || i < 2
                && matches!(word.as_str(), "moving" | "forward")
                && s.to_lowercase().starts_with("moving forward,")
            {
                continue;
            }
            tokens.push(word);
            offsets.push((a, b));
        }
        if topic != 1 {
            return None;
        }
        let mut best = None;
        let mut high = 0;
        let mut ambiguous = false;
        for f in &self.frames {
            let l = f.left.len();
            let r = f.right.len();
            if lang != f.lang || l + r >= tokens.len() {
                continue;
            }
            let compare = |known: &[String], got: &[String]| -> Option<usize> {
                let mut cost = 0;
                for (a, b) in known.iter().zip(got) {
                    if a == b {
                        continue;
                    }
                    if !equivalent(a, b) {
                        return None;
                    }
                    cost += 1;
                }
                Some(cost)
            };
            let Some(left) = compare(&f.left, &tokens[..l]) else {
                continue;
            };
            let Some(right) = compare(&f.right, &tokens[tokens.len() - r..]) else {
                continue;
            };
            if left + right > 2 {
                continue;
            }
            let matched = 2 * (l + r) - left - right;
            let value = s[offsets[l].0..offsets[tokens.len() - r - 1].1].trim();
            if value.len() > 160
                || value.contains([';', ':'])
                || norm(value)
                    .split_whitespace()
                    .any(|w| w == name.to_lowercase())
            {
                continue;
            }
            if f.role == "lead"
                && (!value.starts_with(char::is_uppercase) || value.split_whitespace().count() > 5)
            {
                continue;
            }
            if f.role == "date" && !value.chars().any(|c| c.is_ascii_digit()) {
                continue;
            }
            let found = (f.role, value);
            if matched > high {
                high = matched;
                best = Some(found);
                ambiguous = false
            } else if matched == high && best != Some(found) {
                ambiguous = true
            }
        }
        if ambiguous {
            None
        } else {
            best
        }
    }

    pub(super) fn fit(data: &'static str) -> Self {
        let mut model = Self::default();
        for row in data
            .lines()
            .filter(|s| !s.starts_with('#') && !s.is_empty())
        {
            let mut fields = row.split('|');
            let kind = fields.next().unwrap();
            let lang = fields.next().unwrap();
            let role = fields.next().unwrap();
            let text = fields.next().unwrap();
            assert!(fields.next().is_none());
            match kind {
                "fact" => {
                    let (l, tail) = text.split_once('[').unwrap();
                    let (v, r) = tail.split_once(']').unwrap();
                    assert!(!v.is_empty() && !v.contains('@') && text.matches('@').count() == 1);
                    model.frames.push(Frame {
                        lang,
                        role,
                        left: frame_side(l),
                        right: frame_side(r),
                    });
                }
                "request" => model.cues.push((lang, role, format!(" {} ", norm(text)))),
                _ => unreachable!("invalid built-in alignment sample"),
            }
        }
        model
    }

    pub(super) fn intent(&self, lang: &str, request: &str) -> (bool, Option<&'static str>) {
        let s = format!(" {} ", norm(request));
        let mut summary = false;
        let mut best = None;
        for (l, role, cue) in &self.cues {
            if *l != lang {
                continue;
            }
            if let Some(pos) = s.find(cue) {
                if *role == "summary" {
                    summary = true;
                } else if best.is_none_or(|(p, _)| pos < p) {
                    best = Some((pos, *role));
                }
            }
        }
        (summary, best.map(|(_, role)| role))
    }

    pub(super) fn extract<'a>(
        &self,
        lang: &str,
        name: &str,
        s: &'a str,
    ) -> Option<(&'static str, &'a str)> {
        if s.len() > 1024 || s.contains(['[', ']', '@', '$', '?', '!']) {
            return None;
        }
        let bounds = parts(s);
        let mut spans = Vec::new();
        let mut terms = Vec::new();
        let mut seen = false;
        for (l, r) in bounds {
            let w = &s[l..r];
            let t = w.to_lowercase();
            if t == "smltopic" {
                return None;
            }
            if w == name {
                if seen {
                    return None;
                }
                seen = true;
                topic_prefix(&mut terms);
                spans.truncate(terms.len());
                terms.push("smltopic".into());
            } else {
                terms.push(t);
            }
            spans.push((l, r));
        }
        if !seen {
            return None;
        }
        let mut best = None;
        for f in &self.frames {
            let l = f.left.len();
            let r = f.right.len();
            if f.lang != lang
                || l + r >= terms.len()
                || !terms.starts_with(&f.left)
                || !terms.ends_with(&f.right)
            {
                continue;
            }
            let value = s[spans[l].0..spans[terms.len() - r - 1].1].trim();
            if best.is_some_and(|prev| prev != (f.role, value)) {
                return None;
            }
            best = Some((f.role, value));
        }
        best
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transferred_values_keep_unicode_and_subject() {
        let m = Alignment::fit(include_str!("frames15.txt"));
        assert_eq!(
            m.transfer("fr", "Lune", "Édith supervise actuellement Lune."),
            Some(("lead", "Édith"))
        );
        assert_eq!(
            m.transfer("en", "Cave", "Cave is intended to lower emissions."),
            Some(("goal", "lower emissions"))
        );
        assert!(m.transfer("fr", "Lune", "Édith supervise Lunes.").is_none());
        assert!(m
            .transfer("fr", "Lune", "Édith supervise Lune et Lune.")
            .is_none());
        assert!(m
            .transfer(
                "fr",
                "Lune",
                "La remise de Lune est attendue le mardi [#3]."
            )
            .is_none());
    }
    #[test]
    fn contractions_are_local_to_the_bound_topic() {
        let m=Alignment::fit("fact|fr|lead|La direction du projet @ revient à [Yann]\nfact|fr|goal|Avec le projet @ nous voulons [gagner en qualité]");
        for (text, expected) in [
            ("La direction de Azur revient à Loïc.", "Loïc"),
            ("La direction du projet Azur revient à Loïc.", "Loïc"),
            (
                "Avec Azur, nous voulons augmenter le débit.",
                "augmenter le débit",
            ),
            (
                "Avec le projet Azur nous voulons agrandir le projet voisin.",
                "agrandir le projet voisin",
            ),
        ] {
            assert_eq!(m.extract("fr", "Azur", text).unwrap().1, expected);
        }
    }
    #[test]
    fn learns_both_boundaries_and_retains_unicode() {
        let m=Alignment::fit("fact|fr|lead|[Lola] coordonne le projet @\nfact|fr|date|Nous livrerons @ le [3 juillet]\nfact|en|goal|We aim to [cut costs] with @");
        assert_eq!(
            m.extract("fr", "Écho", "Hélène Martin coordonne le projet Écho."),
            Some(("lead", "Hélène Martin"))
        );
        assert_eq!(
            m.extract("fr", "Azur", "Nous livrerons Azur le 7 août."),
            Some(("date", "7 août"))
        );
        assert_eq!(
            m.extract("en", "Delta", "We aim to improve water quality with Delta."),
            Some(("goal", "improve water quality"))
        );
        assert_eq!(
            m.extract("fr", "Az", "Nous livrerons Azur le 1 juin."),
            None
        );
        assert_eq!(m.extract("fr", "Azur", "Nous livrerons Azur le."), None);
        assert_eq!(
            m.extract("fr", "Azur", "A coordonne Azur et B coordonne Azur."),
            None
        );
    }
    #[test]
    fn scoped_requests_require_a_summary_cue() {
        let m = Alignment::fit(include_str!("flex13.txt"));
        assert_eq!(
            m.intent("fr", "Qui pilote le projet Delta ?"),
            (false, Some("lead"))
        );
        assert_eq!(
            m.intent("fr", "Une vue d’ensemble avec les échéances puis le but"),
            (true, Some("date"))
        );
        assert_eq!(
            m.intent("en", "The purpose first, then a roundup"),
            (true, Some("goal"))
        );
    }
}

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

impl Alignment {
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

//! An explicit request about a quoted utterance, never a date of an
//! event described in that utterance. The journal must be an admitted
//! A9-style history. Resolve all candidate turns or decline the request.
use super::*;
use sml_tutor::ccos::chronology::{Chronology, Clock};

#[derive(PartialEq)]
enum Order {
    Only,
    First,
    Last,
}
pub(super) struct Request {
    phrase: Vec<String>,
    order: Order,
    fr: bool,
    blocked: bool,
}
impl Request {
    pub(super) fn parse(t: &Chronology, q: &str) -> Option<Self> {
        if q.len() > 512 {
            return None;
        }
        let query = q
            .trim()
            .trim_end_matches('?')
            .trim_end()
            .to_lowercase()
            .replace('’', "'");
        let (mut tail, fr) = [
            ("when did i ", false),
            ("what date did i ", false),
            ("on what date did i ", false),
            ("on which date did i ", false),
            ("on which day did i ", false),
            ("what day did i ", false),
            ("quand ai-je ", true),
            ("à quelle date ai-je ", true),
            ("quel jour ai-je ", true),
            ("à quelle date j'ai ", true),
            ("quand est-ce que j'ai ", true),
        ]
        .into_iter()
        .find_map(|(p, fr)| query.strip_prefix(p).map(|s| (s, fr)))?;
        let mut order = Order::Only;
        for (prefix, mode) in [("first ", Order::First), ("last ", Order::Last)] {
            if let Some(after) = tail.strip_prefix(prefix) {
                tail = after;
                order = mode;
                break;
            }
        }
        let (cue, mut rest) = tail.split_once(' ')?;
        if t.clock(cue) != Some(Clock::Recording) {
            return None;
        }
        for (suffix, mode) in [
            (" pour la première fois", Order::First),
            (" pour la dernière fois", Order::Last),
            (" for the first time", Order::First),
            (" for the last time", Order::Last),
        ] {
            if let Some(before) = rest.strip_suffix(suffix) {
                if order != Order::Only {
                    return None;
                }
                order = mode;
                rest = before;
                break;
            }
        }
        let descriptor = [
            "le mot ",
            "le terme ",
            "la formule ",
            "l'expression ",
            "the term ",
            "the phrase ",
            "the word ",
            "the expression ",
        ]
        .iter()
        .find_map(|s| rest.strip_prefix(s));
        // "use" alone can refer to an action performed on a named object.
        if descriptor.is_none() && matches!(cue, "use" | "used" | "utilisé" | "employé") {
            return None;
        }
        let quoted = descriptor.unwrap_or(rest).trim();
        let target = [('«', '»'), ('“', '”'), ('"', '"'), ('\'', '\'')]
            .into_iter()
            .find_map(|(l, r)| quoted.strip_prefix(l)?.strip_suffix(r))
            .or_else(|| descriptor.filter(|s| s.chars().all(char::is_alphabetic)))?;
        let raw = target.trim();
        if raw.is_empty()
            || raw.len() > 100
            || !raw.chars().all(|c| c.is_alphanumeric() || c == ' ')
        {
            return None;
        }
        let phrase: Vec<_> = words(raw).collect();
        if phrase.is_empty() || phrase.len() > 6 || !phrase.iter().any(|w| w.chars().count() >= 3) {
            return None;
        }
        Some(Self {
            phrase,
            order,
            fr,
            blocked: false,
        })
    }

    fn candidates(&self, a: &Archive, profile: &facets::Profile) -> Option<Vec<usize>> {
        // Never consult a different scope or re-introduce a filtered version.
        if !profile.implicit()
            || !a.edges.is_empty()
            || a.pages.iter().any(|p| p.meta.claim < 1 << 63)
        {
            return None;
        }
        let lists = self
            .phrase
            .iter()
            .map(|w| a.postings.get(w))
            .collect::<Option<Vec<_>>>()?;
        let rare = lists.iter().min_by_key(|x| x.len())?;
        if rare.len() > 4096 {
            return None;
        }
        let mut bytes = 0;
        let mut ids = Vec::new();
        for &(i, _) in rare.iter() {
            let p = &a.pages[i];
            if !a.pages[p.turn_start].user_turn {
                continue;
            }
            // Only a complete, unfragmented utterance can prove a match.
            if i != p.turn_start || a.pages.get(i + 1).is_some_and(|n| n.turn_start == i) {
                return None;
            }
            if !lists
                .iter()
                .all(|l| l.binary_search_by_key(&i, |&(k, _)| k).is_ok())
            {
                continue;
            }
            bytes += p.size;
            if bytes > profile.budget || ids.len() == 16 {
                return None;
            }
            ids.push(i);
        }
        (!ids.is_empty()).then_some(ids)
    }
    pub(super) fn restrict(
        &mut self,
        a: &Archive,
        pick: &mut Selection,
        profile: &facets::Profile,
    ) {
        if let Some(ids) = self.candidates(a, profile) {
            pick.ids = ids;
        } else {
            self.blocked = true;
            pick.ids.clear();
        }
    }
    fn resolve(&self, x: &Index) -> Option<String> {
        if self.blocked {
            return None;
        }
        let mut dates = BTreeMap::new();
        let literal = self.phrase.join(" ");
        for (&id, doc) in &x.docs {
            let mut fields = doc.text.splitn(5, ' ');
            let date = fields.next()?;
            let weekday = fields.next()?;
            let time = fields.next()?;
            let role = fields.next()?;
            if role != "user" {
                continue;
            }
            // The inverted index is a candidate filter. A quoted phrase
            // cannot be reconstructed across punctuation or sentences.
            let content = fields
                .next()?
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase();
            if !content.match_indices(&literal).any(|(start, hit)| {
                !content[..start]
                    .chars()
                    .next_back()
                    .is_some_and(char::is_alphanumeric)
                    && !content[start + hit.len()..]
                        .chars()
                        .next()
                        .is_some_and(char::is_alphanumeric)
            }) {
                continue;
            }
            let iso = date.replace('/', "-");
            let d = a11::recording_day(&iso)?;
            let expected = [
                "(Mon)", "(Tue)", "(Wed)", "(Thu)", "(Fri)", "(Sat)", "(Sun)",
            ][(d as usize - 1) % 7];
            let (h, m) = time.split_once(':')?;
            if weekday != expected
                || h.len() != 2
                || m.len() != 2
                || !h.bytes().chain(m.bytes()).all(|b| b.is_ascii_digit())
                || h.parse::<u8>().ok()? > 23
                || m.parse::<u8>().ok()? > 59
            {
                return None;
            }
            dates.entry(iso).or_insert(id);
        }
        if self.order == Order::Only && dates.len() != 1 {
            return None;
        }
        let (d, id) = if self.order == Order::Last {
            dates.last_key_value()?
        } else {
            dates.first_key_value()?
        };
        Some(format!("{d} [#{id}]"))
    }
    pub(super) fn answer(&self, x: &Index) -> String {
        self.resolve(x).unwrap_or_else(|| {
            if self.fr {
                "Je ne sais pas."
            } else {
                "I don't know."
            }
            .to_owned()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ask(question: &str, rows: &[&str], budget: usize) -> Option<String> {
        let mut r = Request::parse(&Chronology::profile().unwrap(), question)?;
        let mut a = Archive::default();
        for (i, s) in rows.iter().enumerate() {
            a.append("M", &i.to_string(), s, 0).unwrap();
        }
        let mut p = Selection::default();
        let profile = facets::Profile::new("e", 2, budget).unwrap();
        r.restrict(&a, &mut p, &profile);
        let mut x = Index::default();
        for i in p.ids {
            x.restore(frame(rows[i], "OK", false)).unwrap();
        }
        Some(r.answer(&x))
    }
    const Q: &str = "On what date did I use the word “saffron”?";
    const ONE: &str = "2024/03/01 (Fri) 18:01 user I bought saffron on May 18, 2021.";
    const TWO: &str = "2024/02/29 (Thu) 12:45 user Saffron tea.";
    #[test]
    fn header_is_never_an_event_date() {
        assert_eq!(ask(Q, &[ONE], 1024).unwrap(), "2024-03-01 [#0]");
        assert_eq!(ask("When did I buy saffron?", &[ONE], 1024), None);
        assert_eq!(ask("When did I use “saffron”?", &[ONE], 1024), None);
        assert_eq!(
            ask("Quel jour ai-je écrit « saffron tea » ?", &[ONE, TWO], 1024).unwrap(),
            "2024-02-29 [#0]"
        );
        assert_eq!(
            ask("Quand ai-je écrit « tea saffron » ?", &[TWO], 1024).unwrap(),
            "Je ne sais pas."
        );
    }
    #[test]
    fn ambiguous_hidden_or_invalid_history_is_not_a_proof() {
        let phrase = "When did I first mention “saffron tea”?";
        assert_eq!(ask(phrase, &[TWO], 1024).unwrap(), "2024-02-29 [#0]");
        assert_eq!(
            ask(phrase, &["2024/03/01 (Fri) 12:45 user Saffron. Tea."], 1024).unwrap(),
            "I don't know."
        );
        for raw in [
            "2024/03/01 (Fri) 18:01 assistant You wrote saffron.",
            "2024/03/01 (Fri) 18:01 user Saffrons.",
            "2024/03/01 (Sat) 18:01 user saffron.",
            "2024/03/01 (Fri) 18:67 user saffron.",
            "2023/02/29 (Thu) 12:30 user saffron.",
        ] {
            assert_eq!(ask(Q, &[raw], 1024).unwrap(), "I don't know.");
        }
        assert_eq!(ask(Q, &[ONE, TWO], 1024).unwrap(), "I don't know.");
        let first = "When did I first mention “saffron”?";
        assert_eq!(ask(first, &[ONE, TWO], ONE.len()).unwrap(), "I don't know.");
        assert_eq!(ask(first, &[ONE, TWO], 1024).unwrap(), "2024-02-29 [#1]");
        assert_eq!(
            ask(
                "Quand ai-je cité « saffron » pour la dernière fois ?",
                &[ONE, TWO],
                1024
            )
            .unwrap(),
            "2024-03-01 [#0]"
        );
        let long = format!("{ONE} {}", "more ".repeat(110));
        assert_eq!(ask(first, &[&long, TWO], 1024).unwrap(), "I don't know.");
    }
}

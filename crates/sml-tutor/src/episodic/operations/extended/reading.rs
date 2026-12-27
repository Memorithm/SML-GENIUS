//! Per-prediction lexical and numeric observations. Nothing survives the
//! question, and no label, proposed program or answer enters this object.
use super::{ground, scan, text};
use std::cell::OnceCell;

#[derive(Default)]
pub(super) struct Reading<'a> {
    q: &'a str,
    p: &'a str,
    spans: OnceCell<Vec<(usize, usize)>>,
    question: OnceCell<Vec<text::Token>>,
    passage: OnceCell<Vec<text::Token>>,
    question_words: OnceCell<String>,
    passage_words: OnceCell<String>,
    // The question may be normalized differently by different routes.
    // Never share an interpretation of decimal commas across locales.
    numbers: [OnceCell<Option<Numbers>>; 2],
}

pub(super) struct Numbers {
    pub hits: Vec<scan::Hit>,
    pub passage_count: usize,
    pub supported: bool,
}

fn words(tokens: &[text::Token]) -> String {
    tokens
        .iter()
        .map(|t| t.lower.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

impl<'a> Reading<'a> {
    pub fn new(q: &'a str, p: &'a str) -> Self {
        Self {
            q,
            p,
            ..Self::default()
        }
    }
    pub fn sources(&self) -> (&'a str, &'a str) {
        (self.q, self.p)
    }
    pub fn spans(&self) -> &[(usize, usize)] {
        self.spans.get_or_init(|| text::sentences(self.p))
    }
    pub fn question_tokens(&self) -> &[text::Token] {
        self.question.get_or_init(|| text::tokenize(self.q))
    }
    pub fn passage_tokens(&self) -> &[text::Token] {
        self.passage.get_or_init(|| text::tokenize(self.p))
    }
    pub fn question_words(&self) -> &str {
        self.question_words
            .get_or_init(|| words(self.question_tokens()))
    }
    pub fn passage_words(&self) -> &str {
        self.passage_words
            .get_or_init(|| words(self.passage_tokens()))
    }
    pub fn numbers(&self, fr: bool) -> Option<&Numbers> {
        self.numbers[usize::from(fr)]
            .get_or_init(|| self.parse(fr))
            .as_ref()
    }
    fn parse(&self, fr: bool) -> Option<Numbers> {
        let mut hits = Vec::new();
        for (i, &(l, r)) in self.spans().iter().enumerate() {
            scan::scan(&self.p[l..r], Some(i), fr, &mut hits)?
        }
        let passage_count = hits.len();
        if passage_count == 0 {
            return None;
        }
        scan::scan(self.q, None, fr, &mut hits)?;
        let supported = ground::supported(
            self.question_tokens(),
            self.p,
            &hits,
            self.spans(),
            self.passage_tokens(),
        );
        Some(Numbers {
            hits,
            passage_count,
            supported,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::episodic::operations::extended::number::N;

    #[test]
    fn one_scan_per_locale_and_per_prediction() {
        let q = "How many meters are in the race?";
        let p = "The race covers 1,250 meters. Another leg covers 20 meters.";
        let input = Reading::new(q, p);
        assert!(input.numbers.iter().all(|n| n.get().is_none()));
        let en = input.numbers(false).unwrap();
        assert_eq!(en.hits[0].n, N::int(1250));
        assert_eq!(en.passage_count, 2);
        assert!(std::ptr::eq(en, input.numbers(false).unwrap()));
        assert!(input.numbers[1].get().is_none());
        let fr = input.numbers(true).unwrap();
        assert_eq!(fr.hits[0].n, N::new(5, 4).unwrap());
        assert!(!std::ptr::eq(en, fr));
        let next = Reading::new(q, p);
        assert!(next.numbers.iter().all(|n| n.get().is_none()));
        assert_eq!(next.numbers(true).unwrap().hits[0].n, fr.hits[0].n);
        assert_eq!(next.numbers(false).unwrap().hits[0].n, en.hits[0].n);
    }

    #[test]
    fn offsets_stay_local_and_question_evidence_is_separate() {
        let q = "Combien de mètres en 3 jours ?";
        let p = "Élise marche 12 mètres. À midi elle court 5 mètres.";
        let input = Reading::new(q, p);
        let facts = input.numbers(true).unwrap();
        assert_eq!((facts.passage_count, facts.hits.len()), (2, 3));
        assert_eq!(facts.hits[2].sid, None);
        for (h, raw) in facts.hits.iter().zip(["12", "5", "3"]) {
            let src = if let Some(i) = h.sid {
                let (l, r) = input.spans()[i];
                &p[l..r]
            } else {
                q
            };
            assert_eq!(src.get(h.range.clone()), Some(raw));
        }
        assert_eq!(input.question_words(), "combien de mètres en 3 jours");
        assert_eq!(input.passage_tokens(), text::tokenize(p));
    }

    #[test]
    fn failed_scan_does_not_contribute_partial_facts() {
        let input = Reading::new("How many cats are there?", "There are no cats.");
        assert!(input.numbers(false).is_none());
        assert!(matches!(input.numbers[0].get(), Some(None)));
        let good = Reading::new(input.q, "There are 6 cats.");
        assert_eq!(good.numbers(false).unwrap().hits[0].n, N::int(6));
        let other = Reading::new("How many dogs are there?", good.p);
        assert!(!other.numbers(false).unwrap().supported);
        assert!(good.numbers(false).unwrap().supported);
    }
}

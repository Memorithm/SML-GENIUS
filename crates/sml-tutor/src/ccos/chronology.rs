//! Offline SML-Tutor lessons. Infer the clock selected by a linguistic cue
//! from disjoint, labelled day numbers. No observations from inference.
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Clock {
    Recording,
    Event,
    Difference,
}
impl Clock {
    fn value(self, message: u32, occurrence: u32) -> Option<u32> {
        match self {
            Self::Recording => Some(message),
            Self::Event => Some(occurrence),
            Self::Difference => message.checked_sub(occurrence),
        }
    }
}

type Example<'a> = (&'a str, u32, u32, u32);
#[derive(Default, Debug, PartialEq, Eq, Clone)]
pub struct Chronology(BTreeMap<String, Clock>);

impl Chronology {
    pub fn clock(&self, cue: &str) -> Option<Clock> {
        self.0.get(cue).copied()
    }
    fn rehearse(&mut self, train: &[Example<'_>], held: &[Example<'_>]) -> bool {
        let mut next = self.clone();
        let mut pending = BTreeSet::new();
        let mut seen = BTreeSet::new();
        for &(cue, a, b, label) in train {
            if cue.is_empty()
                || !cue.chars().all(char::is_alphabetic)
                || b == 0
                || a <= b
                || !seen.insert((cue, a, b))
            {
                return false;
            }
            let mut matching = [Clock::Recording, Clock::Event, Clock::Difference]
                .into_iter()
                .filter(|x| x.value(a, b) == Some(label));
            let Some(rule) = matching.next() else {
                return false;
            };
            if matching.next().is_some()
                || next
                    .0
                    .insert(cue.into(), rule)
                    .is_some_and(|prior| prior != rule)
            {
                return false;
            }
            pending.insert(cue);
        }
        for &(cue, a, b, label) in held {
            if b == 0
                || a <= b
                || b == a - b
                || !seen.insert((cue, a, b))
                || next.clock(cue).and_then(|op| op.value(a, b)) != Some(label)
            {
                return false;
            }
            pending.remove(cue);
        }
        if train.is_empty() || !pending.is_empty() {
            return false;
        }
        *self = next;
        true
    }
    pub fn profile() -> Result<Self, &'static str> {
        let mut tutor = Self::default();
        for (cues,train,check) in [
            ("mention mentionné write écrit type tapé use used utilisé employé utter prononcé say dit citer cité",53,101),
            ("send envoyé receive reçu order commandé start commencé finish terminé open ouvert close fermé",41,96),
            ("after après before avant between entre",12,5),
        ] {
            let lesson=|a,b,target| cues.split_whitespace().map(|cue|(cue,a,b,target)).collect::<Vec<_>>();
            if !tutor.rehearse(&lesson(53,41,train), &lesson(101,96,check)) {
                return Err("unreviewed clock");
            }
        }
        Ok(tutor)
    }
    pub(super) fn manifest(&self) -> String {
        let mut text = String::from("time-v1\nimplicit=protect\nactivation=off\n");
        for (k, c) in &self.0 {
            text.push_str(&format!("{k}={c:?}\n"));
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_control_or_overwrite_does_not_change_any_clock() {
        let mut t = Chronology::profile().unwrap();
        let prior = t.clone();
        assert!(!t.rehearse(&[("say", 40, 29, 29)], &[("say", 60, 20, 20)]));
        assert!(!t.rehearse(&[("note", 25, 23, 25)], &[("note", 25, 23, 25)]));
        assert!(!t.rehearse(&[("note", 25, 23, 25)], &[("note", 100, 80, 80)]));
        assert!(!t.rehearse(&[("note", 60, 30, 30)], &[("note", 100, 80, 80)]));
        assert!(!t.rehearse(
            &[("note", 52, 30, 30), ("new", 20, 15, 15)],
            &[("note", 50, 39, 39)]
        ));
        assert_eq!(t, prior);
        assert_eq!(t.clock("mentionné"), Some(Clock::Recording));
        assert_eq!(t.clock("reçu"), Some(Clock::Event));
        assert_eq!(t.clock("after"), Some(Clock::Difference));
        assert_eq!(t.clock("new"), None);
    }
}

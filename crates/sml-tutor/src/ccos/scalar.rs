//! SML-Tutor micro-lessons for an admitted, ordered procedure. The candidates
//! are deliberately finite: unsigned checked arithmetic on supplied facts.
//! No expressions, code, I/O, global updates or learning from a user question.
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Difference,
    Product,
}
impl Op {
    fn apply(self, values: &[u32]) -> Option<u32> {
        match (self, values) {
            (Self::Difference, [a, b]) => a.checked_sub(*b),
            (Self::Product, x) if (2..=8).contains(&x.len()) => {
                x.iter().try_fold(1u32, |a, &b| a.checked_mul(b))
            }
            _ => None,
        }
    }
}
pub type Example<'a> = (&'a str, &'a [u32], u32);
#[derive(Default, Clone, PartialEq, Eq)]
pub struct Tutor(BTreeMap<String, Op>);
impl Tutor {
    /// An independent control per new cue is mandatory. Commit all or none.
    pub fn rehearse(&mut self, train: &[Example<'_>], controls: &[Example<'_>]) -> bool {
        let mut candidate = self.clone();
        let mut pending = BTreeSet::new();
        for &(cue, inputs, y) in train {
            if cue.is_empty() || !cue.chars().all(char::is_alphabetic) {
                return false;
            }
            if self.0.get(cue).and_then(|op| op.apply(inputs)) == Some(y) {
                continue;
            }
            let valid = [Op::Difference, Op::Product]
                .into_iter()
                .filter(|op| op.apply(inputs) == Some(y))
                .collect::<Vec<_>>();
            let [op] = valid.as_slice() else { return false };
            if pending.contains(cue) && candidate.0.get(cue) != Some(op) {
                return false;
            }
            pending.insert(cue);
            candidate.0.insert(cue.into(), *op);
        }
        if pending.is_empty() {
            return false;
        }
        let mut covered = BTreeSet::new();
        for &(cue, inputs, y) in controls {
            if train.iter().any(|&(c, x, _)| c == cue && x == inputs)
                || candidate.0.get(cue).and_then(|op| op.apply(inputs)) != Some(y)
            {
                return false;
            }
            covered.insert(cue);
        }
        if !pending.is_subset(&covered)
            || !train
                .iter()
                .all(|&(cue, x, y)| candidate.0.get(cue).and_then(|op| op.apply(x)) == Some(y))
        {
            return false;
        }
        *self = candidate;
        true
    }
    pub(super) fn profile() -> Result<Self, &'static str> {
        let mut tutor = Self::default();
        for (pair, y, z) in [
            (["multiply", "multiplier"], 187, 209),
            (["subtract", "soustraire"], 6, 8),
        ] {
            let train = pair.map(|c| (c, &[17, 11][..], y));
            let controls = pair.map(|c| (c, &[19, 11][..], z));
            if !tutor.rehearse(&train, &controls) {
                return Err("scalar lesson");
            }
        }
        Ok(tutor)
    }
    pub(super) fn manifest(&self) -> String {
        self.0
            .iter()
            .map(|(cue, op)| format!("{cue}={op:?}\n"))
            .collect()
    }
    /// The caller attests the metric, step order and the unsigned integer
    /// schema. Each measurement row starts with its journal date. Never
    /// silently strip a sign, fraction, percentage or an embedded part ID.
    pub fn calculate(&self, metric: &str, question: &str, steps: &[&str]) -> Option<u32> {
        let (rule, data) = steps.split_first()?;
        let q = question.to_lowercase();
        let words = |x: &str| {
            x.split(|c: char| !c.is_alphabetic())
                .filter(|w| !w.is_empty())
                .map(str::to_lowercase)
                .collect::<Vec<_>>()
        };
        let query = words(&q);
        let tokens = words(rule);
        let terms = words(metric);
        if terms.is_empty()
            || !query.windows(terms.len()).any(|x| x == terms)
            || query.iter().chain(&tokens).any(|s| {
                matches!(
                    s.as_str(),
                    "pas"
                        | "not"
                        | "jamais"
                        | "never"
                        | "sans"
                        | "without"
                        | "ignore"
                        | "instead"
                        | "neither"
                        | "aucun"
                )
            })
        {
            return None;
        }
        let mut candidates = tokens.iter().filter_map(|s| self.0.get(s));
        let op = candidates.next()?;
        if candidates.next().is_some() {
            return None;
        }
        let mut values = Vec::new();
        for line in data {
            let (stamp, body) = line.split_once(' ')?;
            if stamp.len() != 10
                || !stamp.bytes().enumerate().all(|(i, b)| {
                    if i == 4 || i == 7 {
                        b == b'-'
                    } else {
                        b.is_ascii_digit()
                    }
                })
            {
                return None;
            }
            let before = values.len();
            for w in body.split_whitespace() {
                if w.contains(['%', '€', '$', '−', '+', '-']) {
                    return None;
                }
                if w.chars().any(char::is_numeric) {
                    let token = w.strip_suffix([',', '.']).unwrap_or(w);
                    if !token.bytes().all(|b| b.is_ascii_digit()) {
                        return None;
                    }
                    values.push(token.parse().ok()?);
                }
            }
            if values.len() == before {
                return None;
            }
        }
        op.apply(&values)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disjoint_controls_or_rollback() {
        let mut tutor = Tutor::profile().unwrap();
        let old = tutor.clone();
        assert!(!tutor.rehearse(&[("multiply", &[7, 3], 4)], &[("multiply", &[9, 4], 36)]));
        assert!(!tutor.rehearse(&[("combine", &[7, 3], 21)], &[("combine", &[7, 3], 21)]));
        assert!(!tutor.rehearse(&[("combine", &[7, 3], 21)], &[]));
        assert!(old == tutor);
    }
    #[test]
    fn signed_ambiguous_mismatched_and_overflowing_inputs_fail_closed() {
        let t = Tutor::profile().unwrap();
        let eval = |rule, body| {
            t.calculate(
                "units",
                "how many units?",
                &[rule, body, "2026-03-08 boxes 5."],
            )
        };
        assert_eq!(eval("multiply", "2026-02-01 height 7, width 3."), Some(105));
        for line in [
            "2026-02-01 width 7.3",
            "2026-02-01 width -7",
            "2026-02-01 after 4294967294 units",
            "2026-02-01 model H703",
        ] {
            assert_eq!(eval("multiply", line), None)
        }
        for rule in ["multiply then subtract", "do not multiply", "unknown"] {
            assert_eq!(eval(rule, "2026-02-01 width 7."), None)
        }
        assert_eq!(
            t.calculate("volume", "when?", &["multiply", "2026-02-02 values 8 9"]),
            None
        );
    }
}

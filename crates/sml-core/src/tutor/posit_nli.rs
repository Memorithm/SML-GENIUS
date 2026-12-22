//! Supervised, experimental NLI candidates. These are learned from labelled
//! texts, not a fully observed quadratic oracle. No mastery certificate or
//! store transaction is issued. An experimental pair cannot open Population.
use crate::posit::{
    active_bits,
    nli::{Encoding, Inference},
    Posit256, DENSE_BYTES, ROWS,
};
use crate::tutor::{g25::query, hash::Digest};
use std::collections::BTreeMap;
pub mod a1;
pub mod abstention;
pub mod dense;

#[derive(Default)]
pub struct Trainer {
    reference: Option<[u8; BASE_BYTES]>,
    overlap: [[u64; 3]; 16],
    cells: [BTreeMap<(usize, usize), [u64; 3]>; 2],
    totals: [[u64; 3]; 2],
}
pub const BASE_BYTES: usize = 16;
pub const TRIAL_BYTES: usize = BASE_BYTES + 2 * DENSE_BYTES;

impl Inference {
    /// Learn a new pair without borrowing a writer or modifying the active
    /// model. The same 16-byte reference must survive any subsequent lesson.
    pub fn tutor(&self) -> Trainer {
        Trainer {
            reference: Some(self.reference),
            ..Trainer::default()
        }
    }

    /// The cold-start reference is fitted once, on exactly the training rows
    /// used by the candidates. Later lessons use `model.tutor()` instead.
    pub fn initial_training() -> Trainer {
        Trainer::default()
    }
}

/// A post-inference, paired re-examination. Never issues a certificate and
/// has no handle to the active model or to the consolidation store.
#[derive(Debug, Eq, PartialEq)]
pub struct Review {
    pub correct: usize,
    pub gains: usize,
    pub losses: usize,
    pub changed: usize,
    pub matrix: [[u64; 3]; 3],
}

impl Review {
    pub fn examine(gold: &[u8], reference: &[u8], trial: &[u8]) -> Result<Self, &'static str> {
        if gold.is_empty() || gold.len() != reference.len() || gold.len() != trial.len() {
            return Err("unpaired examination");
        }
        let mut r = Self {
            correct: 0,
            gains: 0,
            losses: 0,
            changed: 0,
            matrix: [[0; 3]; 3],
        };
        for ((&label, &a), &b) in gold.iter().zip(reference).zip(trial) {
            if label > 2 || a > 2 || b > 2 {
                return Err("invalid examination class");
            }
            r.matrix[label as usize][b as usize] += 1;
            r.correct += usize::from(b == label);
            r.changed += usize::from(a != b);
            r.gains += usize::from(a != label && b == label);
            r.losses += usize::from(a == label && b != label);
        }
        Ok(r)
    }

    /// Paired retention is necessary but never sufficient for mastery.
    pub fn check_retention(&self) -> Result<(), &'static str> {
        if self.losses > 0 {
            return Err("previously correct prediction lost");
        }
        Ok(())
    }
}

impl Trainer {
    /// Source language is supervision for the training partition only. At test
    /// time the MOR receives a signature derived solely from the presented text.
    pub fn teach(
        &mut self,
        language: usize,
        premise: &str,
        hypothesis: &str,
        label: usize,
    ) -> Result<(), &'static str> {
        if language >= 2 || label >= 3 || premise.trim().is_empty() {
            return Err("invalid annotation");
        }
        if self.totals[language].iter().sum::<u64>() >= 1_000_000 {
            return Err("training budget");
        }
        let e = Encoding::from_text(premise, hypothesis)?;
        self.overlap[e.overlap()][label] += 1;
        self.totals[language][label] += 1;
        for pair in e.pairs() {
            self.cells[language].entry(pair).or_default()[label] += 1;
        }
        Ok(())
    }

    fn reference_bytes(&self) -> Result<Vec<u8>, &'static str> {
        if self.totals.iter().flatten().any(|&count| count == 0) {
            return Err("incomplete training");
        }
        let mut bytes = Vec::with_capacity(TRIAL_BYTES);
        if let Some(reference) = self.reference {
            bytes.extend(reference);
        } else {
            for counts in self.overlap {
                let best = (0..3).max_by_key(|&i| (counts[i], 3 - i)).unwrap();
                bytes.push(best as u8);
            }
        }
        Ok(bytes)
    }
    /// The five pairs occupy disjoint one-hot fields. A conjunction activates
    /// at most one cell per lane. Unseen cells with no evidence contribute zero.
    pub fn freeze(self) -> Result<Vec<u8>, &'static str> {
        let mut bytes = self.reference_bytes()?;
        for cells in self.cells {
            let mut rows = vec![[0; 32]; ROWS as usize];
            for index in 257..ROWS {
                let x = query(index).map_err(|_| "query index")?;
                let mut bits = [0; 256];
                if active_bits(&x, &mut bits) != 2 {
                    return Err("invalid pair");
                }
                let (i, j) = (bits[0] as usize, bits[1] as usize);
                let Some(counts) = cells.get(&(i, j)) else {
                    continue;
                };
                let group = match i {
                    120..=135 => 0,
                    152..=153 => 1,
                    170..=185 => 2,
                    202..=217 => 3,
                    226..=233 => 4,
                    _ => return Err("feature layout"),
                };
                let total = counts.iter().sum::<u64>();
                // Smoothed class frequencies with fixed weights. All decisions
                // use integer arithmetic. No held-out labels enter this fit.
                let weight = [255, 255, 128, 128, 192][group];
                for (class, &n) in counts.iter().enumerate() {
                    rows[index as usize][3 * group + class] =
                        (weight * (n + 4) / (total + 12)) as u8;
                }
            }
            let model = Posit256::from_coefficients(rows, DENSE_BYTES).map_err(|_| "row layout")?;
            bytes.extend(model.checkpoint(DENSE_BYTES).map_err(|_| "serialization")?);
        }
        if bytes[BASE_BYTES..BASE_BYTES + DENSE_BYTES] == bytes[BASE_BYTES + DENSE_BYTES..] {
            return Err("duplicate candidates");
        }
        Ok(bytes)
    }
}

/// A separately pinned 16-byte reference or a full, independently pinned trial.
/// The loader is deliberately disjoint from the 25,000-slot store.
pub fn restore(bytes: &[u8], expected: Digest) -> Result<Inference, &'static str> {
    if !matches!(bytes.len(), BASE_BYTES | TRIAL_BYTES)
        || expected == Digest::ZERO
        || Digest::of(bytes) != expected
    {
        return Err("unbound experimental checkpoint");
    }
    let baseline = bytes[..BASE_BYTES].try_into().map_err(|_| "reference")?;
    let candidates = if bytes.len() == BASE_BYTES {
        None
    } else {
        let (a, b) = bytes[BASE_BYTES..].split_at(DENSE_BYTES);
        if a == b {
            return Err("duplicate candidates");
        }
        let decode = |s: &[u8]| Posit256::restore(s, DENSE_BYTES).map_err(|_| "POSIT checkpoint");
        Some([decode(a)?, decode(b)?])
    };
    Inference::new(baseline, candidates)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::posit::coupled::Mode;
    #[test]
    fn reexamination_rejects_a_net_gain_with_a_single_loss() {
        let r = Review::examine(&[0, 1, 2], &[0, 2, 0], &[2, 1, 2]).unwrap();
        assert_eq!((r.correct, r.gains, r.losses), (2, 2, 1));
        assert!(r.check_retention().is_err());
        assert!(Review::examine(&[0], &[0], &[0])
            .unwrap()
            .check_retention()
            .is_ok());
        assert!(Review::examine(&[], &[], &[]).is_err());
        assert!(Review::examine(&[1], &[1], &[]).is_err());
        assert!(Review::examine(&[1], &[1], &[3]).is_err());
    }
    #[test]
    fn renewed_lessons_cannot_retrain_the_frozen_reference() {
        let active = Inference::new([2; BASE_BYTES], None).unwrap();
        let teach = |invalid| {
            let mut session = active.tutor();
            if invalid {
                assert!(session.teach(0, "the dog", "the cat", 8).is_err());
            }
            for label in 0..3 {
                session.teach(0, "the dog", "the cat", label).unwrap();
                session.teach(1, "la porte", "la porte", label).unwrap();
            }
            session.freeze().unwrap()
        };
        let candidate = teach(false);
        assert_eq!(candidate, teach(true));
        assert_eq!(candidate[..BASE_BYTES], [2; BASE_BYTES]);
        let trial = restore(&candidate, Digest::of(&candidate)).unwrap();
        let before = active.predict("the box", "the box", None).unwrap();
        let after = trial
            .predict("the box", "the box", Some(Mode::Apply))
            .unwrap();
        assert_eq!(before.class, 2);
        assert_ne!(before.class, after.class);
        let review = Review::examine(&[2], &[before.class], &[after.class]).unwrap();
        assert!(review.check_retention().is_err());
        assert_eq!(before, active.predict("the box", "the box", None).unwrap());
        assert!(active
            .predict("the box", "the box", Some(Mode::Apply))
            .is_err());
    }

    #[test]
    fn native_posit_text_cycle_reloads_and_is_reversible() {
        let mut t = Trainer::default();
        assert!(t.teach(0, "X", "Y", 3).is_err());
        assert!(t.teach(2, "X", "Y", 1).is_err());
        for i in 0..3 {
            for _ in 0..32 {
                t.teach(
                    0,
                    "the pump is running",
                    [
                        "the pump is running",
                        "the pump is blue",
                        "the pump is not running",
                    ][i],
                    i,
                )
                .unwrap();
                t.teach(
                    1,
                    "la vanne est ouverte",
                    [
                        "la vanne est ouverte",
                        "la vanne est rouge",
                        "la vanne est fermée",
                    ][i],
                    i,
                )
                .unwrap();
            }
        }
        let mut bytes = t.freeze().unwrap();
        let pin = Digest::of(&bytes);
        let full = restore(&bytes, pin).unwrap();
        let base = &bytes[..BASE_BYTES];
        let reference = restore(base, Digest::of(base)).unwrap();
        for (page, p, h) in [
            (0, "the motor is running", "the motor is not running"),
            (1, "la porte est ouverte", "la porte est fermée"),
        ] {
            let a = reference.predict(p, h, None).unwrap();
            let b = full.predict(p, h, Some(Mode::Observe)).unwrap();
            let c = full.predict(p, h, Some(Mode::Apply)).unwrap();
            assert_eq!(a.page, page);
            assert_eq!((a.page, a.scores), (b.page, b.scores));
            assert_eq!((b.page, b.terms), (c.page, c.terms));
            assert_ne!(b.scores, c.scores);
            assert!(reference.predict(p, h, Some(Mode::Apply)).is_err());
            assert_eq!(a, full.predict(p, h, None).unwrap());
            assert!(c.terms > 1);
            if page == 0 {
                assert_eq!(c.class, 2);
            }
        }
        let before = full
            .predict(
                "the motor is running",
                "the motor is not running",
                Some(Mode::Apply),
            )
            .unwrap();
        let mut session = full.tutor();
        assert!(session.teach(1, "la vis", "", 0).is_err());
        assert!(session.freeze().is_err());
        let again = full
            .predict(
                "the motor is running",
                "the motor is not running",
                Some(Mode::Apply),
            )
            .unwrap();
        assert_eq!(again, before);
        assert_eq!(base, full.reference);
        assert_eq!(Digest::of(&bytes), pin);
        bytes[BASE_BYTES + 1] ^= 1;
        assert!(restore(&bytes, pin).is_err());
        assert!(Trainer::default().freeze().is_err());
    }
}
pub mod progressive;
pub mod relations;

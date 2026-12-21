//! Independent, read-only re-examination of a dense G25 checkpoint.
//! A pass is a behavioural result only. It cannot grant provenance, certify
//! a lesson or promote the population. Never derive labels from the candidate.
use super::{query, DenseModel, Error, LessonBinding, Vector, DENSE_BYTES, ROWS};
use crate::tutor::{
    hash::{Canonical, Digest},
    lesson::LessonSpec,
};
use std::collections::BTreeSet;

pub const MAX_CASES_PER_GROUP: usize = 1024;
pub type Case = (Vector, Vector);

pub struct Evidence<'a> {
    pub lesson: &'a LessonSpec,
    /// Expected outputs for zero, each singleton and each pair, in canonical order.
    pub basis: &'a [Vector],
    pub dev: &'a [Case],
    pub test: &'a [Case],
    pub testtest: &'a [Case],
    /// Previously correct cases of this unit, frozen before its new lesson.
    pub retention: &'a [Case],
}

#[derive(Debug, Eq, PartialEq)]
pub struct Replay {
    pub unit: u32,
    pub object: Digest,
    pub examined: usize,
    pub replayed: usize,
}

impl Evidence<'_> {
    fn groups(&self) -> [&[Case]; 4] {
        [self.dev, self.test, self.testtest, self.retention]
    }

    /// The examiner pins this value separately. Revision is the complete
    /// catalog digest including key, lesson, certificate and object per unit.
    pub fn identity(&self, binding: LessonBinding, object: Digest) -> Result<Digest, Error> {
        let src = &self.lesson.source;
        if self.lesson.id() != binding.lesson
            || object == Digest::ZERO
            || self.lesson.payload == Digest::ZERO
            || src.sha256 == Digest::ZERO
            || [&src.name, &src.version, &src.authors, &src.license]
                .iter()
                .any(|s| s.trim().is_empty())
        {
            return Err(Error::Identity);
        }
        if self.basis.len() != ROWS as usize {
            return Err(Error::Incomplete);
        }
        let mut c = Canonical::new("SML_TUTOR_G25_REEXAMINATION_V1");
        c.digest(&binding.revision)
            .u64(binding.unit.into())
            .digest(&binding.lesson)
            .digest(&object);
        for y in self.basis {
            c.bytes(y);
        }
        let mut seen = BTreeSet::new();
        for group in self.groups() {
            if group.is_empty() || group.len() > MAX_CASES_PER_GROUP {
                return Err(Error::Bounds);
            }
            c.u64(group.len() as u64);
            for (x, y) in group {
                // All inputs of weight <= 2 are already in TRAIN.
                if x.iter().map(|b| b.count_ones()).sum::<u32>() <= 2 || !seen.insert(*x) {
                    return Err(Error::Identity);
                }
                c.bytes(x).bytes(y);
            }
        }
        Ok(c.finish())
    }

    pub fn examine(
        &self,
        binding: LessonBinding,
        bytes: &[u8],
        expected: Digest,
        per_case_xors: usize,
    ) -> Result<Replay, Error> {
        if bytes.len() != DENSE_BYTES {
            return Err(Error::Format);
        }
        let object = Digest::of(bytes);
        if expected == Digest::ZERO || self.identity(binding, object)? != expected {
            return Err(Error::Identity);
        }
        let model = DenseModel::restore(bytes, DENSE_BYTES)?;
        let check = |model: &DenseModel, x, y| {
            if model.evaluate(x, per_case_xors)? != y {
                return Err(Error::Oracle);
            }
            Ok(())
        };
        for (i, &y) in self.basis.iter().enumerate() {
            check(&model, query(i as u32)?, y)?;
        }
        let mut examined = self.basis.len();
        for group in self.groups() {
            for &(x, y) in group {
                check(&model, x, y)?;
                examined += 1;
            }
        }
        drop(model);
        let reloaded = DenseModel::restore(bytes, DENSE_BYTES)?;
        let mut replayed = 0;
        for &(x, y) in self.test.iter().chain(self.testtest).chain(self.retention) {
            check(&reloaded, x, y)?;
            replayed += 1;
        }
        Ok(Replay {
            unit: binding.unit,
            object,
            examined,
            replayed,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tutor::{domain::Domain, lesson::test_spec};
    #[test]
    fn synthetic_identity_requires_independent_pins_recall_and_retention() {
        let lesson = test_spec(Domain::French, "fixture only", vec![]);
        let binding = LessonBinding::new(lesson.id(), 1, Digest::of(b"catalog")).unwrap();
        let basis = (0..ROWS).map(|i| query(i).unwrap()).collect::<Vec<_>>();
        let mut body = vec![0; DENSE_BYTES];
        for i in 1..=256 {
            body[i * 32..(i + 1) * 32].copy_from_slice(&basis[i]);
        }
        let object = Digest::of(&body);
        let mut e = Evidence {
            lesson: &lesson,
            basis: &basis,
            dev: &[([7; 32], [7; 32])],
            test: &[([11; 32], [11; 32])],
            testtest: &[([13; 32], [13; 32])],
            retention: &[([14; 32], [14; 32])],
        };
        let pin = e.identity(binding, object).unwrap();
        let r = e.examine(binding, &body, pin, ROWS as usize).unwrap();
        assert_eq!((r.unit, r.examined, r.replayed), (1, ROWS as usize + 4, 3));
        assert_eq!(e.examine(binding, &body, pin, 3), Err(Error::Budget));
        let other = LessonBinding::new(lesson.id(), 2, Digest::of(b"catalog")).unwrap();
        assert_eq!(
            e.examine(other, &body, pin, ROWS as usize),
            Err(Error::Identity)
        );
        body[42] ^= 1;
        assert_eq!(
            e.examine(binding, &body, pin, ROWS as usize),
            Err(Error::Identity)
        );
        let wrong = e.identity(binding, Digest::of(&body)).unwrap();
        assert_eq!(
            e.examine(binding, &body, wrong, ROWS as usize),
            Err(Error::Oracle)
        );
        body[42] ^= 1;
        e.retention = &[([14; 32], [0; 32])];
        let bad = e.identity(binding, object).unwrap();
        assert_eq!(
            e.examine(binding, &body, bad, ROWS as usize),
            Err(Error::Oracle)
        );
        e.retention = e.test;
        assert_eq!(e.identity(binding, object), Err(Error::Identity));
        e.retention = &[([0; 32], [0; 32])];
        assert_eq!(e.identity(binding, object), Err(Error::Identity));
        e.retention = &[];
        assert_eq!(e.identity(binding, object), Err(Error::Bounds));
    }
}

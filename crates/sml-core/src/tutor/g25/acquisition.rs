//! Verified, cancellable acquisition of a single quadratic function.
//! The caller supplies missions and labels, never a dense matrix. A receipt
//! proves protocol completion only. It cannot be used as a mastery certificate.
use super::{
    query, verify_batch, DenseLearner, DenseModel, Error, LessonBinding, Vector, DENSE_BYTES,
    MAX_BATCH, ROWS, UNITS,
};
use crate::tutor::{
    hash::{Canonical, Digest},
    teacher::{Oracle, Proposal},
};
use std::collections::BTreeSet;

pub struct Candidate {
    pub body: Vec<u8>,
    pub receipt: Receipt,
}

#[derive(Clone, Debug)]
pub struct Receipt {
    binding: LessonBinding,
    object: Digest,
    evidence: Digest,
    vector_xors: u64,
    batches: u32,
}
impl Receipt {
    pub fn unit(&self) -> u32 {
        self.binding.unit
    }
    pub fn lesson(&self) -> Digest {
        self.binding.lesson
    }
    pub fn object(&self) -> Digest {
        self.object
    }
    pub fn evidence(&self) -> Digest {
        self.evidence
    }
    pub fn vector_xors(&self) -> u64 {
        self.vector_xors
    }
    pub fn batches(&self) -> u32 {
        self.batches
    }
}

/// Train one expert at a time. The logical cap covers the dense payload and
/// a serialized copy. Proposals are limited to MAX_BATCH. An unsuccessful
/// attempt returns no candidate and never writes to the knowledge store.
pub fn acquire(
    binding: LessonBinding,
    teacher: &str,
    mut label: impl FnMut(Vector) -> Result<Vector, Error>,
    verifier: &dyn Oracle,
    logical_bytes: usize,
    mut stop: impl FnMut() -> bool,
) -> Result<Candidate, Error> {
    if logical_bytes < 2 * DENSE_BYTES {
        return Err(Error::Budget);
    }
    if teacher.trim().is_empty()
        || teacher.len() > 128
        || verifier.name().trim().is_empty()
        || teacher == verifier.name()
    {
        return Err(Error::Identity);
    }
    let mut learner = DenseLearner::new(binding, DENSE_BYTES)?;
    let mut evidence = Canonical::new("SML_G25_ACQUISITION_V1");
    evidence
        .digest(&binding.revision)
        .digest(&binding.lesson)
        .u64(binding.unit.into())
        .str(teacher)
        .str(verifier.name());
    let mut batches = 0;
    while learner.next_row() < ROWS {
        if stop() {
            learner.stop();
            return Err(Error::Stopped);
        }
        let start = learner.next_row();
        let mut proposals = Vec::with_capacity(MAX_BATCH);
        for i in start..(start + MAX_BATCH as u32).min(ROWS) {
            let input = query(i)?;
            proposals.push(Proposal {
                lesson: binding.lesson,
                teacher: teacher.into(),
                item_key: binding.case_key(i)?,
                payload: input.to_vec(),
                claimed_answer: label(input)?.to_vec(),
            });
        }
        let batch = verify_batch(binding, start, &proposals, verifier)?;
        evidence.digest(&batch.digest());
        learner.consume(batch)?;
        batches += 1;
    }
    if stop() {
        learner.stop();
        return Err(Error::Stopped);
    }
    let vector_xors = learner.vector_xors();
    let body = learner.finish()?.checkpoint(DENSE_BYTES)?;
    let object = Digest::of(&body);
    let restored = DenseModel::restore(&body, DENSE_BYTES)?;
    // Re-derive each canonical prediction after reload and check it against
    // the verifier. Never ask the teacher for its answers a second time.
    for i in 0..ROWS {
        if i % MAX_BATCH as u32 == 0 && stop() {
            return Err(Error::Stopped);
        }
        let input = query(i)?;
        let p = Proposal {
            lesson: binding.lesson,
            teacher: teacher.into(),
            item_key: binding.case_key(i)?,
            payload: input.to_vec(),
            claimed_answer: restored.evaluate(input, 4)?.to_vec(),
        };
        if verifier.verify(&p) != crate::tutor::teacher::Verdict::Accept {
            return Err(Error::Oracle);
        }
    }
    if stop() {
        return Err(Error::Stopped);
    }
    evidence.digest(&object).u64(vector_xors).u64(ROWS.into());
    Ok(Candidate {
        body,
        receipt: Receipt {
            binding,
            object,
            evidence: evidence.finish(),
            vector_xors,
            batches,
        },
    })
}

/// Accounting over one immutable curriculum. Keep only the identities of
/// previously seen candidates. Distinct content does not imply distinct skills.
#[derive(Default)]
pub struct CandidateSet {
    revision: Option<Digest>,
    units: BTreeSet<u32>,
    lessons: BTreeSet<Digest>,
    objects: BTreeSet<Digest>,
}
impl CandidateSet {
    pub fn record(&mut self, candidate: &Candidate) -> Result<(), Error> {
        let r = &candidate.receipt;
        if self.revision.is_some_and(|rev| rev != r.binding.revision)
            || self.units.contains(&r.unit())
            || self.lessons.contains(&r.lesson())
            || self.objects.contains(&r.object)
            || candidate.body.len() != DENSE_BYTES
            || Digest::of(&candidate.body) != r.object
        {
            return Err(Error::Identity);
        }
        self.revision = Some(r.binding.revision);
        self.units.insert(r.unit());
        self.lessons.insert(r.lesson());
        self.objects.insert(r.object);
        Ok(())
    }
    pub fn count(&self) -> usize {
        self.units.len()
    }
    pub fn remaining(&self) -> usize {
        UNITS as usize - self.count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tutor::teacher::Verdict;
    struct Identity;
    impl Oracle for Identity {
        fn name(&self) -> &str {
            "identity-verifier"
        }
        fn verify(&self, p: &Proposal) -> Verdict {
            if p.payload == p.claimed_answer {
                Verdict::Accept
            } else {
                Verdict::Reject("different".into())
            }
        }
    }
    fn binding(id: u32) -> LessonBinding {
        LessonBinding::new(Digest::of(&id.to_le_bytes()), id, Digest::of(b"test plan")).unwrap()
    }
    #[test]
    fn refuses_wrong_votes_budget_and_cancellation_before_release() {
        let cap = 2 * DENSE_BYTES;
        let b = binding(0);
        assert!(matches!(
            acquire(b, "test", Ok, &Identity, cap - 1, || false),
            Err(Error::Budget)
        ));
        assert!(matches!(
            acquire(b, "test", |_| Ok([0; 32]), &Identity, cap, || false),
            Err(Error::Oracle)
        ));
        let mut checks = 0;
        assert!(matches!(
            acquire(b, "test", Ok, &Identity, cap, || {
                checks += 1;
                checks > 1
            }),
            Err(Error::Stopped)
        ));
        assert_eq!(checks, 2);
    }
    #[test]
    fn duplicate_body_under_another_slot_and_tampered_bytes_do_not_advance_the_set() {
        let mut a = acquire(binding(0), "test", Ok, &Identity, 2 * DENSE_BYTES, || false).unwrap();
        assert_eq!((a.receipt.batches(), a.receipt.vector_xors()), (129, 98176));
        let mut set = CandidateSet::default();
        a.body[0] ^= 1;
        assert_eq!(set.record(&a), Err(Error::Identity));
        a.body[0] ^= 1;
        set.record(&a).unwrap();
        assert_eq!(set.record(&a), Err(Error::Identity));
        let other = acquire(binding(1), "test", Ok, &Identity, 2 * DENSE_BYTES, || false).unwrap();
        assert_eq!(set.record(&other), Err(Error::Identity));
        assert_eq!((set.count(), set.remaining()), (1, 24999));
    }
}

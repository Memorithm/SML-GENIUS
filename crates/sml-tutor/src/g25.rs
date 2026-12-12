//! Bounded G25 protocol and native quadratic learner. No host admission.
//!
//! A proposal is not a coefficient or a certificate. The destination learner
//! receives observations and requires independent final examination.
use crate::hash::{Canonical, Digest};
use crate::lesson::LessonId;
use crate::teacher::{Oracle, Proposal, Verdict};

pub const UNITS: u32 = 25_000;
pub const ROWS: u32 = 32_897;
pub const MAX_BATCH: usize = 256;
pub type Vector = [u8; 32];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Identity,
    Bounds,
    Order,
    Format,
    Oracle,
    Incomplete,
    Stopped,
    Budget,
}

/// The caller binds a lesson to one destination unit and exact revision.
/// Revision is a digest of a frozen destination manifest, not a mutable tag.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LessonBinding {
    lesson: LessonId,
    unit: u32,
    revision: Digest,
}

impl LessonBinding {
    pub fn new(lesson: LessonId, unit: u32, revision: Digest) -> Result<Self, Error> {
        if unit >= UNITS {
            return Err(Error::Bounds);
        }
        if lesson == Digest::ZERO || revision == Digest::ZERO {
            return Err(Error::Identity);
        }
        Ok(Self {
            lesson,
            unit,
            revision,
        })
    }

    pub fn case_key(&self, index: u32) -> Result<Digest, Error> {
        let input = query(index)?;
        let mut c = Canonical::new("SML_TUTOR_G25_CASE_V1");
        c.digest(&self.lesson)
            .u64(u64::from(self.unit))
            .digest(&self.revision)
            .u64(u64::from(index))
            .bytes(&input);
        Ok(c.finish())
    }
}

/// Canonical query: zero, 256 single bits, then lexicographic pairs.
/// The pair index is inverted by a bounded binary search, not a domain scan.
pub fn query(index: u32) -> Result<Vector, Error> {
    if index >= ROWS {
        return Err(Error::Bounds);
    }
    let mut x = [0; 32];
    let mut set = |i: u32| x[(i / 8) as usize] |= 1_u8 << (i % 8);
    if index == 0 {
        return Ok(x);
    }
    if index <= 256 {
        set(index - 1);
    } else {
        let rank = index - 257;
        let prefix = |i: u32| i * (511 - i) / 2;
        let (mut lo, mut hi) = (0, 255);
        while hi - lo > 1 {
            let mid = (lo + hi) / 2;
            if prefix(mid) <= rank {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        set(lo);
        set(lo + 1 + rank - prefix(lo));
    }
    Ok(x)
}

/// In-memory receipt of a verified batch. Private fields prevent ordinary
/// callers from constructing this type without running admission. This is
/// NOT a cryptographic signature or a mastery certificate.
#[derive(Debug, Eq, PartialEq)]
pub struct VerifiedBatch {
    binding: LessonBinding,
    first: u32,
    labels: Vec<Vector>,
    digest: Digest,
}

impl VerifiedBatch {
    pub fn first(&self) -> u32 {
        self.first
    }

    pub fn labels(&self) -> &[Vector] {
        &self.labels
    }

    pub fn digest(&self) -> Digest {
        self.digest
    }
}

/// Admit an entire contiguous batch or return no batch at all. The independent
/// oracle must be supplied by the reviewed lesson backend, never by a teacher.
/// The caller owns retry, resource admission and destination cursor state.
/// No TRAIN input outside this basis, coefficient payload or partial batch is
/// accepted. A success does not certify the destination model.
pub fn verify_batch(
    binding: LessonBinding,
    first: u32,
    proposals: &[Proposal],
    oracle: &dyn Oracle,
) -> Result<VerifiedBatch, Error> {
    if proposals.is_empty() || proposals.len() > MAX_BATCH {
        return Err(Error::Bounds);
    }
    let end = first
        .checked_add(proposals.len() as u32)
        .ok_or(Error::Bounds)?;
    if end > ROWS {
        return Err(Error::Bounds);
    }
    // Validate shape and identity before invoking the oracle.
    for (index, p) in (first..end).zip(proposals) {
        if p.lesson != binding.lesson || p.item_key != binding.case_key(index)? {
            return Err(Error::Identity);
        }
        if p.payload.as_slice() != query(index)?.as_slice() {
            return Err(Error::Order);
        }
        if p.claimed_answer.len() != 32 || p.teacher.is_empty() {
            return Err(Error::Format);
        }
    }
    let mut c = Canonical::new("SML_TUTOR_G25_VERIFIED_BATCH_V1");
    c.digest(&binding.lesson)
        .u64(u64::from(binding.unit))
        .digest(&binding.revision)
        .u64(u64::from(first))
        .u64(proposals.len() as u64)
        .str(oracle.name());
    let mut labels = Vec::with_capacity(proposals.len());
    for p in proposals {
        if oracle.verify(p) != Verdict::Accept {
            return Err(Error::Oracle);
        }
        let label = Vector::try_from(p.claimed_answer.as_slice()).map_err(|_| Error::Format)?;
        c.digest(&p.digest());
        labels.push(label);
    }
    Ok(VerifiedBatch {
        binding,
        first,
        labels,
        digest: c.finish(),
    })
}

/// Canonical payload without indices or padding: one 32-byte coefficient per row.
pub const DENSE_BYTES: usize = ROWS as usize * 32;

fn xor(dst: &mut Vector, src: &Vector) {
    for (a, b) in dst.iter_mut().zip(src) {
        *a ^= *b;
    }
}

fn pair_index(i: u8, j: u8) -> usize {
    let i = usize::from(i);
    let j = usize::from(j);
    257 + i * (511 - i) / 2 + j - i - 1
}

fn active_bits(input: &Vector, indices: &mut [u8; 256]) -> usize {
    let mut count = 0;
    for (byte_index, &byte) in input.iter().enumerate() {
        let mut remaining = byte;
        while remaining != 0 {
            indices[count] = (byte_index * 8 + remaining.trailing_zeros() as usize) as u8;
            count += 1;
            remaining &= remaining - 1;
        }
    }
    count
}

/// One bounded native acquisition, bound to a specific lesson/unit/revision.
/// No dense equation matrix and no simultaneous 25,000-unit allocation.
pub struct DenseLearner {
    binding: LessonBinding,
    coefficients: Vec<Vector>,
    stopped: bool,
    vector_xors: u64,
}

impl DenseLearner {
    pub fn new(binding: LessonBinding, byte_cap: usize) -> Result<Self, Error> {
        if byte_cap < DENSE_BYTES {
            return Err(Error::Budget);
        }
        let mut coefficients = Vec::new();
        coefficients
            .try_reserve_exact(ROWS as usize)
            .map_err(|_| Error::Budget)?;
        if coefficients.capacity() > byte_cap / 32 {
            return Err(Error::Budget);
        }
        Ok(Self {
            binding,
            coefficients,
            stopped: false,
            vector_xors: 0,
        })
    }

    pub fn next_row(&self) -> u32 {
        self.coefficients.len() as u32
    }

    pub fn vector_xors(&self) -> u64 {
        self.vector_xors
    }

    pub fn stop(&mut self) {
        self.stopped = true;
        self.coefficients = Vec::new();
    }

    /// Only locally verified contiguous batches enter the learner. All checks
    /// precede mutation; consuming a batch from another unit fails closed.
    pub fn consume(&mut self, batch: VerifiedBatch) -> Result<(), Error> {
        if self.stopped {
            return Err(Error::Stopped);
        }
        if batch.binding != self.binding {
            return Err(Error::Identity);
        }
        if batch.first != self.next_row() {
            return Err(Error::Order);
        }
        if batch.labels.len() > ROWS as usize - self.coefficients.len() {
            return Err(Error::Bounds);
        }
        for mut label in batch.labels {
            let index = self.next_row();
            // Every verified index is canonical and at most degree two.
            if index != 0 {
                xor(&mut label, &self.coefficients[0]);
                self.vector_xors += 1;
            }
            if index > 256 {
                let mut bits = [0; 256];
                let input = query(index).expect("verified index");
                let count = active_bits(&input, &mut bits);
                debug_assert_eq!(count, 2);
                for bit in &bits[..count] {
                    xor(&mut label, &self.coefficients[1 + usize::from(*bit)]);
                    self.vector_xors += 1;
                }
            }
            self.coefficients.push(label);
        }
        Ok(())
    }

    pub fn finish(self) -> Result<DenseModel, Error> {
        if self.stopped {
            return Err(Error::Stopped);
        }
        if self.next_row() != ROWS {
            return Err(Error::Incomplete);
        }
        Ok(DenseModel {
            coefficients: self.coefficients,
        })
    }
}

#[derive(Debug, Eq, PartialEq)]
pub struct DenseModel {
    coefficients: Vec<Vector>,
}

impl DenseModel {
    /// No teacher, no table of responses. Only active terms are evaluated.
    /// The work cap counts vector XORs, including the constant.
    pub fn evaluate(&self, input: Vector, xor_cap: usize) -> Result<Vector, Error> {
        let mut bits = [0; 256];
        let count = active_bits(&input, &mut bits);
        let terms = 1 + count + count * count.saturating_sub(1) / 2;
        if terms > xor_cap {
            return Err(Error::Budget);
        }
        let mut value = [0; 32];
        xor(&mut value, &self.coefficients[0]);
        for (i, &a) in bits[..count].iter().enumerate() {
            xor(&mut value, &self.coefficients[1 + usize::from(a)]);
            for &b in &bits[i + 1..count] {
                xor(&mut value, &self.coefficients[pair_index(a, b)]);
            }
        }
        Ok(value)
    }

    /// Raw canonical dense payload; identity and digest belong to the manifest.
    pub fn checkpoint(&self, byte_cap: usize) -> Result<Vec<u8>, Error> {
        if byte_cap < DENSE_BYTES {
            return Err(Error::Budget);
        }
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(DENSE_BYTES)
            .map_err(|_| Error::Budget)?;
        if bytes.capacity() > byte_cap {
            return Err(Error::Budget);
        }
        for coefficient in &self.coefficients {
            bytes.extend_from_slice(coefficient);
        }
        Ok(bytes)
    }

    /// Structural restoration only; the engine store checks content identity
    /// and the independent examiner checks behavior before certification.
    pub fn restore(bytes: &[u8], byte_cap: usize) -> Result<Self, Error> {
        if bytes.len() != DENSE_BYTES {
            return Err(Error::Format);
        }
        if byte_cap < DENSE_BYTES {
            return Err(Error::Budget);
        }
        let mut coefficients = Vec::new();
        coefficients
            .try_reserve_exact(ROWS as usize)
            .map_err(|_| Error::Budget)?;
        if coefficients.capacity() > byte_cap / 32 {
            return Err(Error::Budget);
        }
        for row in bytes.chunks_exact(32) {
            coefficients.push(Vector::try_from(row).map_err(|_| Error::Format)?);
        }
        Ok(Self { coefficients })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn binding() -> LessonBinding {
        LessonBinding::new(Digest::of(b"lesson"), 24_999, Digest::of(b"rev")).unwrap()
    }

    struct Exact;

    impl Oracle for Exact {
        fn name(&self) -> &str {
            "fixture-identity"
        }

        fn verify(&self, p: &Proposal) -> Verdict {
            if p.claimed_answer == p.payload {
                Verdict::Accept
            } else {
                Verdict::Reject("wrong label".into())
            }
        }
    }

    fn proposal(binding: LessonBinding, index: u32) -> Proposal {
        let input = query(index).unwrap().to_vec();
        Proposal {
            lesson: binding.lesson,
            teacher: "fixture".into(),
            item_key: binding.case_key(index).unwrap(),
            payload: input.clone(),
            claimed_answer: input,
        }
    }

    #[test]
    fn canonical_queries_cover_every_pair() {
        assert_eq!(query(0), Ok([0; 32]));
        let mut index = 1;
        for i in 0..256 {
            let mut x = [0; 32];
            x[i / 8] |= 1 << (i % 8);
            assert_eq!(query(index), Ok(x));
            index += 1;
        }
        for i in 0..256 {
            for j in i + 1..256 {
                let mut x = [0; 32];
                x[i / 8] |= 1 << (i % 8);
                x[j / 8] |= 1 << (j % 8);
                assert_eq!(query(index), Ok(x));
                index += 1;
            }
        }
        assert_eq!(index, ROWS);
        assert_eq!(query(index), Err(Error::Bounds));
    }

    #[test]
    fn batch_is_bound_and_fail_closed() {
        let b = binding();
        let mut rows: Vec<_> = (255..258).map(|i| proposal(b, i)).collect();
        let verified = verify_batch(b, 255, &rows, &Exact).unwrap();
        assert_eq!(verified.first(), 255);
        assert_eq!(verified.labels().len(), 3);
        assert_eq!(verified.labels()[2], query(257).unwrap());
        assert_eq!(verify_batch(b, 255, &rows, &Exact), Ok(verified));
        assert_eq!(verify_batch(b, 256, &rows, &Exact), Err(Error::Identity));
        rows[1].claimed_answer[0] ^= 1;
        assert_eq!(verify_batch(b, 255, &rows, &Exact), Err(Error::Oracle));
        rows[1] = proposal(b, 256);
        rows[1].payload[0] ^= 1;
        assert_eq!(verify_batch(b, 255, &rows, &Exact), Err(Error::Order));
        rows[1] = proposal(b, 256);
        rows[1].claimed_answer.pop();
        assert_eq!(verify_batch(b, 255, &rows, &Exact), Err(Error::Format));
        assert_eq!(verify_batch(b, ROWS, &rows, &Exact), Err(Error::Bounds));
        assert_eq!(verify_batch(b, u32::MAX, &rows, &Exact), Err(Error::Bounds));
        assert_eq!(verify_batch(b, 0, &[], &Exact), Err(Error::Bounds));
        let oversized = vec![proposal(b, 0); MAX_BATCH + 1];
        assert_eq!(verify_batch(b, 0, &oversized, &Exact), Err(Error::Bounds));
        let other = LessonBinding::new(b.lesson, 0, b.revision).unwrap();
        assert_eq!(
            verify_batch(other, 255, &rows, &Exact),
            Err(Error::Identity)
        );
        assert_eq!(
            LessonBinding::new(b.lesson, UNITS, b.revision),
            Err(Error::Bounds)
        );
    }

    #[test]
    fn dense_batch_cursor_and_quota_reject_without_mutation() {
        let b = binding();
        let other = LessonBinding::new(b.lesson, 0, b.revision).unwrap();
        assert!(matches!(
            DenseLearner::new(b, DENSE_BYTES - 1),
            Err(Error::Budget)
        ));
        let mut learner = DenseLearner::new(b, DENSE_BYTES).unwrap();
        let foreign = verify_batch(other, 0, &[proposal(other, 0)], &Exact).unwrap();
        assert_eq!(learner.consume(foreign), Err(Error::Identity));
        assert_eq!(learner.next_row(), 0);
        let skipped = verify_batch(b, 1, &[proposal(b, 1)], &Exact).unwrap();
        assert_eq!(learner.consume(skipped), Err(Error::Order));
        assert_eq!(learner.next_row(), 0);
        let batch = verify_batch(b, 0, &[proposal(b, 0)], &Exact).unwrap();
        learner.consume(batch).unwrap();
        assert_eq!(learner.next_row(), 1);
        assert_eq!(learner.finish(), Err(Error::Incomplete));
        let mut stopped = DenseLearner::new(b, DENSE_BYTES).unwrap();
        stopped.stop();
        let batch = verify_batch(b, 0, &[proposal(b, 0)], &Exact).unwrap();
        assert_eq!(stopped.consume(batch), Err(Error::Stopped));
        assert_eq!(stopped.finish(), Err(Error::Stopped));
        assert_eq!(DenseModel::restore(&[], DENSE_BYTES), Err(Error::Format));
    }
}

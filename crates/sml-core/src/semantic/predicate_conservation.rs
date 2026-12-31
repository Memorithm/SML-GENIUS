//! Exact GF(2) conservation certificates for a declared feature space.
//!
//! Inspired by `dotOrthogonal_dotOrthogonal_of_field` in Langlands
//! `ForMathlib/LinearAlgebra/SmallEntries/Span.lean` and SML's native
//! partial ANF projection. No learned readout, hash, or source ID is treated
//! as semantic evidence. Callers must establish the feature schema, source
//! identities, and actual before/after feature evaluation independently.
//!
//! For delta = before XOR after, each admitted predicate row p satisfies
//! p·delta = 0. Query q is universally conserved in the *relaxed feature
//! space* iff q belongs to their row span. Outside the span, a separating
//! kernel vector is an algebraic possibility, not necessarily a realizable
//! semantic example (e.g. ANF monomial coordinates need not be independent).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub max_width: usize,
    pub max_rows: usize,
    /// Cumulative logical allocation words (including temporary buffers).
    /// Conservative workload bound, not a physical RSS guarantee.
    pub max_words: usize,
    /// Cumulative word operations, including source scans and pivot work.
    pub max_operations: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    InvalidWidth,
    InvalidVector,
    DuplicateSource,
    InconsistentPredicate,
    RowLimit,
    WordBudget,
    OperationBudget,
    Allocation,
    InvalidCertificate,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceRow {
    /// Caller-provided stable identity; never a feature coordinate.
    pub source_id: u64,
    /// Canonical little-endian bit words, with zero padding.
    pub bits: Vec<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConservationVerdict {
    /// q·delta = 0 for every vector satisfying the admitted predicates.
    Preserved {
        sources: Vec<u64>,
    },
    /// q·delta = 1 for the caller's supplied before/after readout.
    /// This does not independently establish the semantic fidelity of that readout.
    ObservedMismatch,
    /// A null-space vector with q·vector = 1. This is *not* a source witness.
    AlgebraicCountermodel {
        vector: Vec<u64>,
    },
    Refused(Refusal),
}

struct Budget {
    words: usize,
    operations: usize,
}

impl Budget {
    fn new(limits: Limits) -> Self {
        Self {
            words: limits.max_words,
            operations: limits.max_operations,
        }
    }

    fn word(&mut self, n: usize) -> Result<(), Refusal> {
        self.words = self.words.checked_sub(n).ok_or(Refusal::WordBudget)?;
        Ok(())
    }

    fn op(&mut self, n: usize) -> Result<(), Refusal> {
        self.operations = self
            .operations
            .checked_sub(n)
            .ok_or(Refusal::OperationBudget)?;
        Ok(())
    }

    fn vector<T>(&mut self, n: usize) -> Result<Vec<T>, Refusal> {
        let bytes = n
            .checked_mul(std::mem::size_of::<T>())
            .ok_or(Refusal::WordBudget)?;
        self.word(bytes.div_ceil(8))?;
        let mut result = Vec::new();
        result
            .try_reserve_exact(n)
            .map_err(|_| Refusal::Allocation)?;
        Ok(result)
    }

    fn push<T>(&mut self, dst: &mut Vec<T>, value: T) -> Result<(), Refusal> {
        if dst.len() == dst.capacity() {
            // Charge the complete requested capacity conservatively, including
            // a transient replacement allocation during vector growth.
            let new_capacity = dst.len().max(1).checked_mul(2).ok_or(Refusal::WordBudget)?;
            let bytes = new_capacity
                .checked_mul(std::mem::size_of::<T>())
                .ok_or(Refusal::WordBudget)?;
            self.word(bytes.div_ceil(8))?;
            self.op(dst.len())?;
            dst.try_reserve_exact(new_capacity - dst.len())
                .map_err(|_| Refusal::Allocation)?;
        }
        dst.push(value);
        Ok(())
    }
}

fn width_words(width: usize, limits: Limits) -> Result<usize, Refusal> {
    if width == 0 || width > limits.max_width {
        return Err(Refusal::InvalidWidth);
    }
    Ok(width.div_ceil(64))
}

fn check_vector(bits: &[u64], width: usize, words: usize) -> Result<(), Refusal> {
    if bits.len() != words {
        return Err(Refusal::InvalidVector);
    }
    if width % 64 != 0 && bits[words - 1] >> (width % 64) != 0 {
        return Err(Refusal::InvalidVector);
    }
    Ok(())
}

/// Form an exact difference of two independently evaluated semantic vectors.
pub fn semantic_delta(
    width: usize,
    before: &[u64],
    after: &[u64],
    limits: Limits,
) -> Result<Vec<u64>, Refusal> {
    let words = width_words(width, limits)?;
    check_vector(before, width, words)?;
    check_vector(after, width, words)?;
    let mut budget = Budget::new(limits);
    let mut result = budget.vector(words)?;
    budget.op(words)?;
    result.extend(before.iter().zip(after).map(|(a, b)| a ^ b));
    Ok(result)
}

fn dot(a: &[u64], b: &[u64], budget: &mut Budget) -> Result<bool, Refusal> {
    budget.op(a.len())?;
    let parity = a.iter().zip(b).fold(0, |acc, (x, y)| acc ^ (x & y));
    Ok(parity.count_ones() % 2 != 0)
}

fn xor(a: &mut [u64], b: &[u64], budget: &mut Budget) -> Result<(), Refusal> {
    budget.op(a.len())?;
    for (x, y) in a.iter_mut().zip(b) {
        *x ^= y;
    }
    Ok(())
}

fn bit(a: &[u64], i: usize) -> bool {
    a[i / 64] & (1 << (i % 64)) != 0
}

fn flip(a: &mut [u64], i: usize) {
    a[i / 64] ^= 1 << (i % 64);
}

fn first_bit(a: &[u64], budget: &mut Budget) -> Result<Option<usize>, Refusal> {
    for (i, &word) in a.iter().enumerate() {
        budget.op(1)?;
        if word != 0 {
            return Ok(Some(i * 64 + word.trailing_zeros() as usize));
        }
    }
    Ok(None)
}

/// Symmetric difference of sorted, unique source identities, so repeated
/// contributions cancel exactly in GF(2). IDs never enter the readout.
fn xor_sources(a: &[u64], b: &[u64], budget: &mut Budget) -> Result<Vec<u64>, Refusal> {
    let n = a.len().checked_add(b.len()).ok_or(Refusal::WordBudget)?;
    let mut out = budget.vector(n)?;
    budget.op(n)?;
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Less => {
                out.push(a[i]);
                i += 1;
            }
            std::cmp::Ordering::Greater => {
                out.push(b[j]);
                j += 1;
            }
            std::cmp::Ordering::Equal => {
                i += 1;
                j += 1;
            }
        }
    }
    out.extend_from_slice(&a[i..]);
    out.extend_from_slice(&b[j..]);
    Ok(out)
}

struct Pivot {
    pivot: usize,
    words: Vec<u64>,
    sources: Vec<u64>,
}

/// Streamed echelon basis. Rows need not be stored outside the basis for
/// construction; their exact original contents must remain available to an
/// independent examiner. One rejected insertion poisons the basis so a partial
/// set cannot silently produce a verdict.
pub struct PredicateBasis {
    width: usize,
    words: usize,
    limits: Limits,
    budget: Budget,
    delta: Vec<u64>,
    pivots: Vec<Pivot>,
    source_ids: Vec<u64>,
    refused: Option<Refusal>,
}

impl PredicateBasis {
    pub fn new(width: usize, delta: &[u64], limits: Limits) -> Result<Self, Refusal> {
        let words = width_words(width, limits)?;
        check_vector(delta, width, words)?;
        let mut budget = Budget::new(limits);
        let mut saved_delta = budget.vector(words)?;
        budget.op(words)?;
        saved_delta.extend_from_slice(delta);
        Ok(Self {
            width,
            words,
            limits,
            budget,
            delta: saved_delta,
            pivots: Vec::new(),
            source_ids: Vec::new(),
            refused: None,
        })
    }

    pub fn rank(&self) -> usize {
        self.pivots.len()
    }

    /// Returns true iff an independent row was added. Dependent rows still
    /// consume the source identity and row budget.
    pub fn insert(&mut self, row: &SourceRow) -> Result<bool, Refusal> {
        if let Some(reason) = self.refused {
            return Err(reason);
        }
        let result = self.insert_inner(row);
        if let Err(reason) = result {
            self.refused = Some(reason);
        }
        result
    }

    fn insert_inner(&mut self, row: &SourceRow) -> Result<bool, Refusal> {
        if self.source_ids.len() >= self.limits.max_rows {
            return Err(Refusal::RowLimit);
        }
        check_vector(&row.bits, self.width, self.words)?;
        self.budget.op(self.source_ids.len())?;
        if self.source_ids.contains(&row.source_id) {
            return Err(Refusal::DuplicateSource);
        }
        if dot(&row.bits, &self.delta, &mut self.budget)? {
            return Err(Refusal::InconsistentPredicate);
        }
        self.budget.push(&mut self.source_ids, row.source_id)?;
        let mut words = self.budget.vector(self.words)?;
        self.budget.op(self.words)?;
        words.extend_from_slice(&row.bits);
        let mut sources = self.budget.vector(1)?;
        sources.push(row.source_id);
        self.reduce(&mut words, &mut sources)?;
        let Some(pivot) = first_bit(&words, &mut self.budget)? else {
            return Ok(false);
        };
        self.budget.op(self.pivots.len())?;
        let at = self.pivots.partition_point(|p| p.pivot < pivot);
        self.budget.push(
            &mut self.pivots,
            Pivot {
                pivot,
                words,
                sources,
            },
        )?;
        self.pivots[at..].rotate_right(1);
        Ok(true)
    }

    fn reduce(&mut self, words: &mut [u64], sources: &mut Vec<u64>) -> Result<(), Refusal> {
        for p in &self.pivots {
            self.budget.op(1)?;
            if bit(words, p.pivot) {
                xor(words, &p.words, &mut self.budget)?;
                *sources = xor_sources(sources, &p.sources, &mut self.budget)?;
            }
        }
        Ok(())
    }

    pub fn query(&mut self, q: &[u64]) -> ConservationVerdict {
        if let Some(reason) = self.refused {
            return ConservationVerdict::Refused(reason);
        }
        self.query_inner(q)
            .unwrap_or_else(ConservationVerdict::Refused)
    }

    fn query_inner(&mut self, q: &[u64]) -> Result<ConservationVerdict, Refusal> {
        check_vector(q, self.width, self.words)?;
        if dot(q, &self.delta, &mut self.budget)? {
            return Ok(ConservationVerdict::ObservedMismatch);
        }
        let mut words = self.budget.vector(self.words)?;
        self.budget.op(self.words)?;
        words.extend_from_slice(q);
        let mut sources = Vec::new();
        self.reduce(&mut words, &mut sources)?;
        let Some(free_bit) = first_bit(&words, &mut self.budget)? else {
            return Ok(ConservationVerdict::Preserved { sources });
        };
        // The reduced query has zero coefficients at every pivot. Choose a
        // nonzero free coefficient, then solve pivot coordinates backwards.
        let mut vector = self.budget.vector(self.words)?;
        self.budget.op(self.words)?;
        vector.resize(self.words, 0);
        flip(&mut vector, free_bit);
        for p in self.pivots.iter().rev() {
            if dot(&p.words, &vector, &mut self.budget)? {
                flip(&mut vector, p.pivot);
            }
        }
        Ok(ConservationVerdict::AlgebraicCountermodel { vector })
    }
}

/// Independent verifier: accepts only certificates recomputed against the
/// supplied *original* rows. Never calls the eliminator or trusts its pivots.
/// Source IDs must be unique; a preserved certificate must use canonical,
/// strictly increasing IDs and recombine exactly to the queried predicate.
/// The caller must independently retain exact input rows and semantic delta;
/// a row ID or algebraic certificate cannot authenticate an arbitrary dataset.
pub fn verify(
    width: usize,
    delta: &[u64],
    rows: &[SourceRow],
    q: &[u64],
    verdict: &ConservationVerdict,
    limits: Limits,
) -> Result<(), Refusal> {
    let words = width_words(width, limits)?;
    check_vector(delta, width, words)?;
    check_vector(q, width, words)?;
    if rows.len() > limits.max_rows {
        return Err(Refusal::RowLimit);
    }
    let mut budget = Budget::new(limits);
    let mut ids = budget.vector(rows.len())?;
    for row in rows {
        check_vector(&row.bits, width, words)?;
        budget.op(ids.len())?;
        if ids.contains(&row.source_id) {
            return Err(Refusal::DuplicateSource);
        }
        ids.push(row.source_id);
        if dot(&row.bits, delta, &mut budget)? {
            return Err(Refusal::InconsistentPredicate);
        }
    }
    let observed = dot(q, delta, &mut budget)?;
    match verdict {
        ConservationVerdict::Preserved { sources } => {
            budget.op(sources.len())?;
            if observed || sources.len() > rows.len() || !sources.windows(2).all(|p| p[0] < p[1]) {
                return Err(Refusal::InvalidCertificate);
            }
            let mut sum = budget.vector(words)?;
            budget.op(words)?;
            sum.resize(words, 0);
            for id in sources {
                budget.op(rows.len())?;
                let row = rows
                    .iter()
                    .find(|r| r.source_id == *id)
                    .ok_or(Refusal::InvalidCertificate)?;
                xor(&mut sum, &row.bits, &mut budget)?;
            }
            budget.op(words)?;
            if sum == q {
                Ok(())
            } else {
                Err(Refusal::InvalidCertificate)
            }
        }
        ConservationVerdict::ObservedMismatch if observed => Ok(()),
        ConservationVerdict::AlgebraicCountermodel { vector } => {
            check_vector(vector, width, words)?;
            if observed || !dot(q, vector, &mut budget)? {
                return Err(Refusal::InvalidCertificate);
            }
            for row in rows {
                if dot(&row.bits, vector, &mut budget)? {
                    return Err(Refusal::InvalidCertificate);
                }
            }
            Ok(())
        }
        _ => Err(Refusal::InvalidCertificate),
    }
}

/// Membership in a plain GF(2) linear span. This interface is also suitable
/// for augmented feature/label rows. It makes no semantic conservation claim.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpanVerdict {
    Member { sources: Vec<u64> },
    NonMember { separator: Vec<u64> },
    Refused(Refusal),
}

impl PredicateBasis {
    /// A plain span uses the zero delta, which satisfies every homogeneous row.
    pub fn new_span(width: usize, limits: Limits) -> Result<Self, Refusal> {
        let words = width_words(width, limits)?;
        let mut budget = Budget::new(limits);
        let mut delta = budget.vector(words)?;
        budget.op(words)?;
        delta.resize(words, 0);
        Ok(Self {
            width,
            words,
            limits,
            budget,
            delta,
            pivots: Vec::new(),
            source_ids: Vec::new(),
            refused: None,
        })
    }

    /// Check membership without attaching a meaning to the actual delta.
    /// A nonzero-delta basis is not a plain-span input for this method.
    pub fn query_span(&mut self, q: &[u64]) -> SpanVerdict {
        if let Err(reason) = self.budget.op(self.words) {
            return SpanVerdict::Refused(reason);
        }
        if self.delta.iter().any(|&word| word != 0) {
            return SpanVerdict::Refused(Refusal::InvalidCertificate);
        }
        match self.query(q) {
            ConservationVerdict::Preserved { sources } => SpanVerdict::Member { sources },
            ConservationVerdict::AlgebraicCountermodel { vector } => {
                SpanVerdict::NonMember { separator: vector }
            }
            ConservationVerdict::Refused(reason) => SpanVerdict::Refused(reason),
            ConservationVerdict::ObservedMismatch => {
                SpanVerdict::Refused(Refusal::InvalidCertificate)
            }
        }
    }
}

/// Independent verification of span evidence, without semantic assumptions.
pub fn verify_span(
    width: usize,
    rows: &[SourceRow],
    q: &[u64],
    verdict: &SpanVerdict,
    limits: Limits,
) -> Result<(), Refusal> {
    let words = width_words(width, limits)?;
    check_vector(q, width, words)?;
    if rows.len() > limits.max_rows {
        return Err(Refusal::RowLimit);
    }
    let mut budget = Budget::new(limits);
    let mut ids = budget.vector(rows.len())?;
    for row in rows {
        check_vector(&row.bits, width, words)?;
        budget.op(ids.len())?;
        if ids.contains(&row.source_id) {
            return Err(Refusal::DuplicateSource);
        }
        ids.push(row.source_id);
    }
    match verdict {
        SpanVerdict::Member { sources } => {
            budget.op(sources.len())?;
            if sources.len() > rows.len() || !sources.windows(2).all(|p| p[0] < p[1]) {
                return Err(Refusal::InvalidCertificate);
            }
            let mut sum = budget.vector(words)?;
            budget.op(words)?;
            sum.resize(words, 0);
            for id in sources {
                budget.op(rows.len())?;
                let row = rows
                    .iter()
                    .find(|r| r.source_id == *id)
                    .ok_or(Refusal::InvalidCertificate)?;
                xor(&mut sum, &row.bits, &mut budget)?;
            }
            budget.op(words)?;
            if sum == q {
                Ok(())
            } else {
                Err(Refusal::InvalidCertificate)
            }
        }
        SpanVerdict::NonMember { separator } => {
            check_vector(separator, width, words)?;
            if !dot(q, separator, &mut budget)? {
                return Err(Refusal::InvalidCertificate);
            }
            for row in rows {
                if dot(&row.bits, separator, &mut budget)? {
                    return Err(Refusal::InvalidCertificate);
                }
            }
            Ok(())
        }
        SpanVerdict::Refused(_) => Err(Refusal::InvalidCertificate),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limits() -> Limits {
        Limits {
            max_width: 1024,
            max_rows: 1024,
            max_words: 1_000_000,
            max_operations: 10_000_000,
        }
    }

    fn row(source_id: u64, bits: &[u64]) -> SourceRow {
        SourceRow {
            source_id,
            bits: bits.to_vec(),
        }
    }

    #[test]
    fn full_provenance_xor_and_tamper() {
        let rows = [row(100, &[0b011]), row(87, &[0b101]), row(36, &[0b110])];
        let delta = semantic_delta(3, &[0b001], &[0b110], limits()).unwrap();
        let mut b = PredicateBasis::new(3, &delta, limits()).unwrap();
        assert_eq!(b.insert(&rows[0]), Ok(true));
        assert_eq!(b.insert(&rows[1]), Ok(true));
        assert_eq!(b.insert(&rows[2]), Ok(false));
        assert_eq!(b.rank(), 2);
        let actual = b.query(&[0b110]);
        assert_eq!(
            actual,
            ConservationVerdict::Preserved {
                sources: vec![87, 100]
            }
        );
        verify(3, &delta, &rows, &[0b110], &actual, limits()).unwrap();
        let forged = ConservationVerdict::Preserved { sources: vec![87] };
        assert_eq!(
            verify(3, &delta, &rows, &[0b110], &forged, limits()),
            Err(Refusal::InvalidCertificate)
        );
        let forged = ConservationVerdict::Preserved {
            sources: vec![87, 87, 100],
        };
        assert_eq!(
            verify(3, &delta, &rows, &[0b110], &forged, limits()),
            Err(Refusal::InvalidCertificate)
        );
        let changed = [row(100, &[0]), rows[1].clone(), rows[2].clone()];
        assert_eq!(
            verify(3, &delta, &changed, &[0b110], &actual, limits()),
            Err(Refusal::InvalidCertificate)
        );
    }

    #[test]
    fn dynamic_width_and_rows_above_128() {
        let width: usize = 515;
        let words = width.div_ceil(64);
        let delta = vec![0; words];
        let mut b = PredicateBasis::new(width, &delta, limits()).unwrap();
        let mut rows = Vec::new();
        let mut q = vec![0; words];
        // 300 independent rows with a multiword XOR certificate and
        // noncontiguous source IDs unrelated to their column indices.
        for i in 0..300 {
            let mut bits = vec![0; words];
            flip(&mut bits, 2 * i % 513);
            if i < 10 {
                // No assumption is made about IDs and feature columns.
                q.iter_mut().zip(&bits).for_each(|(a, x)| *a ^= x);
            }
            let r = row(90_000 + (i * 13) as u64, &bits);
            assert_eq!(b.insert(&r), Ok(true));
            rows.push(r);
        }
        assert_eq!(b.rank(), 300);
        let proof = b.query(&q);
        assert!(matches!(proof, ConservationVerdict::Preserved { .. }));
        verify(width, &delta, &rows, &q, &proof, limits()).unwrap();
        flip(&mut q, 514);
        let proof = b.query(&q);
        assert!(matches!(
            proof,
            ConservationVerdict::AlgebraicCountermodel { .. }
        ));
        verify(width, &delta, &rows, &q, &proof, limits()).unwrap();
    }

    #[test]
    fn observed_failure_is_not_an_algebraic_possibility() {
        let rows = [row(44, &[0b11])];
        let mut b = PredicateBasis::new(2, &[0b11], limits()).unwrap();
        b.insert(&rows[0]).unwrap();
        let proof = b.query(&[0b10]);
        assert_eq!(proof, ConservationVerdict::ObservedMismatch);
        verify(2, &[0b11], &rows, &[0b10], &proof, limits()).unwrap();
        assert_eq!(
            verify(2, &[0], &rows, &[0b10], &proof, limits()),
            Err(Refusal::InvalidCertificate)
        );
    }

    #[test]
    fn relaxed_monomial_separator_is_not_semantic_witness() {
        // Features x,y,xy. Preserve y and x XOR y; hence preserve x as
        // well. The relaxed separator changes xy with x,y fixed, impossible
        // for actual Boolean inputs. It must remain specifically algebraic.
        let rows = [row(7, &[0b010]), row(11, &[0b011])];
        let mut b = PredicateBasis::new(3, &[0], limits()).unwrap();
        for r in &rows {
            b.insert(r).unwrap();
        }
        let proof = b.query(&[0b100]);
        assert_eq!(
            proof,
            ConservationVerdict::AlgebraicCountermodel {
                vector: vec![0b100]
            }
        );
        verify(3, &[0], &rows, &[0b100], &proof, limits()).unwrap();
        for a in 0u64..4 {
            for z in 0u64..4 {
                let phi = |n: u64| n | (((n & 1) & ((n >> 1) & 1)) << 2);
                assert_ne!(phi(a) ^ phi(z), 0b100);
            }
        }
    }

    #[test]
    fn inconsistent_duplicate_padding_and_limits_fail_closed() {
        let mut b = PredicateBasis::new(3, &[1], limits()).unwrap();
        assert_eq!(b.insert(&row(1, &[1])), Err(Refusal::InconsistentPredicate));
        assert_eq!(
            b.query(&[0]),
            ConservationVerdict::Refused(Refusal::InconsistentPredicate)
        );
        let mut b = PredicateBasis::new_span(3, limits()).unwrap();
        b.insert(&row(9, &[1])).unwrap();
        assert_eq!(b.insert(&row(9, &[2])), Err(Refusal::DuplicateSource));
        assert_eq!(
            b.query_span(&[1]),
            SpanVerdict::Refused(Refusal::DuplicateSource)
        );
        let mut b = PredicateBasis::new_span(3, limits()).unwrap();
        assert_eq!(b.insert(&row(1, &[8])), Err(Refusal::InvalidVector));
        assert!(matches!(
            PredicateBasis::new(0, &[], limits()),
            Err(Refusal::InvalidWidth)
        ));
        assert_eq!(
            semantic_delta(65, &[0, 2], &[0, 0], limits()),
            Err(Refusal::InvalidVector)
        );
        let mut b = PredicateBasis::new_span(
            3,
            Limits {
                max_rows: 0,
                ..limits()
            },
        )
        .unwrap();
        assert_eq!(b.insert(&row(1, &[1])), Err(Refusal::RowLimit));
        let mut b = PredicateBasis::new_span(
            3,
            Limits {
                max_words: 1,
                ..limits()
            },
        )
        .unwrap();
        assert_eq!(b.insert(&row(1, &[1])), Err(Refusal::WordBudget));
        let mut b = PredicateBasis::new_span(
            3,
            Limits {
                max_operations: 1,
                ..limits()
            },
        )
        .unwrap();
        assert_eq!(b.insert(&row(1, &[1])), Err(Refusal::OperationBudget));
        let rows = [row(1, &[1])];
        let proof = SpanVerdict::Member { sources: vec![1] };
        assert_eq!(
            verify_span(
                3,
                &rows,
                &[1],
                &proof,
                Limits {
                    max_words: 0,
                    ..limits()
                }
            ),
            Err(Refusal::WordBudget)
        );
    }

    #[test]
    fn augmented_labels_consistency_and_unique_entailment() {
        let rows = [row(12, &[1, 1]), row(19, &[2, 0])];
        let mut b = PredicateBasis::new_span(65, limits()).unwrap();
        for r in &rows {
            b.insert(r).unwrap();
        }
        for (q, member) in [
            ([0, 1], false),
            ([3, 1], true),
            ([3, 0], false),
            ([4, 0], false),
            ([4, 1], false),
        ] {
            let proof = b.query_span(&q);
            assert_eq!(matches!(proof, SpanVerdict::Member { .. }), member);
            verify_span(65, &rows, &q, &proof, limits()).unwrap();
        }
        let impossible = row(23, &[1, 0]);
        b.insert(&impossible).unwrap();
        let rows = [rows[0].clone(), rows[1].clone(), impossible];
        let proof = b.query_span(&[0, 1]);
        assert!(matches!(proof, SpanVerdict::Member { .. }));
        verify_span(65, &rows, &[0, 1], &proof, limits()).unwrap();
        let forged = SpanVerdict::NonMember {
            separator: vec![0, 1],
        };
        assert_eq!(
            verify_span(65, &rows, &[0, 1], &forged, limits()),
            Err(Refusal::InvalidCertificate)
        );
    }

    #[test]
    fn exhaustive_small_span_vs_enumeration() {
        for a in 0..16u64 {
            for z in 0..16u64 {
                let rows = [row(23, &[a]), row(7, &[z])];
                let mut b = PredicateBasis::new_span(4, limits()).unwrap();
                for r in &rows {
                    b.insert(r).unwrap();
                }
                for q in 0..16u64 {
                    let proof = b.query_span(&[q]);
                    assert_eq!(
                        matches!(proof, SpanVerdict::Member { .. }),
                        [0, a, z, a ^ z].contains(&q)
                    );
                    verify_span(4, &rows, &[q], &proof, limits()).unwrap();
                }
            }
        }
    }
}

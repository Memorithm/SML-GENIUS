//! QWL-07A2 — exact associative memory over the native SML
//! [`BoundedAssociativeMemory`].
//!
//! This is an adapter, not a new memory: addressing, collision detection,
//! replacement and execution counters are the unmodified `sml-core`
//! implementation (`crates/sml-core/src/memory.rs`). The adapter adds only:
//!
//! * `(context, key bytes)` addressing, so two contexts never share a slot
//!   owner;
//! * a 32-bit independent witness stored in the value, so a 64-bit address
//!   alias is reported as [`ExactRead::Alias`] instead of a wrong hit;
//! * tombstones, because the native memory has no delete: a retraction is a
//!   write of a tombstone record and is therefore itself reversible;
//! * an exact byte codec ([`ValueCodec`]).

use sml_core::{
    memory::{BoundedAssociativeMemory, MemoryError, ReadOutcome, ReplacementPolicy, WriteOutcome},
    ExecutionCounters,
};

use crate::codec::{
    address, bytes_to_workspace, witness, workspace_to_bytes, CodecError, ContextId, Decoded,
    ValueCodec,
};

/// Result of an exact read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExactRead {
    /// Exact restitution of the last value written for this key.
    Hit { value: Vec<u8>, write_epoch: u64 },
    /// Nothing was ever stored at this address.
    Absent,
    /// The slot holds another key (direct-address collision).
    SlotHeldByOther,
    /// Same 64-bit address but a different witness: a hash alias, never
    /// returned as a value.
    Alias,
    /// The association was explicitly retracted.
    Retracted,
    /// Stored bits do not decode canonically (must stay zero in tests).
    Corrupt,
}

impl ExactRead {
    /// Returned value, only for an exact hit.
    #[must_use]
    pub fn value(&self) -> Option<&[u8]> {
        match self {
            Self::Hit { value, .. } => Some(value),
            _ => None,
        }
    }
}

/// Result of an exact write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExactWrite {
    Inserted,
    Updated,
    /// Collision under [`ReplacementPolicy::RejectCollision`]: nothing changed.
    Rejected,
    /// Collision under [`ReplacementPolicy::ReplaceExisting`]: another key was
    /// evicted (counted as an explicit, observable loss).
    Evicted,
}

/// Bounded exact associative memory partitioned by context.
#[derive(Debug, Clone)]
pub struct ExactAssociativeMemory {
    inner: BoundedAssociativeMemory,
    codec: ValueCodec,
    counters: ExecutionCounters,
}

impl ExactAssociativeMemory {
    pub fn new(
        capacity: usize,
        max_value_bytes: usize,
        replacement: ReplacementPolicy,
    ) -> Result<Self, ExactMemoryError> {
        let codec = ValueCodec::new(max_value_bytes)?;
        let inner = BoundedAssociativeMemory::new(capacity, codec.record_bits(), replacement)?;
        Ok(Self {
            inner,
            codec,
            counters: ExecutionCounters::default(),
        })
    }

    #[must_use]
    pub fn capacity(&self) -> usize {
        self.inner.capacity()
    }

    #[must_use]
    pub fn occupied(&self) -> usize {
        self.inner.occupied_slots()
    }

    /// Canonical storage bits as accounted by `sml-core` (not heap size).
    #[must_use]
    pub fn semantic_bits(&self) -> u128 {
        self.inner.semantic_bits()
    }

    #[must_use]
    pub const fn counters(&self) -> &ExecutionCounters {
        &self.counters
    }

    #[must_use]
    pub const fn codec(&self) -> ValueCodec {
        self.codec
    }

    pub fn write(
        &mut self,
        context: ContextId,
        key: &[u8],
        value: &[u8],
    ) -> Result<ExactWrite, ExactMemoryError> {
        let record = self.codec.encode_live(witness(context, key), value)?;
        self.write_record(context, key, &record)
    }

    /// Writes a tombstone. A later [`Self::write`] restores the association.
    pub fn retract(
        &mut self,
        context: ContextId,
        key: &[u8],
    ) -> Result<ExactWrite, ExactMemoryError> {
        let record = self.codec.encode_tombstone(witness(context, key));
        self.write_record(context, key, &record)
    }

    fn write_record(
        &mut self,
        context: ContextId,
        key: &[u8],
        record: &[u8],
    ) -> Result<ExactWrite, ExactMemoryError> {
        let outcome = self.inner.write(
            address(context, key),
            bytes_to_workspace(record),
            &mut self.counters,
        )?;
        Ok(match outcome {
            WriteOutcome::Inserted { .. } => ExactWrite::Inserted,
            WriteOutcome::Updated { .. } => ExactWrite::Updated,
            WriteOutcome::CollisionRejected { .. } => ExactWrite::Rejected,
            WriteOutcome::Replaced { .. } => ExactWrite::Evicted,
        })
    }

    pub fn read(&mut self, context: ContextId, key: &[u8]) -> ExactRead {
        match self.inner.read(address(context, key), &mut self.counters) {
            ReadOutcome::EmptyMiss { .. } => ExactRead::Absent,
            ReadOutcome::KeyMismatch { .. } => ExactRead::SlotHeldByOther,
            ReadOutcome::Hit {
                value, write_epoch, ..
            } => match self.codec.decode(&workspace_to_bytes(&value)) {
                Decoded::Live {
                    witness: w,
                    payload,
                } if w == witness(context, key) => ExactRead::Hit {
                    value: payload,
                    write_epoch,
                },
                Decoded::Tombstone { witness: w } if w == witness(context, key) => {
                    ExactRead::Retracted
                }
                Decoded::Live { .. } | Decoded::Tombstone { .. } => ExactRead::Alias,
                Decoded::Malformed => ExactRead::Corrupt,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExactMemoryError {
    Codec(CodecError),
    Memory(MemoryError),
}

impl From<CodecError> for ExactMemoryError {
    fn from(value: CodecError) -> Self {
        Self::Codec(value)
    }
}

impl From<MemoryError> for ExactMemoryError {
    fn from(value: MemoryError) -> Self {
        Self::Memory(value)
    }
}

impl core::fmt::Display for ExactMemoryError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for ExactMemoryError {}

#[cfg(test)]
mod tests {
    use super::*;

    const C0: ContextId = ContextId(0);
    const C1: ContextId = ContextId(1);

    fn mem(capacity: usize, policy: ReplacementPolicy) -> ExactAssociativeMemory {
        ExactAssociativeMemory::new(capacity, 32, policy).unwrap()
    }

    #[test]
    fn write_read_update_and_exact_restitution() {
        let mut m = mem(64, ReplacementPolicy::RejectCollision);
        assert_eq!(
            m.write(C0, b"capital:FR", b"Paris").unwrap(),
            ExactWrite::Inserted
        );
        assert_eq!(m.read(C0, b"capital:FR").value(), Some(&b"Paris"[..]));
        assert_eq!(
            m.write(C0, b"capital:FR", b"Lyon").unwrap(),
            ExactWrite::Updated
        );
        assert_eq!(m.read(C0, b"capital:FR").value(), Some(&b"Lyon"[..]));
        let bytes = [0_u8, 1, 0, 255, 0];
        m.write(C0, b"bin", &bytes).unwrap();
        assert_eq!(m.read(C0, b"bin").value(), Some(&bytes[..]));
    }

    #[test]
    fn absent_keys_are_never_hits() {
        let mut m = mem(1024, ReplacementPolicy::RejectCollision);
        m.write(C0, b"a", b"1").unwrap();
        for i in 0..200_u32 {
            let key = format!("missing-{i}");
            let read = m.read(C0, key.as_bytes());
            assert!(
                matches!(read, ExactRead::Absent | ExactRead::SlotHeldByOther),
                "{read:?}"
            );
        }
    }

    #[test]
    fn contexts_are_separated() {
        let mut m = mem(256, ReplacementPolicy::RejectCollision);
        m.write(C0, b"k", b"zero").unwrap();
        m.write(C1, b"k", b"one").unwrap();
        assert_eq!(m.read(C0, b"k").value(), Some(&b"zero"[..]));
        assert_eq!(m.read(C1, b"k").value(), Some(&b"one"[..]));
        assert!(m.read(ContextId(2), b"k").value().is_none());
    }

    #[test]
    fn collisions_are_explicit_under_both_policies() {
        // Capacity 1 forces every distinct key into the same slot.
        let mut reject = mem(1, ReplacementPolicy::RejectCollision);
        reject.write(C0, b"first", b"1").unwrap();
        assert_eq!(
            reject.write(C0, b"second", b"2").unwrap(),
            ExactWrite::Rejected
        );
        assert_eq!(reject.read(C0, b"first").value(), Some(&b"1"[..]));
        assert_eq!(reject.read(C0, b"second"), ExactRead::SlotHeldByOther);
        assert_eq!(reject.counters().memory_collisions, 1);

        let mut replace = mem(1, ReplacementPolicy::ReplaceExisting);
        replace.write(C0, b"first", b"1").unwrap();
        assert_eq!(
            replace.write(C0, b"second", b"2").unwrap(),
            ExactWrite::Evicted
        );
        assert_eq!(replace.read(C0, b"second").value(), Some(&b"2"[..]));
        assert_eq!(replace.read(C0, b"first"), ExactRead::SlotHeldByOther);
        assert_eq!(replace.counters().memory_replacements, 1);
    }

    #[test]
    fn retraction_is_reversible() {
        let mut m = mem(64, ReplacementPolicy::RejectCollision);
        m.write(C0, b"k", b"v1").unwrap();
        m.retract(C0, b"k").unwrap();
        assert_eq!(m.read(C0, b"k"), ExactRead::Retracted);
        m.write(C0, b"k", b"v2").unwrap();
        assert_eq!(m.read(C0, b"k").value(), Some(&b"v2"[..]));
    }

    #[test]
    fn oversize_values_are_rejected_without_side_effect() {
        let mut m = ExactAssociativeMemory::new(8, 4, ReplacementPolicy::RejectCollision).unwrap();
        assert!(m.write(C0, b"k", b"too long").is_err());
        assert_eq!(m.occupied(), 0);
        assert_eq!(m.read(C0, b"k"), ExactRead::Absent);
    }

    #[test]
    fn storage_accounting_is_the_native_one() {
        let m = mem(16, ReplacementPolicy::RejectCollision);
        let native = BoundedAssociativeMemory::new(
            16,
            m.codec().record_bits(),
            ReplacementPolicy::RejectCollision,
        )
        .unwrap();
        assert_eq!(m.semantic_bits(), native.semantic_bits());
    }
}

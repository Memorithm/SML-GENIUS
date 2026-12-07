//! QWL-07A3 — rewritable Delta-KV associative memory over the native SML
//! [`DeltaKvMemory`] (`crates/sml-core/src/delta_kv.rs`).
//!
//! The update rule is the unmodified native normalized delta rule
//! `M <- M + eta * k^T (v - kM) / ||k||^2` in signed Q12 with explicit
//! saturation counters. This adapter only defines how `(context, key)` becomes
//! a key vector and how bytes become a target vector:
//!
//! * key: a deterministic pseudo-random `{-1,+1}` vector (Q12) seeded by the
//!   context-separated address — distinct keys are only *nearly* orthogonal,
//!   which is exactly the interference this experiment measures;
//! * target: the [`ValueCodec`] record, one `{-1,+1}` coordinate per bit;
//! * read: sign decoding, then the codec witness check. A record whose margin
//!   is below `min_margin_q12` or whose witness does not match is reported as
//!   not recalled instead of guessed.
//!
//! Delta-KV is *not* a replacement for the internal Qwen4 KV cache: it is a
//! bounded superposed matrix whose capacity is limited by key interference.

use sml_core::delta_kv::{DeltaKvCounters, DeltaKvError, DeltaKvMemory, DELTA_KV_ONE};

use crate::codec::{
    address, bits_to_bytes, bytes_to_bits, witness, CodecError, ContextId, Decoded, SplitMix64,
    ValueCodec,
};

/// Read result of the Delta-KV adapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeltaRead {
    /// Decoded value with the minimum absolute coordinate margin (Q12).
    Recalled { value: Vec<u8>, min_margin_q12: i32 },
    /// Witness matches and the record is a tombstone.
    Retracted,
    /// Margin below threshold, malformed record or witness mismatch.
    NotRecalled { min_margin_q12: i32 },
}

impl DeltaRead {
    #[must_use]
    pub fn value(&self) -> Option<&[u8]> {
        match self {
            Self::Recalled { value, .. } => Some(value),
            _ => None,
        }
    }
}

/// Bounded rewritable Delta-KV memory partitioned by context.
#[derive(Debug, Clone)]
pub struct DeltaAssociativeMemory {
    inner: DeltaKvMemory,
    codec: ValueCodec,
    learning_rate_q12: u16,
    min_margin_q12: i32,
    counters: DeltaKvCounters,
    writes: u64,
}

impl DeltaAssociativeMemory {
    /// `key_dim` is the superposition width. `learning_rate_q12` is in
    /// `1..=4096` (4096 = full-rate correction of the current key).
    pub fn new(
        key_dim: usize,
        max_value_bytes: usize,
        learning_rate_q12: u16,
        min_margin_q12: i32,
    ) -> Result<Self, DeltaMemoryError> {
        let codec = ValueCodec::new(max_value_bytes)?;
        if learning_rate_q12 == 0 {
            return Err(DeltaMemoryError::ZeroLearningRate);
        }
        let inner = DeltaKvMemory::new(key_dim, codec.record_bits())?;
        Ok(Self {
            inner,
            codec,
            learning_rate_q12,
            min_margin_q12: min_margin_q12.max(0),
            counters: DeltaKvCounters::default(),
            writes: 0,
        })
    }

    #[must_use]
    pub fn key_dim(&self) -> usize {
        self.inner.key_dim()
    }

    #[must_use]
    pub fn semantic_bits(&self) -> u128 {
        self.inner.semantic_bits()
    }

    #[must_use]
    pub const fn counters(&self) -> &DeltaKvCounters {
        &self.counters
    }

    #[must_use]
    pub const fn writes(&self) -> u64 {
        self.writes
    }

    /// Deterministic `{-1,+1}` Q12 key vector for `(context, key)`.
    #[must_use]
    pub fn key_vector(&self, context: ContextId, key: &[u8]) -> Vec<i16> {
        let mut rng = SplitMix64::new(address(context, key));
        let mut out = Vec::with_capacity(self.key_dim());
        let mut word = 0_u64;
        for i in 0..self.key_dim() {
            if i % 64 == 0 {
                word = rng.next_u64();
            }
            out.push(if (word >> (i % 64)) & 1 == 1 {
                DELTA_KV_ONE
            } else {
                -DELTA_KV_ONE
            });
        }
        out
    }

    fn target(record: &[u8]) -> Vec<i16> {
        bytes_to_bits(record)
            .into_iter()
            .map(|b| if b { DELTA_KV_ONE } else { -DELTA_KV_ONE })
            .collect()
    }

    pub fn write(
        &mut self,
        context: ContextId,
        key: &[u8],
        value: &[u8],
    ) -> Result<(), DeltaMemoryError> {
        let record = self.codec.encode_live(witness(context, key), value)?;
        self.update(context, key, &record)
    }

    /// Superposes a tombstone record. Reversible by a later write.
    pub fn retract(&mut self, context: ContextId, key: &[u8]) -> Result<(), DeltaMemoryError> {
        let record = self.codec.encode_tombstone(witness(context, key));
        self.update(context, key, &record)
    }

    fn update(
        &mut self,
        context: ContextId,
        key: &[u8],
        record: &[u8],
    ) -> Result<(), DeltaMemoryError> {
        let k = self.key_vector(context, key);
        self.inner.update(
            &k,
            &Self::target(record),
            self.learning_rate_q12,
            &mut self.counters,
        )?;
        self.writes += 1;
        Ok(())
    }

    pub fn read(&mut self, context: ContextId, key: &[u8]) -> Result<DeltaRead, DeltaMemoryError> {
        let k = self.key_vector(context, key);
        let prediction = self.inner.read(&k, &mut self.counters)?;
        let min_margin_q12 = prediction.iter().map(|p| p.abs()).min().unwrap_or(0);
        let bits: Vec<bool> = prediction.iter().map(|&p| p > 0).collect();
        if min_margin_q12 < self.min_margin_q12 {
            return Ok(DeltaRead::NotRecalled { min_margin_q12 });
        }
        let w = witness(context, key);
        Ok(match self.codec.decode(&bits_to_bytes(&bits)) {
            Decoded::Live { witness, payload } if witness == w => DeltaRead::Recalled {
                value: payload,
                min_margin_q12,
            },
            Decoded::Tombstone { witness } if witness == w => DeltaRead::Retracted,
            _ => DeltaRead::NotRecalled { min_margin_q12 },
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeltaMemoryError {
    Codec(CodecError),
    DeltaKv(DeltaKvError),
    ZeroLearningRate,
}

impl From<CodecError> for DeltaMemoryError {
    fn from(value: CodecError) -> Self {
        Self::Codec(value)
    }
}

impl From<DeltaKvError> for DeltaMemoryError {
    fn from(value: DeltaKvError) -> Self {
        Self::DeltaKv(value)
    }
}

impl core::fmt::Display for DeltaMemoryError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for DeltaMemoryError {}

#[cfg(test)]
mod tests {
    use super::*;

    const C0: ContextId = ContextId(0);

    fn mem(dim: usize) -> DeltaAssociativeMemory {
        DeltaAssociativeMemory::new(dim, 8, 4096, 0).unwrap()
    }

    #[test]
    fn single_full_rate_write_is_recalled_exactly() {
        let mut m = mem(256);
        m.write(C0, b"k", b"value").unwrap();
        assert_eq!(m.read(C0, b"k").unwrap().value(), Some(&b"value"[..]));
    }

    #[test]
    fn rewrite_replaces_the_old_value() {
        let mut m = mem(256);
        m.write(C0, b"k", b"old").unwrap();
        m.write(C0, b"k", b"new").unwrap();
        assert_eq!(m.read(C0, b"k").unwrap().value(), Some(&b"new"[..]));
    }

    #[test]
    fn unseen_keys_are_not_recalled_with_witness_check() {
        let mut m = mem(256);
        for i in 0..8_u32 {
            m.write(C0, format!("k{i}").as_bytes(), b"v").unwrap();
        }
        let mut false_recalls = 0;
        for i in 0..200_u32 {
            if m.read(C0, format!("absent{i}").as_bytes())
                .unwrap()
                .value()
                .is_some()
            {
                false_recalls += 1;
            }
        }
        assert_eq!(false_recalls, 0);
    }

    #[test]
    fn few_keys_coexist_and_overload_degrades_measurably() {
        let mut small = mem(256);
        for i in 0..4_u32 {
            small
                .write(C0, format!("k{i}").as_bytes(), &[i as u8; 4])
                .unwrap();
        }
        for i in 0..4_u32 {
            assert_eq!(
                small.read(C0, format!("k{i}").as_bytes()).unwrap().value(),
                Some(&[i as u8; 4][..])
            );
        }
        // Far beyond capacity (dim 32, 256 keys): recall must collapse and the
        // adapter must say so rather than return confident garbage.
        let mut tiny = DeltaAssociativeMemory::new(32, 8, 4096, 0).unwrap();
        for i in 0..256_u32 {
            tiny.write(C0, format!("k{i}").as_bytes(), &i.to_le_bytes())
                .unwrap();
        }
        let recalled = (0..256_u32)
            .filter(|i| {
                tiny.read(C0, format!("k{i}").as_bytes()).unwrap().value()
                    == Some(&i.to_le_bytes()[..])
            })
            .count();
        assert!(recalled < 128, "recalled {recalled}");
    }

    #[test]
    fn retraction_and_margin_threshold() {
        let mut m = mem(256);
        m.write(C0, b"k", b"v").unwrap();
        m.retract(C0, b"k").unwrap();
        assert_eq!(m.read(C0, b"k").unwrap(), DeltaRead::Retracted);
        let mut strict = DeltaAssociativeMemory::new(256, 8, 4096, i32::MAX).unwrap();
        strict.write(C0, b"k", b"v").unwrap();
        assert!(matches!(
            strict.read(C0, b"k").unwrap(),
            DeltaRead::NotRecalled { .. }
        ));
        assert!(DeltaAssociativeMemory::new(256, 8, 0, 0).is_err());
    }
}

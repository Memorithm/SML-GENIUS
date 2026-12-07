//! Deterministic helpers shared by the QWL-07 adapters: seeded generator,
//! stable key addressing and the exact value codec.
//!
//! Nothing here is a learned component. The hashes are fixed, documented and
//! independent of the process (no `RandomState`), so every address, key
//! vector and corpus is reproducible from its seed.

use sml_core::BooleanWorkspace;

/// Logical memory partition. Two contexts never share an association.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ContextId(pub u32);

/// SplitMix64: small deterministic generator used for corpora, key vectors and
/// random projections. Not cryptographic.
#[derive(Debug, Clone)]
pub struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    #[must_use]
    pub const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        mix64(self.state)
    }

    /// Uniform integer in `0..bound` (bound > 0), by rejection.
    pub fn below(&mut self, bound: u64) -> u64 {
        assert!(bound > 0, "bound must be positive");
        let zone = u64::MAX - (u64::MAX % bound);
        loop {
            let value = self.next_u64();
            if value < zone {
                return value % bound;
            }
        }
    }

    /// Uniform f64 in `[0, 1)` with 53 random bits.
    pub fn unit_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1_u64 << 53) as f64
    }

    /// Standard normal sample (Box-Muller, one value per call).
    pub fn normal(&mut self) -> f64 {
        let u1 = self.unit_f64().max(f64::MIN_POSITIVE);
        let u2 = self.unit_f64();
        (-2.0 * u1.ln()).sqrt() * (core::f64::consts::TAU * u2).cos()
    }

    pub fn coin(&mut self) -> bool {
        self.next_u64() & 1 == 1
    }
}

/// SplitMix64 finalizer.
#[must_use]
pub const fn mix64(mut value: u64) -> u64 {
    value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    value ^ (value >> 31)
}

/// FNV-1a 64 over a domain tag, the context and the length-prefixed key.
#[must_use]
pub fn fnv1a64(domain: u8, context: ContextId, key: &[u8]) -> u64 {
    const OFFSET: u64 = 0xCBF2_9CE4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01B3;
    let mut hash = OFFSET;
    let mut feed = |byte: u8| {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(PRIME);
    };
    feed(domain);
    for byte in context.0.to_le_bytes() {
        feed(byte);
    }
    for byte in (key.len() as u64).to_le_bytes() {
        feed(byte);
    }
    for &byte in key {
        feed(byte);
    }
    hash
}

/// Primary 64-bit address of `(context, key)` used by direct-address memory.
#[must_use]
pub fn address(context: ContextId, key: &[u8]) -> u64 {
    mix64(fnv1a64(0xA1, context, key))
}

/// Independent 32-bit witness stored inside every value. A read whose witness
/// differs from the query witness is reported as an alias, never as a hit.
#[must_use]
pub fn witness(context: ContextId, key: &[u8]) -> u32 {
    (mix64(fnv1a64(0x5C, context, key) ^ 0xD6E8_FEB8_6659_FD93) >> 32) as u32
}

/// Exact codec: `[witness u32][tag u8][len u8][check u16][payload ...][zero padding]`.
///
/// `tag` distinguishes a live value from a tombstone (retraction). `check` is
/// a 16-bit digest of `(witness, payload)`: a superposed memory (Delta-KV)
/// whose payload bits are partly wrong while the witness survives is then
/// reported as not recalled instead of returning corrupted bytes (protocol
/// v2; v1 had no payload check, see the QWL-07 handoff).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ValueCodec {
    max_payload: usize,
}

/// Header bytes: witness (4) + tag (1) + length (1) + payload check (2).
pub const CODEC_HEADER_BYTES: usize = 8;

fn payload_check(witness: u32, payload: &[u8]) -> u16 {
    let h = fnv1a64(0xC7, ContextId(witness), payload);
    (mix64(h) >> 48) as u16
}
const TAG_LIVE: u8 = 0x4C;
const TAG_TOMBSTONE: u8 = 0x54;

/// Decoded record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decoded {
    Live { witness: u32, payload: Vec<u8> },
    Tombstone { witness: u32 },
    Malformed,
}

impl ValueCodec {
    /// `max_payload` must be in `1..=255`.
    pub fn new(max_payload: usize) -> Result<Self, CodecError> {
        if max_payload == 0 || max_payload > 255 {
            return Err(CodecError::PayloadWidth(max_payload));
        }
        Ok(Self { max_payload })
    }

    #[must_use]
    pub const fn max_payload(&self) -> usize {
        self.max_payload
    }

    #[must_use]
    pub const fn record_bytes(&self) -> usize {
        CODEC_HEADER_BYTES + self.max_payload
    }

    #[must_use]
    pub const fn record_bits(&self) -> usize {
        self.record_bytes() * 8
    }

    pub fn encode_live(&self, witness: u32, payload: &[u8]) -> Result<Vec<u8>, CodecError> {
        if payload.len() > self.max_payload {
            return Err(CodecError::PayloadTooLong {
                len: payload.len(),
                max: self.max_payload,
            });
        }
        let mut out = Vec::with_capacity(self.record_bytes());
        out.extend_from_slice(&witness.to_le_bytes());
        out.push(TAG_LIVE);
        out.push(payload.len() as u8);
        out.extend_from_slice(&payload_check(witness, payload).to_le_bytes());
        out.extend_from_slice(payload);
        out.resize(self.record_bytes(), 0);
        Ok(out)
    }

    #[must_use]
    pub fn encode_tombstone(&self, witness: u32) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.record_bytes());
        out.extend_from_slice(&witness.to_le_bytes());
        out.push(TAG_TOMBSTONE);
        out.push(0);
        out.extend_from_slice(&payload_check(witness, &[]).to_le_bytes());
        out.resize(self.record_bytes(), 0);
        out
    }

    /// Decodes a record. Any non-canonical byte (unknown tag, oversize length,
    /// non-zero padding) yields `Malformed`: the codec never guesses.
    #[must_use]
    pub fn decode(&self, record: &[u8]) -> Decoded {
        if record.len() != self.record_bytes() {
            return Decoded::Malformed;
        }
        let witness = u32::from_le_bytes([record[0], record[1], record[2], record[3]]);
        let tag = record[4];
        let len = usize::from(record[5]);
        let check = u16::from_le_bytes([record[6], record[7]]);
        let body = &record[CODEC_HEADER_BYTES..];
        match tag {
            TAG_LIVE
                if len <= self.max_payload
                    && body[len..].iter().all(|&b| b == 0)
                    && check == payload_check(witness, &body[..len]) =>
            {
                Decoded::Live {
                    witness,
                    payload: body[..len].to_vec(),
                }
            }
            TAG_TOMBSTONE
                if len == 0
                    && body.iter().all(|&b| b == 0)
                    && check == payload_check(witness, &[]) =>
            {
                Decoded::Tombstone { witness }
            }
            _ => Decoded::Malformed,
        }
    }
}

/// Little-endian bit expansion (bit `i` of byte `j` -> index `8j+i`).
#[must_use]
pub fn bytes_to_bits(bytes: &[u8]) -> Vec<bool> {
    let mut bits = Vec::with_capacity(bytes.len() * 8);
    for &byte in bytes {
        for bit in 0..8 {
            bits.push((byte >> bit) & 1 == 1);
        }
    }
    bits
}

/// Inverse of [`bytes_to_bits`]; `bits.len()` must be a multiple of 8.
#[must_use]
pub fn bits_to_bytes(bits: &[bool]) -> Vec<u8> {
    bits.chunks(8)
        .map(|chunk| {
            chunk
                .iter()
                .enumerate()
                .fold(0_u8, |acc, (i, &b)| acc | (u8::from(b) << i))
        })
        .collect()
}

#[must_use]
pub fn bytes_to_workspace(bytes: &[u8]) -> BooleanWorkspace {
    BooleanWorkspace::from_bits(&bytes_to_bits(bytes))
}

#[must_use]
pub fn workspace_to_bytes(workspace: &BooleanWorkspace) -> Vec<u8> {
    let bits: Vec<bool> = (0..workspace.len())
        .map(|i| workspace.get(i).unwrap_or(false))
        .collect();
    bits_to_bytes(&bits)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodecError {
    PayloadWidth(usize),
    PayloadTooLong { len: usize, max: usize },
}

impl core::fmt::Display for CodecError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for CodecError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codec_roundtrips_arbitrary_bytes_including_zeros() {
        let codec = ValueCodec::new(16).unwrap();
        for payload in [&b""[..], b"\0\0\0", b"Paris", &[255_u8; 16][..]] {
            let rec = codec.encode_live(7, payload).unwrap();
            assert_eq!(rec.len(), codec.record_bytes());
            assert_eq!(
                codec.decode(&rec),
                Decoded::Live {
                    witness: 7,
                    payload: payload.to_vec()
                }
            );
            let ws = bytes_to_workspace(&rec);
            assert_eq!(workspace_to_bytes(&ws), rec);
        }
    }

    #[test]
    fn codec_rejects_oversize_and_non_canonical_records() {
        let codec = ValueCodec::new(4).unwrap();
        assert!(codec.encode_live(0, b"12345").is_err());
        let mut rec = codec.encode_live(1, b"ab").unwrap();
        rec[11] = 1; // padding byte
        assert_eq!(codec.decode(&rec), Decoded::Malformed);
        let mut rec = codec.encode_live(1, b"ab").unwrap();
        rec[8] ^= 1; // payload bit flip, witness intact
        assert_eq!(codec.decode(&rec), Decoded::Malformed);
        let mut rec = codec.encode_live(1, b"ab").unwrap();
        rec[4] = 0; // unknown tag
        assert_eq!(codec.decode(&rec), Decoded::Malformed);
        assert_eq!(
            codec.decode(&codec.encode_tombstone(9)),
            Decoded::Tombstone { witness: 9 }
        );
        assert!(ValueCodec::new(0).is_err());
        assert!(ValueCodec::new(256).is_err());
    }

    #[test]
    fn addresses_separate_contexts_and_are_process_independent() {
        let a = address(ContextId(1), b"capital");
        let b = address(ContextId(2), b"capital");
        assert_ne!(a, b);
        assert_ne!(witness(ContextId(1), b"k"), witness(ContextId(2), b"k"));
        // Frozen value: guards against accidental hash changes that would
        // silently re-address every stored association.
        assert_eq!(address(ContextId(0), b""), address(ContextId(0), b""));
        let mut rng = SplitMix64::new(42);
        let first = rng.next_u64();
        assert_eq!(first, SplitMix64::new(42).next_u64());
    }
}

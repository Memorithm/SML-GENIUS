//! Boolean word meanings. A word is a 256-bit signature and two class numbers
//! learned from public bilingual text. Comparison is a XOR and a population
//! count; no dense vector and no floating point enters inference.
use std::{io, path::Path};

pub const WORDS: usize = 4;
const RECORD: usize = 8 + 8 * WORDS + 4;
const MAGIC: &[u8; 8] = b"SML25S02";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Meaning {
    pub bits: [u64; WORDS],
    /// Coarse class, 1..=64. Zero stands for an unknown word.
    pub coarse: u8,
    /// Rounded `ln(corpus tokens / occurrences)`, the weight of the word.
    pub rarity: u8,
    /// Fine class, 1..=1024.
    pub fine: u16,
}
impl Meaning {
    /// Agreement in [-1, 1].
    pub fn similarity(&self, other: &Self) -> f32 {
        if self.coarse == 0 || other.coarse == 0 {
            return 0.;
        }
        let d: u32 = self
            .bits
            .iter()
            .zip(&other.bits)
            .map(|(a, b)| (a ^ b).count_ones())
            .sum();
        1. - d as f32 / (32 * WORDS) as f32
    }
}
#[derive(Default)]
pub struct Signatures {
    keys: Vec<u64>,
    values: Vec<Meaning>,
}
pub fn key(word: &str) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in word.bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
    }
    h
}
impl Signatures {
    pub fn new(mut rows: Vec<(String, Meaning)>) -> Self {
        rows.sort_by_key(|r| key(&r.0));
        rows.dedup_by_key(|r| key(&r.0));
        Self {
            keys: rows.iter().map(|r| key(&r.0)).collect(),
            values: rows.into_iter().map(|r| r.1).collect(),
        }
    }
    pub fn len(&self) -> usize {
        self.keys.len()
    }
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }
    /// Position in the table plus one, zero when the word is unknown.
    pub fn index(&self, word: &str) -> u32 {
        self.keys
            .binary_search(&key(word))
            .map_or(0, |i| i as u32 + 1)
    }
    pub fn at(&self, index: u32) -> Meaning {
        (index as usize)
            .checked_sub(1)
            .map_or_else(Meaning::default, |i| self.values[i])
    }
    pub fn get(&self, word: &str) -> Meaning {
        self.at(self.index(word))
    }
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(16 + self.keys.len() * RECORD);
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&(self.keys.len() as u64).to_le_bytes());
        for (k, v) in self.keys.iter().zip(&self.values) {
            out.extend_from_slice(&k.to_le_bytes());
            for w in v.bits {
                out.extend_from_slice(&w.to_le_bytes());
            }
            out.extend_from_slice(&[v.coarse, v.rarity]);
            out.extend_from_slice(&v.fine.to_le_bytes());
        }
        out
    }
    pub fn decode(b: &[u8]) -> Option<Self> {
        let rest = b.strip_prefix(MAGIC)?;
        let n = u64::from_le_bytes(rest.get(..8)?.try_into().ok()?) as usize;
        let rest = &rest[8..];
        if n > 1 << 20 || rest.len() != n * RECORD {
            return None;
        }
        let word =
            |r: &[u8], i: usize| u64::from_le_bytes(r[i..i + 8].try_into().unwrap_or([0; 8]));
        let mut out = Self::default();
        for r in rest.chunks_exact(RECORD) {
            let k = word(r, 0);
            if out.keys.last().is_some_and(|p| *p >= k) {
                return None;
            }
            out.keys.push(k);
            let at = 8 + 8 * WORDS;
            out.values.push(Meaning {
                bits: std::array::from_fn(|i| word(r, 8 + 8 * i)),
                coarse: r[at],
                rarity: r[at + 1],
                fine: u16::from_le_bytes([r[at + 2], r[at + 3]]),
            });
        }
        Some(out)
    }
    pub fn load(path: &Path) -> io::Result<Self> {
        Self::decode(&std::fs::read(path)?).ok_or_else(|| io::Error::other("invalid signatures"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn canonical_image_and_similarity() {
        let m = |x: u64, c| Meaning {
            bits: [x, 0, 0, 0],
            coarse: c,
            rarity: 5,
            fine: c.into(),
        };
        let s = Signatures::new(vec![("chat".into(), m(3, 1)), ("cat".into(), m(1, 1))]);
        let b = s.encode();
        let r = Signatures::decode(&b).unwrap();
        assert_eq!(r.encode(), b);
        assert!(Signatures::decode(&b[..b.len() - 1]).is_none());
        assert!(r.get("cat").similarity(&r.get("chat")) > 0.98);
        assert_eq!(r.get("unknown").similarity(&r.get("cat")), 0.);
    }
}

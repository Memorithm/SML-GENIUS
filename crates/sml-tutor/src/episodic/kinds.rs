//! Boolean kind relation between nouns, and the French to English word map
//! that lets both languages share it. `earring` is a `jewelry`; `boucle` is
//! first read as `earring`. The relation decides membership when distinct
//! observations are counted; it never supplies a value.
use super::{
    lexicon,
    signature::key,
    text::{self, Token},
};
use std::{io, path::Path};

const MAGIC: &[u8; 8] = b"SML25K01";

/// Key of the concept of a surface word.
pub fn concept(word: &str) -> u32 {
    key(lexicon::concept(&text::lemma(word))) as u32
}
#[derive(Default, Debug, PartialEq, Eq)]
pub struct Kinds {
    /// `(member, kind)`, sorted.
    pairs: Vec<(u32, u32)>,
    /// `(french, english concept)`, sorted.
    words: Vec<(u32, String)>,
}
impl Kinds {
    pub fn new(mut pairs: Vec<(u32, u32)>, mut words: Vec<(u32, String)>) -> Self {
        pairs.sort_unstable();
        pairs.dedup();
        words.sort_unstable();
        words.dedup_by_key(|v| v.0);
        Self { pairs, words }
    }
    pub fn len(&self) -> usize {
        self.pairs.len()
    }
    pub fn is_empty(&self) -> bool {
        self.pairs.is_empty()
    }
    /// English reading of a French concept.
    fn reading(&self, c: u32) -> Option<&str> {
        let i = self.words.binary_search_by_key(&c, |v| v.0).ok()?;
        Some(&self.words[i].1)
    }
    fn read(&self, c: u32) -> u32 {
        self.reading(c).map_or(c, |w| key(w) as u32)
    }
    /// Give the words of both languages one lemma.
    pub fn bridge(&self, tokens: &mut [Token]) {
        for t in tokens {
            let c = key(lexicon::concept(&t.lemma)) as u32;
            if let Some(w) = self.reading(c) {
                t.lemma = w.to_owned();
            }
        }
    }
    pub fn is_a(&self, member: u32, kind: u32) -> bool {
        let (a, b) = (self.read(member), self.read(kind));
        a == b
            || self.pairs.binary_search(&(a, b)).is_ok()
            || self.pairs.binary_search(&(member, b)).is_ok()
    }
    pub fn encode(&self) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        out.extend_from_slice(&(self.pairs.len() as u32).to_le_bytes());
        out.extend_from_slice(&(self.words.len() as u32).to_le_bytes());
        for (a, b) in &self.pairs {
            out.extend_from_slice(&a.to_le_bytes());
            out.extend_from_slice(&b.to_le_bytes());
        }
        for (a, w) in &self.words {
            out.extend_from_slice(&a.to_le_bytes());
            out.push(w.len() as u8);
            out.extend_from_slice(w.as_bytes());
        }
        out
    }
    pub fn decode(b: &[u8]) -> Option<Self> {
        let word = |r: &[u8]| Some(u32::from_le_bytes(r.get(..4)?.try_into().ok()?));
        let b = b.strip_prefix(MAGIC)?;
        let (n, m) = (word(b)? as usize, word(b.get(4..)?)? as usize);
        let body = b.get(8..8 + n.checked_mul(8)?)?;
        let pairs: Vec<_> = body
            .chunks_exact(8)
            .filter_map(|r| Some((word(r)?, word(&r[4..])?)))
            .collect();
        let mut rest = &b[8 + n * 8..];
        let mut words = Vec::new();
        for _ in 0..m {
            let len = usize::from(*rest.get(4)?);
            let w = std::str::from_utf8(rest.get(5..5 + len)?).ok()?;
            words.push((word(rest)?, w.to_owned()));
            rest = &rest[5 + len..];
        }
        let sorted =
            pairs.windows(2).all(|w| w[0] < w[1]) && words.windows(2).all(|w| w[0].0 < w[1].0);
        (rest.is_empty() && sorted).then_some(Self { pairs, words })
    }
    pub fn load(path: &Path) -> io::Result<Self> {
        Self::decode(&std::fs::read(path)?).ok_or_else(|| io::Error::other("invalid kinds"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn membership_crosses_languages_and_round_trips() {
        let k = Kinds::new(
            vec![(concept("necklace"), concept("jewelry"))],
            vec![
                (concept("collier"), "necklac".into()),
                (concept("bijou"), "jewelry".into()),
            ],
        );
        assert!(k.is_a(concept("necklaces"), concept("jewelry")));
        assert!(k.is_a(concept("colliers"), concept("bijou")));
        assert!(!k.is_a(concept("jewelry"), concept("necklace")));
        let mut t = text::tokenize("mes colliers");
        k.bridge(&mut t);
        assert_eq!(t[1].lemma, "necklac");
        let b = k.encode();
        assert_eq!(Kinds::decode(&b), Some(k));
        assert!(Kinds::decode(&b[..b.len() - 1]).is_none());
    }
}

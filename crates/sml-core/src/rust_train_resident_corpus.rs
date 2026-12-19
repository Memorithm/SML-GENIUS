use crate::elastic_ngram_paged_sha::sha256;
use std::collections::BTreeSet;
use std::io::{self, Read};
use std::ops::Range;

const MAX_DOCUMENTS: usize = 1_000_000;
const MAX_DOCUMENT_BYTES: usize = 262_144;
pub const MIN_SERIOUS_TRAIN_BYTES: usize = 1_000_000_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TrainDocument {
    pub bytes: usize,
    pub digest: [u8; 32],
}

/// Owns the TRAIN bytes and immutable document offsets. No path for DEV/TEST.
pub struct ResidentRustTrainCorpus {
    bytes: Box<[u8]>,
    docs: Box<[Range<usize>]>,
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

impl ResidentRustTrainCorpus {
    /// `reviewed` comes from an independently pinned, verified TRAIN-only manifest.
    /// Corpus bytes are read once. This routine enforces the declared memory
    /// budget, but a separate host admission must validate physical headroom.
    pub fn load_serious(
        train_blob: impl Read,
        reviewed: &[TrainDocument],
        byte_budget: usize,
    ) -> io::Result<Self> {
        Self::load(train_blob, reviewed, MIN_SERIOUS_TRAIN_BYTES, byte_budget)
    }

    /// Fixed code-generated Rust text for the one-shot trainer qualification.
    /// No files or parameters can turn this synthetic cohort into real TRAIN.
    pub fn qualification_fixture() -> io::Result<Self> {
        let documents: Vec<_> = (0..8)
            .map(|k| {
                let mut text = String::new();
                for i in 0..(43 + 37 * k) {
                    let offset = k * 131 + i * 19;
                    use std::fmt::Write as _;
                    writeln!(
                        text,
                        "fn fixture_{k}_{i}(x: u64) -> u64 {{ x.wrapping_add({offset}) }}"
                    )
                    .expect("formatting into String");
                }
                text.into_bytes()
            })
            .collect();
        let roster: Vec<_> = documents
            .iter()
            .map(|doc| TrainDocument {
                bytes: doc.len(),
                digest: sha256(doc),
            })
            .collect();
        let bytes = documents.concat();
        Self::load(bytes.as_slice(), &roster, 1, 262_144)
    }

    fn load(
        mut train_blob: impl Read,
        reviewed: &[TrainDocument],
        minimum: usize,
        byte_budget: usize,
    ) -> io::Result<Self> {
        if reviewed.is_empty() || reviewed.len() > MAX_DOCUMENTS || minimum > byte_budget {
            return Err(invalid("invalid corpus document or byte cap"));
        }
        let mut identities = BTreeSet::new();
        let mut total = 0usize;
        for row in reviewed {
            if !(3..=MAX_DOCUMENT_BYTES).contains(&row.bytes) || !identities.insert(row.digest) {
                return Err(invalid("invalid or duplicate document"));
            }
            total = total
                .checked_add(row.bytes)
                .ok_or_else(|| invalid("corpus size overflow"))?;
        }
        if !(minimum..=byte_budget).contains(&total) {
            return Err(invalid("corpus outside reviewed RAM envelope"));
        }
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(total)
            .map_err(|_| invalid("corpus RAM reservation failed"))?;
        bytes.resize(total, 0);
        let mut docs = Vec::new();
        docs.try_reserve_exact(reviewed.len())
            .map_err(|_| invalid("corpus index reservation failed"))?;
        let mut begin = 0;
        for row in reviewed {
            let end = begin + row.bytes;
            let block = &mut bytes[begin..end];
            train_blob.read_exact(block)?;
            if block.contains(&0)
                || std::str::from_utf8(block).is_err()
                || sha256(block) != row.digest
            {
                return Err(invalid("invalid UTF-8 or digest mismatch"));
            }
            docs.push(begin..end);
            begin = end;
        }
        let mut trailing = [0; 1];
        if train_blob.read(&mut trailing)? != 0 {
            return Err(invalid("unexpected bytes after complete TRAIN pack"));
        }
        Ok(Self {
            bytes: bytes.into_boxed_slice(),
            docs: docs.into_boxed_slice(),
        })
    }

    pub fn len_bytes(&self) -> usize {
        self.bytes.len()
    }

    /// Enforce permutation once. The result only borrows data already in RAM;
    /// call again for later epochs without reopening the train pack.
    pub fn tutor_order<'a>(
        &'a self,
        order: &'a [usize],
    ) -> io::Result<impl Iterator<Item = &'a [u8]> + 'a> {
        if order.len() != self.docs.len() {
            return Err(invalid("Tutor order count differs from TRAIN"));
        }
        let mut seen = vec![false; self.docs.len()];
        for &i in order {
            let present = seen
                .get_mut(i)
                .ok_or_else(|| invalid("Tutor document index out of range"))?;
            if std::mem::replace(present, true) {
                return Err(invalid("Tutor repeats a TRAIN document"));
            }
        }
        Ok(order.iter().map(|&i| &self.bytes[self.docs[i].clone()]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(x: &[u8]) -> TrainDocument {
        TrainDocument {
            bytes: x.len(),
            digest: sha256(x),
        }
    }

    #[test]
    fn loaded_once_and_ordered_without_reopening() {
        let a = b"fn first() {}\n";
        let b = b"fn second() {}\n";
        let pack = [a.as_slice(), b.as_slice()].concat();
        let c = ResidentRustTrainCorpus::load(pack.as_slice(), &[row(a), row(b)], 1, 100).unwrap();
        assert_eq!(c.len_bytes(), pack.len());
        drop(pack);
        for _ in 0..2 {
            assert_eq!(
                c.tutor_order(&[1, 0]).unwrap().collect::<Vec<_>>(),
                [b.as_slice(), a.as_slice()]
            );
        }
        assert!(c.tutor_order(&[0, 0]).is_err());
        assert!(c.tutor_order(&[0, 2]).is_err());
        assert!(c.tutor_order(&[0]).is_err());
    }
    #[test]
    fn refuses_bad_packs_and_does_not_weaken_serious_floor() {
        let a = b"fn a() {}\n";
        let unit = row(a);
        assert!(
            ResidentRustTrainCorpus::load_serious(a.as_slice(), &[unit], 2_000_000_000).is_err()
        );
        assert!(ResidentRustTrainCorpus::load(a.as_slice(), &[unit], 1, 3).is_err());
        assert!(ResidentRustTrainCorpus::load(a.as_slice(), &[unit, unit], 1, 100).is_err());
        assert!(ResidentRustTrainCorpus::load(&a[..a.len() - 1], &[unit], 1, 100).is_err());
        assert!(ResidentRustTrainCorpus::load(
            [a.as_slice(), b"x"].concat().as_slice(),
            &[unit],
            1,
            100
        )
        .is_err());
        assert!(ResidentRustTrainCorpus::load(b"gn a() {}\n".as_slice(), &[unit], 1, 100).is_err());
    }
}

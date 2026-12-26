//! Shared A10 document framing. This module emits only transport bytes, not a
//! training admission. The caller owns corpus, language, and resource review.
use crate::elastic_ngram_paged_sha::Sha256;
use std::io::{self, Write};

/// The A10 physical worker validates this exact per-document envelope.
pub const A10_MAX_DOCUMENT: usize = 4_194_304;

#[derive(Default)]
pub struct FrameEncoder {
    hash: Sha256,
    documents: u64,
    bytes: u64,
    failed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameStats {
    pub sha256: [u8; 32],
    pub documents: u64,
    pub utf8_bytes: u64,
}

impl FrameEncoder {
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    /// The length is encoded in little endian and is followed by the exact
    /// document. No separator, case transformation or text concatenation.
    pub fn append(&mut self, out: &mut impl Write, document: &[u8]) -> io::Result<()> {
        if self.failed
            || !(3..=A10_MAX_DOCUMENT).contains(&document.len())
            || std::str::from_utf8(document).is_err()
        {
            self.failed = true;
            return Err(io::Error::other("invalid A10 frame document"));
        }
        let bytes = self
            .bytes
            .checked_add(document.len() as u64)
            .ok_or_else(|| io::Error::other("A10 byte count overflow"))?;
        let documents = self
            .documents
            .checked_add(1)
            .ok_or_else(|| io::Error::other("A10 document count overflow"))?;
        let prefix = (document.len() as u32).to_le_bytes();
        self.failed = true;
        out.write_all(&prefix)?;
        out.write_all(document)?;
        self.hash.update(&prefix);
        self.hash.update(document);
        self.bytes = bytes;
        self.documents = documents;
        self.failed = false;
        Ok(())
    }

    /// Write the unique frame terminator. A failed or empty encoder cannot
    /// generate a successful receipt; the caller must discard partial bytes.
    pub fn finish(mut self, out: &mut impl Write) -> io::Result<FrameStats> {
        if self.failed || self.documents == 0 {
            return Err(io::Error::other("incomplete or empty A10 frame"));
        }
        out.write_all(&[0; 4])?;
        self.hash.update(&[0; 4]);
        Ok(FrameStats {
            sha256: self.hash.finish(),
            documents: self.documents,
            utf8_bytes: self.bytes,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::elastic_ngram_paged_sha::sha256;

    #[test]
    fn exact_document_frames_and_poisoned_partial_write() {
        let mut bytes = Vec::new();
        let mut f = FrameEncoder::default();
        f.append(&mut bytes, "été".as_bytes()).unwrap();
        f.append(&mut bytes, b"abc").unwrap();
        let stats = f.finish(&mut bytes).unwrap();
        let mut expected = 5u32.to_le_bytes().to_vec();
        expected.extend("été".as_bytes());
        expected.extend(3u32.to_le_bytes());
        expected.extend(b"abc");
        expected.extend([0; 4]);
        assert_eq!(bytes, expected);
        assert_eq!(stats.sha256, sha256(&expected));
        assert_eq!((stats.documents, stats.utf8_bytes), (2, 8));

        let mut f = FrameEncoder::default();
        let mut short = &mut [0u8; 5][..];
        assert!(f.append(&mut short, b"abc").is_err());
        assert!(f.append(&mut bytes, b"abc").is_err());
        assert!(f.finish(&mut bytes).is_err());
        assert!(FrameEncoder::default().finish(&mut bytes).is_err());
        let mut f = FrameEncoder::default();
        assert!(f.append(&mut bytes, &[0xff; 3]).is_err());
        assert!(f.finish(&mut bytes).is_err());
    }
}

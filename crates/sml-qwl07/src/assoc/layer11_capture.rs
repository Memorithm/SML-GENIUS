//! Read-only admission of the RemoteOps QWLDBM01 capture format.
//! Expected digests must come from the trusted physical receipt, not from
//! the files being admitted. Digests do not attest the capture host.
use std::collections::BTreeSet;
use std::io::Read;

use sml_core::elastic_ngram_paged_sha::sha256;

pub const WIDTH: usize = 2048;
pub const EPISODES: usize = 16;
pub const MAX_TOKENS: usize = 64;
pub const MAX_BYTES: usize = 16 + EPISODES * (8 + MAX_TOKENS * (4 + WIDTH * 4));
const VOCAB: u32 = 248_320;
const MAGIC: &[u8; 8] = b"QWLDBM01";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Split {
    Train,
    RouteCal,
    Dev,
}

impl Split {
    fn first_id(self) -> u32 {
        match self {
            Self::Train => 1,
            Self::RouteCal => 17,
            Self::Dev => 33,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Expected {
    pub sha256: [u8; 32],
    pub bytes: usize,
    pub tokens: usize,
}

#[derive(Clone, Debug)]
pub struct CapturedEpisode {
    id: u32,
    tokens: Vec<u32>,
    rows: Vec<Vec<f32>>,
}

impl CapturedEpisode {
    pub fn id(&self) -> u32 {
        self.id
    }

    pub fn tokens(&self) -> &[u32] {
        &self.tokens
    }

    pub fn rows(&self) -> &[Vec<f32>] {
        &self.rows
    }

    pub fn into_rows(self) -> Vec<Vec<f32>> {
        self.rows
    }
}

#[derive(Debug)]
pub struct Capture {
    split: Split,
    episodes: Vec<CapturedEpisode>,
}

impl Capture {
    pub fn split(&self) -> Split {
        self.split
    }

    pub fn episodes(&self) -> &[CapturedEpisode] {
        &self.episodes
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureError {
    Io,
    Bounds,
    Digest,
    Header,
    Geometry,
    Truncated,
    Trailing,
    NonFinite,
    Duplicate,
    SplitOrder,
}

fn take<'a>(input: &mut &'a [u8], n: usize) -> Result<&'a [u8], CaptureError> {
    let (left, right) = input.split_at_checked(n).ok_or(CaptureError::Truncated)?;
    *input = right;
    Ok(left)
}

fn u32le(input: &mut &[u8]) -> Result<u32, CaptureError> {
    Ok(u32::from_le_bytes(
        take(input, 4)?.try_into().expect("fixed four bytes"),
    ))
}

/// Read at most MAX_BYTES + 1, independently validate the trusted receipt,
/// then parse the canonical frame. No allocation based on unbounded inputs.
pub fn read_capture(
    reader: impl Read,
    split: Split,
    expected: Expected,
) -> Result<Capture, CaptureError> {
    if expected.bytes > MAX_BYTES
        || expected.bytes < 16
        || !(2 * EPISODES..=MAX_TOKENS * EPISODES).contains(&expected.tokens)
    {
        return Err(CaptureError::Bounds);
    }
    let mut raw = Vec::new();
    reader
        .take((MAX_BYTES + 1) as u64)
        .read_to_end(&mut raw)
        .map_err(|_| CaptureError::Io)?;
    if raw.len() != expected.bytes {
        return Err(CaptureError::Bounds);
    }
    if sha256(&raw) != expected.sha256 {
        return Err(CaptureError::Digest);
    }
    let mut input = raw.as_slice();
    if take(&mut input, 8)? != MAGIC
        || u32le(&mut input)? != WIDTH as u32
        || u32le(&mut input)? != EPISODES as u32
    {
        return Err(CaptureError::Header);
    }
    let mut episodes = Vec::with_capacity(EPISODES);
    let mut seen = BTreeSet::new();
    let mut total_tokens = 0;
    for offset in 0..EPISODES {
        let id = u32le(&mut input)?;
        let n = u32le(&mut input)? as usize;
        if id != split.first_id() + offset as u32 || !(2..=MAX_TOKENS).contains(&n) {
            return Err(CaptureError::Geometry);
        }
        let mut tokens = Vec::with_capacity(n);
        for _ in 0..n {
            let token = u32le(&mut input)?;
            if token >= VOCAB {
                return Err(CaptureError::Geometry);
            }
            tokens.push(token);
        }
        if !seen.insert(tokens.clone()) {
            return Err(CaptureError::Duplicate);
        }
        let mut rows = Vec::with_capacity(n);
        for _ in 0..n {
            let mut row = Vec::with_capacity(WIDTH);
            for _ in 0..WIDTH {
                let x = f32::from_bits(u32le(&mut input)?);
                if !x.is_finite() {
                    return Err(CaptureError::NonFinite);
                }
                row.push(x);
            }
            rows.push(row);
        }
        episodes.push(CapturedEpisode { id, tokens, rows });
        total_tokens += n;
    }
    if !input.is_empty() {
        return Err(CaptureError::Trailing);
    }
    if total_tokens != expected.tokens {
        return Err(CaptureError::Geometry);
    }
    Ok(Capture { split, episodes })
}

/// Call after the candidate has been fitted on TRAIN and ROUTE-CAL only,
/// before evaluating DEV. This detects identical token sequences across
/// splits, not paraphrases or statistical dependence.
pub fn check_disjoint(captures: &[&Capture]) -> Result<(), CaptureError> {
    let expected = [Split::Train, Split::RouteCal, Split::Dev];
    if captures.len() < 2 || captures.len() > expected.len() {
        return Err(CaptureError::SplitOrder);
    }
    let mut seen = BTreeSet::new();
    for (capture, split) in captures.iter().zip(expected) {
        if capture.split != split {
            return Err(CaptureError::SplitOrder);
        }
        for e in &capture.episodes {
            if !seen.insert(e.tokens.as_slice()) {
                return Err(CaptureError::Duplicate);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(split: Split, token_start: u32) -> Vec<u8> {
        let mut raw = MAGIC.to_vec();
        raw.extend((WIDTH as u32).to_le_bytes());
        raw.extend((EPISODES as u32).to_le_bytes());
        for i in 0..EPISODES as u32 {
            for x in [split.first_id() + i, 2, token_start + i, 0] {
                raw.extend(x.to_le_bytes());
            }
            for _ in 0..2 * WIDTH {
                raw.extend((-0.0_f32).to_le_bytes());
            }
        }
        raw
    }

    fn expected(raw: &[u8]) -> Expected {
        Expected {
            sha256: sha256(raw),
            bytes: raw.len(),
            tokens: 2 * EPISODES,
        }
    }

    fn parse(raw: &[u8], split: Split) -> Result<Capture, CaptureError> {
        read_capture(raw, split, expected(raw))
    }

    #[test]
    fn exact_geometry_signed_zero_and_split_separation() {
        let train = parse(&fixture(Split::Train, 10), Split::Train).unwrap();
        let route = parse(&fixture(Split::RouteCal, 40), Split::RouteCal).unwrap();
        let dev = parse(&fixture(Split::Dev, 70), Split::Dev).unwrap();
        assert_eq!(train.episodes()[0].id(), 1);
        assert_eq!(train.episodes()[0].tokens(), &[10, 0]);
        assert_eq!(train.episodes()[0].rows()[0][0].to_bits(), 0x8000_0000);
        assert_eq!(check_disjoint(&[&train, &route]), Ok(()));
        assert_eq!(check_disjoint(&[&train, &route, &dev]), Ok(()));
        let duplicate = parse(&fixture(Split::Dev, 10), Split::Dev).unwrap();
        assert_eq!(
            check_disjoint(&[&train, &route, &duplicate]),
            Err(CaptureError::Duplicate)
        );
        assert_eq!(
            check_disjoint(&[&route, &train]),
            Err(CaptureError::SplitOrder)
        );
    }

    #[test]
    fn rejects_tampered_truncated_and_noncanonical_frames() {
        let good = fixture(Split::Train, 10);
        let receipt = expected(&good);
        let mut bad = good.clone();
        bad[32] ^= 1;
        assert_eq!(
            read_capture(bad.as_slice(), Split::Train, receipt).unwrap_err(),
            CaptureError::Digest
        );
        assert_eq!(
            parse(&good[..good.len() - 1], Split::Train).unwrap_err(),
            CaptureError::Truncated
        );
        bad = good.clone();
        bad.extend([0]);
        assert_eq!(
            parse(&bad, Split::Train).unwrap_err(),
            CaptureError::Trailing
        );
        bad = good.clone();
        bad[32..36].copy_from_slice(&f32::NAN.to_le_bytes());
        assert_eq!(
            parse(&bad, Split::Train).unwrap_err(),
            CaptureError::NonFinite
        );
        bad = good.clone();
        bad[20..24].copy_from_slice(&65_u32.to_le_bytes());
        assert_eq!(
            parse(&bad, Split::Train).unwrap_err(),
            CaptureError::Geometry
        );
        assert_eq!(
            parse(&good, Split::RouteCal).unwrap_err(),
            CaptureError::Geometry
        );
    }
}

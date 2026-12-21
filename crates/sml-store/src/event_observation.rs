//! Read-only handoff of a fact journal's suggestion. A suggestion carries
//! checked source anchors, not a proof of semantic correctness, authority to
//! train, or permission to replace a reference prediction.
use crate::raw_context::{sha256_raw_bytes, RawContextSegment, RawContextStoreLimits};
use sml_core::context_ledger::ContextSegmentId;
use sml_core::elastic_ngram_paged_sha::{hex, parse_hex, Sha256};
use std::fmt;

pub const MAX_OBSERVATION_BYTES: usize = 2048;
pub const OBSERVATION_CONTEXT_LIMITS: RawContextStoreLimits = RawContextStoreLimits {
    max_file_bytes: 68 * 1024,
    max_raw_bytes: 64 * 1024,
    max_semantic_links: 64,
};
const SCHEMA: &str = "SML_EVENT_OBSERVATION_V1";
const MAX_FIELD_BYTES: usize = 4096;
const MAX_SPANS: usize = 16;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SourceSpan {
    pub start: u64,
    pub end: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Prediction {
    Abstain,
    Choice(u8),
}

impl Prediction {
    pub fn from_mask(mask: u8) -> Result<Self, ObservationError> {
        match mask {
            0 => Ok(Self::Abstain),
            1 | 2 | 4 | 8 => Ok(Self::Choice(mask.trailing_zeros() as u8)),
            _ => Err(ObservationError::Choice),
        }
    }

    pub fn mask(self) -> Result<u8, ObservationError> {
        match self {
            Self::Abstain => Ok(0),
            Self::Choice(n @ 0..=3) => Ok(1 << n),
            Self::Choice(_) => Err(ObservationError::Choice),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Observation {
    producer: [u8; 20],
    request: [u8; 32],
    proposal: Prediction,
    spans: Vec<SourceSpan>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AnchoredProposal {
    pub prediction: Prediction,
    pub segment: ContextSegmentId,
    /// Half-open offsets in the original stream, not in normalized text.
    pub spans: Vec<SourceSpan>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ShadowDecision {
    /// Always the supplied reference. The observation can never replace it.
    pub selected: Prediction,
    pub comparison: Option<AnchoredProposal>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ObservationError {
    Request,
    Schema,
    Producer,
    Binding,
    Choice,
    Evidence,
}

impl fmt::Display for ObservationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "event observation rejected: {self:?}")
    }
}
impl std::error::Error for ObservationError {}

/// Source revision identity supplied by the caller's trusted admission path.
/// This encoding is not signature verification.
pub fn producer_revision(text: &str) -> Result<[u8; 20], ObservationError> {
    let mut revision = [0; 20];
    if text.len() != 40
        || !text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(ObservationError::Producer);
    }
    for (i, slot) in revision.iter_mut().enumerate() {
        *slot = u8::from_str_radix(&text[i * 2..i * 2 + 2], 16)
            .map_err(|_| ObservationError::Producer)?;
    }
    if revision == [0; 20] {
        return Err(ObservationError::Producer);
    }
    Ok(revision)
}

fn field(text: &str) -> bool {
    !text.trim().is_empty() && text.len() <= MAX_FIELD_BYTES
}

pub struct EventRequest<'a> {
    source: &'a RawContextSegment,
    text: &'a str,
    digest: [u8; 32],
}

impl<'a> EventRequest<'a> {
    pub fn new(
        source: &'a RawContextSegment,
        question: &str,
        choices: [&str; 4],
    ) -> Result<Self, ObservationError> {
        let r = &source.reference;
        let size = source.raw_bytes.len();
        if size == 0
            || size as u64 > OBSERVATION_CONTEXT_LIMITS.max_raw_bytes
            || size as u64 != r.byte_len
            || r.identity.segment_id == 0
            || r.byte_end().is_err()
            || sha256_raw_bytes(&source.raw_bytes).ok() != Some(r.content_hash)
            || !field(question)
            || choices.iter().any(|s| !field(s))
            || choices
                .iter()
                .enumerate()
                .any(|(i, s)| choices[..i].iter().any(|t| t.trim() == s.trim()))
        {
            return Err(ObservationError::Request);
        }
        let text = std::str::from_utf8(&source.raw_bytes).map_err(|_| ObservationError::Request)?;
        let mut h = Sha256::default();
        h.update(b"sml.event-observation-request/v1\0");
        h.update(&r.identity.stream_id.get().to_le_bytes());
        h.update(&r.identity.segment_id.to_le_bytes());
        h.update(&r.byte_start.to_le_bytes());
        h.update(&r.byte_len.to_le_bytes());
        h.update(r.content_hash.bytes());
        for v in std::iter::once(question).chain(choices) {
            h.update(&(v.len() as u64).to_le_bytes());
            h.update(v.as_bytes());
        }
        Ok(Self {
            source,
            text,
            digest: h.finish(),
        })
    }

    #[must_use]
    pub fn digest(&self) -> [u8; 32] {
        self.digest
    }

    /// The reference decision and the observations are separate outputs. OFF
    /// does not parse a supplied payload or validate a producer identity.
    /// No code, training label, or filesystem path can enter this interface.
    pub fn shadow(
        &self,
        reference: Prediction,
        input: Option<([u8; 20], &[u8])>,
    ) -> Result<ShadowDecision, ObservationError> {
        reference.mask()?;
        let mut report = ShadowDecision {
            selected: reference,
            comparison: None,
        };
        let Some((expected, wire)) = input else {
            return Ok(report);
        };
        let o = Observation::parse(wire)?;
        if o.producer != expected {
            return Err(ObservationError::Producer);
        }
        if o.request != self.digest {
            return Err(ObservationError::Binding);
        }
        let r = &self.source.reference;
        let mut previous_end = 0;
        let mut spans = Vec::with_capacity(o.spans.len());
        for SourceSpan { start, end } in o.spans {
            if start >= end || start < previous_end || end > r.byte_len {
                return Err(ObservationError::Evidence);
            }
            // UTF-8 endpoints must delimit original source text, not positions
            // in a helper's sentence normalization or in a next segment.
            let evidence = self
                .text
                .get(start as usize..end as usize)
                .ok_or(ObservationError::Evidence)?;
            if evidence.trim().is_empty() {
                return Err(ObservationError::Evidence);
            }
            // The complete segment span was checked in EventRequest::new.
            spans.push(SourceSpan {
                start: r.byte_start + start,
                end: r.byte_start + end,
            });
            previous_end = end;
        }
        report.comparison = Some(AnchoredProposal {
            prediction: o.proposal,
            segment: r.identity,
            spans,
        });
        Ok(report)
    }
}

fn next_field<'a>(
    lines: &mut impl Iterator<Item = &'a str>,
    prefix: &str,
) -> Result<&'a str, ObservationError> {
    lines
        .next()
        .and_then(|s| s.strip_prefix(prefix))
        .ok_or(ObservationError::Schema)
}

fn natural(text: &str) -> Result<u64, ObservationError> {
    let n: u64 = text.parse().map_err(|_| ObservationError::Schema)?;
    if n.to_string() != text {
        return Err(ObservationError::Schema);
    }
    Ok(n)
}

impl Observation {
    fn parse(wire: &[u8]) -> Result<Self, ObservationError> {
        if wire.len() > MAX_OBSERVATION_BYTES || wire.contains(&b'\r') {
            return Err(ObservationError::Schema);
        }
        let t = std::str::from_utf8(wire).map_err(|_| ObservationError::Schema)?;
        let mut lines = t
            .strip_suffix('\n')
            .ok_or(ObservationError::Schema)?
            .split('\n');
        if lines.next() != Some(SCHEMA) {
            return Err(ObservationError::Schema);
        }
        let producer = producer_revision(next_field(&mut lines, "producer=")?)?;
        let request_text = next_field(&mut lines, "request=")?;
        let request = parse_hex(request_text).ok_or(ObservationError::Binding)?;
        if hex(&request) != request_text {
            return Err(ObservationError::Binding);
        }
        let mask: u8 = natural(next_field(&mut lines, "mask=")?)?
            .try_into()
            .map_err(|_| ObservationError::Choice)?;
        let proposal = Prediction::from_mask(mask)?;
        let mut spans = Vec::new();
        for line in lines {
            if spans.len() == MAX_SPANS {
                return Err(ObservationError::Evidence);
            }
            let (start, end) = line
                .strip_prefix("span=")
                .and_then(|p| p.split_once(':'))
                .ok_or(ObservationError::Schema)?;
            spans.push(SourceSpan {
                start: natural(start)?,
                end: natural(end)?,
            });
        }
        if (proposal == Prediction::Abstain) != spans.is_empty() {
            return Err(ObservationError::Evidence);
        }
        Ok(Self {
            producer,
            request,
            proposal,
            spans,
        })
    }
}

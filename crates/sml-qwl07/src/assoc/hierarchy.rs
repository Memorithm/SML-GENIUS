//! QWL-07A5 — hierarchical context memory following the SML-CONTEXT levels
//! (`docs/SML-CONTEXT-BOOTSTRAP.md`), entirely in memory:
//!
//! | Level | Role here | Implementation |
//! |---|---|---|
//! | C0 | ingestion of `key=value` lines from a source document | [`HierarchicalMemory::ingest`] |
//! | C1 | bounded active state (most recent facts) | ring of record ids |
//! | C2 | exact associative memory | [`ExactAssociativeMemory`] storing record ids |
//! | C3 | semantic index on dense vectors | [`SbgProjector`] + [`SbgIndex`] |
//! | C4 | original sources, versioned, SHA-256 verified | append-only record log |
//!
//! Every restitution carries a [`Provenance`]: record id, source id, byte
//! span inside the source, version, logical time, the level that answered and
//! the SHA-256 of the restored bytes (native `sml-core` implementation). The
//! value is always re-read from C4 and re-hashed before it is returned; a
//! mismatch fails closed.
//!
//! The persistent, file-backed CONTEXT-3 retriever
//! (`sml_store::context_retrieve`) is intentionally not used: QWL-07A starts
//! without persistence of user data.

use std::collections::VecDeque;

use sml_core::{elastic_ngram_paged_sha::sha256, memory::ReplacementPolicy};

use super::{
    exact::{ExactAssociativeMemory, ExactMemoryError, ExactRead},
    sbg_index::{SbgIndex, SbgIndexError, SbgProjector, SbgQueryPolicy},
};
use crate::codec::ContextId;

/// Caller-assigned identifier of an original source document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SourceId(pub u64);

/// Level that produced a restitution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    C1Active,
    C2Associative,
    C3Semantic,
    /// Exhaustive C4 scan after a C2 collision (bounded fallback).
    C4Scan,
}

/// Traceability attached to every restitution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provenance {
    pub record_id: u64,
    pub source: SourceId,
    pub span: (u32, u32),
    pub version: u32,
    pub logical_time: u64,
    pub level: Level,
    pub sha256: [u8; 32],
}

/// Exact value plus provenance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Restitution {
    pub value: Vec<u8>,
    pub provenance: Provenance,
}

/// One immutable C4 record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceRecord {
    pub context: ContextId,
    pub key: Vec<u8>,
    /// `None` for a retraction.
    pub value: Option<Vec<u8>>,
    pub source: SourceId,
    pub span: (u32, u32),
    pub version: u32,
    pub logical_time: u64,
    sha256: [u8; 32],
}

/// Bounds of the hierarchy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HierarchyPolicy {
    pub active_capacity: usize,
    pub associative_capacity: usize,
    pub max_value_bytes: usize,
    pub max_records: usize,
    /// Allow a bounded C4 scan when C2 reports a slot collision.
    pub c4_fallback: bool,
}

/// Result of a C0 ingestion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IngestReport {
    pub facts: u64,
    pub ignored_lines: u64,
    pub contradictions: u64,
    pub c2_collisions: u64,
}

/// Read-side accounting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HierarchyCounters {
    pub c1_comparisons: u64,
    pub c2_reads: u64,
    pub c4_scanned: u64,
    pub sha256_bytes: u64,
}

/// In-memory C0-C4 hierarchy.
#[derive(Debug, Clone)]
pub struct HierarchicalMemory<const BITS: usize> {
    policy: HierarchyPolicy,
    active: VecDeque<u64>,
    associative: ExactAssociativeMemory,
    records: Vec<SourceRecord>,
    semantic: Option<(SbgProjector<BITS>, SbgIndex<BITS>)>,
    clock: u64,
    counters: HierarchyCounters,
}

impl<const BITS: usize> HierarchicalMemory<BITS> {
    pub fn new(policy: HierarchyPolicy) -> Result<Self, HierarchyError> {
        if policy.active_capacity == 0 || policy.max_records == 0 {
            return Err(HierarchyError::Policy);
        }
        Ok(Self {
            policy,
            active: VecDeque::with_capacity(policy.active_capacity),
            associative: ExactAssociativeMemory::new(
                policy.associative_capacity,
                8,
                ReplacementPolicy::RejectCollision,
            )?,
            records: Vec::new(),
            semantic: None,
            clock: 0,
            counters: HierarchyCounters::default(),
        })
    }

    /// Enables C3 with a projector and an empty index.
    pub fn enable_semantic(&mut self, projector: SbgProjector<BITS>) {
        let route = projector.route_bits();
        self.semantic = Some((projector, SbgIndex::new(route)));
    }

    #[must_use]
    pub const fn counters(&self) -> &HierarchyCounters {
        &self.counters
    }

    #[must_use]
    pub fn records(&self) -> &[SourceRecord] {
        &self.records
    }

    /// Canonical storage estimate: C2 native bits + C4 payload + C3 payload.
    #[must_use]
    pub fn storage_bits(&self) -> u128 {
        let c4: u128 = self
            .records
            .iter()
            .map(|r| (r.key.len() + r.value.as_ref().map_or(0, Vec::len) + 32 + 40) as u128 * 8)
            .sum();
        let c3 = self.semantic.as_ref().map_or(0, |(_, i)| i.payload_bits());
        self.associative.semantic_bits() + c4 + c3 + self.policy.active_capacity as u128 * 64
    }

    /// Drops every stored fact (no persistence to clean up).
    pub fn reset(&mut self) -> Result<(), HierarchyError> {
        let semantic = self.semantic.take().map(|(p, _)| p);
        *self = Self::new(self.policy)?;
        if let Some(p) = semantic {
            self.enable_semantic(p);
        }
        Ok(())
    }

    fn latest_record(&self, context: ContextId, key: &[u8]) -> Option<(usize, &SourceRecord)> {
        self.records
            .iter()
            .enumerate()
            .rev()
            .find(|(_, r)| r.context == context && r.key == key)
    }

    /// Appends one fact (or retraction) to C4 and indexes it in C1/C2.
    pub fn put(
        &mut self,
        context: ContextId,
        key: &[u8],
        value: Option<&[u8]>,
        source: SourceId,
        span: (u32, u32),
    ) -> Result<(u64, bool, bool), HierarchyError> {
        if self.records.len() >= self.policy.max_records {
            return Err(HierarchyError::SourceStoreFull);
        }
        if let Some(v) = value {
            if v.len() > self.policy.max_value_bytes {
                return Err(HierarchyError::ValueTooLong);
            }
        }
        let previous = self
            .latest_record(context, key)
            .map(|(_, r)| (r.version, r.value.clone()));
        let contradiction = matches!(
            (&previous, value),
            (Some((_, Some(old))), Some(new)) if old.as_slice() != new
        );
        let version = previous.map_or(1, |(v, _)| v + 1);
        let record_id = self.records.len() as u64;
        self.clock += 1;
        let bytes = value.unwrap_or_default();
        self.records.push(SourceRecord {
            context,
            key: key.to_vec(),
            value: value.map(<[u8]>::to_vec),
            source,
            span,
            version,
            logical_time: self.clock,
            sha256: sha256(bytes),
        });
        if self.active.len() == self.policy.active_capacity {
            self.active.pop_front();
        }
        self.active.push_back(record_id);
        let outcome = self
            .associative
            .write(context, key, &record_id.to_le_bytes())?;
        let collided = matches!(outcome, super::exact::ExactWrite::Rejected);
        Ok((record_id, contradiction, collided))
    }

    pub fn retract(
        &mut self,
        context: ContextId,
        key: &[u8],
        source: SourceId,
    ) -> Result<u64, HierarchyError> {
        Ok(self.put(context, key, None, source, (0, 0))?.0)
    }

    /// C0: ingests `key=value` lines. Byte spans refer to `text`.
    pub fn ingest(
        &mut self,
        context: ContextId,
        source: SourceId,
        text: &[u8],
    ) -> Result<IngestReport, HierarchyError> {
        let mut report = IngestReport::default();
        let mut offset = 0_usize;
        for line in text.split(|&b| b == b'\n') {
            let start = offset;
            offset += line.len() + 1;
            let Some(eq) = line.iter().position(|&b| b == b'=') else {
                if !line.is_empty() {
                    report.ignored_lines += 1;
                }
                continue;
            };
            let (key, value) = (&line[..eq], &line[eq + 1..]);
            if key.is_empty() {
                report.ignored_lines += 1;
                continue;
            }
            let span = (
                u32::try_from(start).map_err(|_| HierarchyError::Policy)?,
                u32::try_from(start + line.len()).map_err(|_| HierarchyError::Policy)?,
            );
            let (_, contradiction, collided) = self.put(context, key, Some(value), source, span)?;
            report.facts += 1;
            report.contradictions += u64::from(contradiction);
            report.c2_collisions += u64::from(collided);
        }
        Ok(report)
    }

    /// Attaches a dense representation to a record for C3 recall.
    pub fn attach_embedding(
        &mut self,
        record_id: u64,
        vector: &[f32],
    ) -> Result<(), HierarchyError> {
        if record_id as usize >= self.records.len() {
            return Err(HierarchyError::UnknownRecord);
        }
        let (projector, index) = self
            .semantic
            .as_mut()
            .ok_or(HierarchyError::SemanticDisabled)?;
        let state = projector.project(vector)?;
        index.insert(state, record_id);
        Ok(())
    }

    fn restitute(
        &mut self,
        record_id: u64,
        level: Level,
    ) -> Result<Option<Restitution>, HierarchyError> {
        let record = self
            .records
            .get(record_id as usize)
            .ok_or(HierarchyError::UnknownRecord)?;
        let Some(value) = record.value.clone() else {
            return Ok(None);
        };
        self.counters.sha256_bytes += value.len() as u64;
        let digest = sha256(&value);
        if digest != record.sha256 {
            return Err(HierarchyError::IntegrityMismatch { record_id });
        }
        Ok(Some(Restitution {
            value,
            provenance: Provenance {
                record_id,
                source: record.source,
                span: record.span,
                version: record.version,
                logical_time: record.logical_time,
                level,
                sha256: digest,
            },
        }))
    }

    /// Exact recall of the latest value for `(context, key)`.
    /// Returns `Ok(None)` for absent or retracted associations.
    pub fn recall(
        &mut self,
        context: ContextId,
        key: &[u8],
    ) -> Result<Option<Restitution>, HierarchyError> {
        // C1: newest first.
        let mut c1_hit = None;
        for &id in self.active.iter().rev() {
            self.counters.c1_comparisons += 1;
            let r = &self.records[id as usize];
            if r.context == context && r.key == key {
                c1_hit = Some(id);
                break;
            }
        }
        if let Some(id) = c1_hit {
            return self.restitute(id, Level::C1Active);
        }
        // C2: exact associative memory.
        self.counters.c2_reads += 1;
        match self.associative.read(context, key) {
            ExactRead::Hit { value, .. } => {
                let mut id = [0_u8; 8];
                id.copy_from_slice(&value);
                self.restitute(u64::from_le_bytes(id), Level::C2Associative)
            }
            ExactRead::SlotHeldByOther if self.policy.c4_fallback => {
                let found = self.latest_record(context, key).map(|(i, _)| i);
                self.counters.c4_scanned += match found {
                    Some(i) => (self.records.len() - i) as u64,
                    None => self.records.len() as u64,
                };
                match found {
                    Some(i) => self.restitute(i as u64, Level::C4Scan),
                    None => Ok(None),
                }
            }
            ExactRead::Corrupt => Err(HierarchyError::IntegrityMismatch {
                record_id: u64::MAX,
            }),
            _ => Ok(None),
        }
    }

    /// C3: recall by dense representation (nearest SBG state, with abstention).
    pub fn recall_semantic(
        &mut self,
        vector: &[f32],
        policy: SbgQueryPolicy,
    ) -> Result<Option<Restitution>, HierarchyError> {
        let (projector, index) = self
            .semantic
            .as_ref()
            .ok_or(HierarchyError::SemanticDisabled)?;
        let state = projector.project(vector)?;
        let (hit, _) = index.query(&state, policy)?;
        match hit {
            Some(h) => self.restitute(h.item, Level::C3Semantic),
            None => Ok(None),
        }
    }

    /// All versions of `(context, key)` in logical order (temporal queries).
    #[must_use]
    pub fn history(&self, context: ContextId, key: &[u8]) -> Vec<&SourceRecord> {
        self.records
            .iter()
            .filter(|r| r.context == context && r.key == key)
            .collect()
    }

    #[cfg(test)]
    fn tamper(&mut self, record_id: usize) {
        if let Some(v) = self.records[record_id].value.as_mut() {
            v.push(b'!');
        }
    }
}

/// Prompt block for the *prompt-injection* interface (separate from the
/// memory itself): exact value plus a compact provenance tag.
#[must_use]
pub fn prompt_block(key: &[u8], restitution: &Restitution) -> String {
    let p = &restitution.provenance;
    let digest: String = p.sha256[..6].iter().map(|b| format!("{b:02x}")).collect();
    format!(
        "[mem src={} rec={} v={} sha={}] {}={}",
        p.source.0,
        p.record_id,
        p.version,
        digest,
        String::from_utf8_lossy(key),
        String::from_utf8_lossy(&restitution.value)
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HierarchyError {
    Policy,
    SourceStoreFull,
    ValueTooLong,
    UnknownRecord,
    SemanticDisabled,
    IntegrityMismatch { record_id: u64 },
    Exact(ExactMemoryError),
    Sbg(SbgIndexError),
}

impl From<ExactMemoryError> for HierarchyError {
    fn from(value: ExactMemoryError) -> Self {
        Self::Exact(value)
    }
}

impl From<SbgIndexError> for HierarchyError {
    fn from(value: SbgIndexError) -> Self {
        Self::Sbg(value)
    }
}

impl core::fmt::Display for HierarchyError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for HierarchyError {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assoc::sbg_index::ProjectionKind;
    use crate::codec::SplitMix64;

    const C: ContextId = ContextId(3);

    fn policy() -> HierarchyPolicy {
        HierarchyPolicy {
            active_capacity: 4,
            associative_capacity: 256,
            max_value_bytes: 32,
            max_records: 1024,
            c4_fallback: true,
        }
    }

    #[test]
    fn ingest_recall_with_provenance_and_versions() {
        let mut m = HierarchicalMemory::<128>::new(policy()).unwrap();
        let doc = b"city=Paris\nnoise line\nriver=Seine\ncity=Lyon\n";
        let report = m.ingest(C, SourceId(7), doc).unwrap();
        assert_eq!(report.facts, 3);
        assert_eq!(report.ignored_lines, 1);
        assert_eq!(report.contradictions, 1);
        let r = m.recall(C, b"city").unwrap().unwrap();
        assert_eq!(r.value, b"Lyon");
        assert_eq!(r.provenance.version, 2);
        assert_eq!(r.provenance.source, SourceId(7));
        let (s, e) = r.provenance.span;
        assert_eq!(&doc[s as usize..e as usize], b"city=Lyon");
        let hist = m.history(C, b"city");
        assert_eq!(hist.len(), 2);
        assert_eq!(hist[0].value.as_deref(), Some(&b"Paris"[..]));
        assert!(m.recall(ContextId(4), b"city").unwrap().is_none());
    }

    #[test]
    fn levels_c1_then_c2_and_retraction() {
        let mut m = HierarchicalMemory::<128>::new(policy()).unwrap();
        m.put(C, b"old", Some(b"x"), SourceId(1), (0, 1)).unwrap();
        for i in 0..8_u32 {
            m.put(
                C,
                format!("k{i}").as_bytes(),
                Some(b"y"),
                SourceId(1),
                (0, 1),
            )
            .unwrap();
        }
        assert_eq!(
            m.recall(C, b"k7").unwrap().unwrap().provenance.level,
            Level::C1Active
        );
        assert_eq!(
            m.recall(C, b"old").unwrap().unwrap().provenance.level,
            Level::C2Associative
        );
        m.retract(C, b"old", SourceId(2)).unwrap();
        assert!(m.recall(C, b"old").unwrap().is_none());
        m.put(C, b"old", Some(b"z"), SourceId(3), (0, 1)).unwrap();
        assert_eq!(m.recall(C, b"old").unwrap().unwrap().value, b"z");
    }

    #[test]
    fn c2_collision_falls_back_to_bounded_c4_scan_or_fails_closed() {
        let mut p = policy();
        p.associative_capacity = 1;
        p.active_capacity = 1;
        let mut m = HierarchicalMemory::<128>::new(p).unwrap();
        m.put(C, b"a", Some(b"1"), SourceId(1), (0, 1)).unwrap();
        let (_, _, collided) = m.put(C, b"b", Some(b"2"), SourceId(1), (0, 1)).unwrap();
        assert!(collided);
        m.put(C, b"c", Some(b"3"), SourceId(1), (0, 1)).unwrap();
        let r = m.recall(C, b"b").unwrap().unwrap();
        assert_eq!(
            (r.value.as_slice(), r.provenance.level),
            (&b"2"[..], Level::C4Scan)
        );
        p.c4_fallback = false;
        let mut strict = HierarchicalMemory::<128>::new(p).unwrap();
        strict
            .put(C, b"a", Some(b"1"), SourceId(1), (0, 1))
            .unwrap();
        strict
            .put(C, b"b", Some(b"2"), SourceId(1), (0, 1))
            .unwrap();
        strict
            .put(C, b"c", Some(b"3"), SourceId(1), (0, 1))
            .unwrap();
        assert!(strict.recall(C, b"b").unwrap().is_none());
    }

    #[test]
    fn integrity_mismatch_fails_closed_and_bounds_are_enforced() {
        let mut m = HierarchicalMemory::<128>::new(policy()).unwrap();
        m.put(C, b"k", Some(b"v"), SourceId(1), (0, 1)).unwrap();
        m.tamper(0);
        assert!(matches!(
            m.recall(C, b"k"),
            Err(HierarchyError::IntegrityMismatch { record_id: 0 })
        ));
        let mut p = policy();
        p.max_records = 1;
        let mut tiny = HierarchicalMemory::<128>::new(p).unwrap();
        tiny.put(C, b"a", Some(b"1"), SourceId(1), (0, 1)).unwrap();
        assert_eq!(
            tiny.put(C, b"b", Some(b"2"), SourceId(1), (0, 1)),
            Err(HierarchyError::SourceStoreFull)
        );
        assert_eq!(
            tiny.put(C, b"b", Some(&[0; 64]), SourceId(1), (0, 1)),
            Err(HierarchyError::SourceStoreFull)
        );
        tiny.reset().unwrap();
        assert!(tiny.records().is_empty());
    }

    #[test]
    fn semantic_level_recalls_near_duplicate_and_tags_prompt_block() {
        let mut m = HierarchicalMemory::<256>::new(policy()).unwrap();
        m.enable_semantic(
            SbgProjector::new(ProjectionKind::RandomGaussian { seed: 9 }, 64, 0.25, 6).unwrap(),
        );
        let mut rng = SplitMix64::new(4);
        let vectors: Vec<Vec<f32>> = (0..16)
            .map(|_| (0..64).map(|_| rng.normal() as f32).collect())
            .collect();
        for (i, v) in vectors.iter().enumerate() {
            let (id, _, _) = m
                .put(
                    C,
                    format!("doc{i}").as_bytes(),
                    Some(format!("body{i}").as_bytes()),
                    SourceId(i as u64),
                    (0, 4),
                )
                .unwrap();
            m.attach_embedding(id, v).unwrap();
        }
        let q: Vec<f32> = vectors[5]
            .iter()
            .map(|v| v + 0.1 * rng.normal() as f32)
            .collect();
        let policy = SbgQueryPolicy {
            max_probe_bits: 6,
            max_distance_ppm: 250_000,
            min_joint_bits: 32,
        };
        let r = m.recall_semantic(&q, policy).unwrap().unwrap();
        assert_eq!(r.value, b"body5");
        assert_eq!(r.provenance.level, Level::C3Semantic);
        assert!(prompt_block(b"doc5", &r).contains("doc5=body5"));
    }
}

//! Native R2/R3 composition via the certified prerequisite graph.
use super::{AttemptOutput, EngineBackend, Job};
use crate::domain::Domain;
use crate::hash::{Canonical, Digest};
use crate::lesson::{LessonId, LessonSpec, SourceRef};
use crate::mastery::{check_partitions, Cohort, CohortResult, CorpusIdentity, ExamReport};
use crate::store::KnowledgeStore;
use crate::teacher::Verdict;
use sml_core::{tutor_rust_r2 as r2, tutor_rust_r3 as r3, tutor_rust_r6 as r6};
use std::time::Instant;

type Result<T> = std::result::Result<T, String>;

#[path = "rust_curriculum_backend.rs"]
pub mod curriculum;

/// Independently admitted canonical labels, with controller-attested lineage.
#[derive(Clone)]
pub struct RustCompositionInput {
    pub r2_train: String,
    pub r2_provenance: Digest,
    pub r3_train: String,
    pub r3_provenance: Digest,
}

/// Optional third certified lesson; existing R2/R3 identities stay unchanged.
#[derive(Clone)]
pub struct RustControlInput {
    pub composition: RustCompositionInput,
    pub r6_train: String,
    pub r6_provenance: Digest,
}

pub fn rust_composition_key(id: &LessonId) -> Digest {
    let mut c = Canonical::new("SML_TUTOR_RUST_COMPOSITION_KEY_V1");
    c.digest(id);
    c.finish()
}

fn corpus(train: &[(u8, u8)], dev: &[(u8, u8)]) -> Result<CorpusIdentity> {
    let mut parts = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    for a in 0u8..=255 {
        for b in 0u8..=255 {
            let i = usize::from(a) * 256 + usize::from(b);
            let part = if train.contains(&(a, b)) {
                0
            } else if dev.contains(&(a, b)) {
                1
            } else {
                2 + i % 2
            };
            let mut c = Canonical::new("SML_TUTOR_RUST_COMPOSITION_PAIR_V1");
            c.bytes(&[a, b]);
            parts[part].push(c.finish());
        }
    }
    let [train, dev, test, testtest] = parts;
    check_partitions(&train, &dev, &test, &testtest).map_err(|e| e.to_string())
}

fn spec(
    level: &str,
    train: &str,
    provenance: Digest,
    corpus: CorpusIdentity,
    prerequisites: Vec<LessonId>,
) -> Result<LessonSpec> {
    if provenance == Digest::ZERO || train.is_empty() || train.len() > 8192 {
        return Err("invalid Rust composition lineage or corpus size".into());
    }
    let mut payload = Canonical::new("SML_TUTOR_RUST_COMPOSITION_INPUT_V1");
    payload.str(train).digest(&corpus.digest());
    Ok(LessonSpec {
        domain: Domain::Rust,
        level: level.into(),
        skill: format!("{level}-closed-grammar-seven-programs"),
        prerequisites,
        source: SourceRef {
            name: format!("{level} canonical labels and independent oracle"),
            version: format!("{level}-U8-V1"),
            license: "PolyForm-Noncommercial-1.0.0".into(),
            authors: "Memorithm".into(),
            sha256: provenance,
        },
        payload: payload.finish(),
        difficulty: 100,
        scientific_value: 100,
        expected_gain: 100,
        user_priority: 0,
    })
}

pub(super) struct CompositionBackend {
    input: RustCompositionInput,
    r2_id: LessonId,
    r3_id: LessonId,
    r2_corpus: CorpusIdentity,
    r3_corpus: CorpusIdentity,
    control: Option<(String, LessonId)>,
}

impl CompositionBackend {
    pub(super) fn new(input: RustCompositionInput) -> Result<(Vec<LessonSpec>, Self)> {
        let r2_corpus = corpus(&r2::TRAIN, &r2::DEV)?;
        let r3_corpus = corpus(&r3::TRAIN, &r3::DEV)?;
        let parent = spec(
            "R2",
            &input.r2_train,
            input.r2_provenance,
            r2_corpus,
            Vec::new(),
        )?;
        let r2_id = parent.id();
        let child = spec(
            "R3",
            &input.r3_train,
            input.r3_provenance,
            r3_corpus,
            vec![r2_id],
        )?;
        let r3_id = child.id();
        Ok((
            vec![parent, child],
            Self {
                input,
                r2_id,
                r3_id,
                r2_corpus,
                r3_corpus,
                control: None,
            },
        ))
    }
    pub(super) fn with_control(input: RustControlInput) -> Result<(Vec<LessonSpec>, Self)> {
        let (mut specs, mut backend) = Self::new(input.composition)?;
        let mut lesson = spec(
            "R6a",
            &input.r6_train,
            input.r6_provenance,
            backend.r3_corpus,
            vec![backend.r2_id, backend.r3_id],
        )?;
        lesson.skill = "R6a-closed-grammar-four-control-programs".into();
        backend.control = Some((input.r6_train, lesson.id()));
        specs.push(lesson);
        Ok((specs, backend))
    }

    fn is_control(&self, id: &LessonId) -> bool {
        self.control
            .as_ref()
            .is_some_and(|(_, control_id)| control_id == id)
    }

    fn attempt_control(&self, job: &Job) -> AttemptOutput {
        let start = Instant::now();
        let mut out = AttemptOutput {
            report: ExamReport {
                lesson: job.id,
                corpus: self.r3_corpus,
                cohorts: Vec::new(),
            },
            checkpoint: None,
            verdicts: Vec::new(),
            teach_nanos: 0,
            learn_nanos: 0,
            validate_nanos: 0,
            abstained: false,
            detail: String::new(),
        };
        let result = (|| -> Result<String> {
            let (train, _) = self.control.as_ref().ok_or("missing R6a input")?;
            let load = |id: LessonId| -> Result<&str> {
                let (_, key, bytes) = job
                    .prereqs
                    .iter()
                    .find(|(i, _, _)| *i == id)
                    .ok_or("missing R6a prerequisite")?;
                if *key != rust_composition_key(&id) {
                    return Err("wrong prerequisite key".into());
                }
                std::str::from_utf8(bytes).map_err(|e| e.to_string())
            };
            if job.prereqs.len() != 2 {
                return Err("wrong R6a prerequisite count".into());
            }
            let parent = load(self.r2_id)?;
            let child = load(self.r3_id)?;
            let bank = r6::induce(parent, child, train).map_err(|e| e.to_string())?;
            out.learn_nanos = start.elapsed().as_nanos();
            out.verdicts = vec![Verdict::Accept; 96];
            let exam_start = Instant::now();
            let a = r2::examine(parent).map_err(|e| e.to_string())?;
            let b = r3::examine(parent, child).map_err(|e| e.to_string())?;
            let c = r6::examine(parent, child, &bank).map_err(|e| e.to_string())?;
            for (id, totals) in [(self.r2_id, a), (self.r3_id, b)] {
                let total = totals.iter().sum();
                out.report.cohorts.push(CohortResult {
                    cohort: Cohort::Retention(rust_composition_key(&id)),
                    correct: total,
                    total,
                    abstained: 0,
                });
            }
            add_exam(&mut out, c);
            out.validate_nanos = exam_start.elapsed().as_nanos();
            Ok(bank)
        })();
        match result {
            Ok(bank) => out.checkpoint = Some(bank.into_bytes()),
            Err(e) => {
                out.detail = e;
                out.verdicts.push(Verdict::Reject(out.detail.clone()));
            }
        }
        out
    }
}

fn add_exam(out: &mut AttemptOutput, totals: [u64; 4]) {
    for (cohort, total) in [
        Cohort::TrainRecall,
        Cohort::Dev,
        Cohort::Test,
        Cohort::TestTest,
    ]
    .into_iter()
    .zip(totals)
    {
        out.report.cohorts.push(CohortResult {
            cohort,
            correct: total,
            total,
            abstained: 0,
        });
    }
    let total = totals.iter().sum();
    out.report.cohorts.push(CohortResult {
        cohort: Cohort::Reload,
        correct: total,
        total,
        abstained: 0,
    });
}

impl EngineBackend for CompositionBackend {
    fn key(&self, id: &LessonId) -> Digest {
        rust_composition_key(id)
    }

    fn teacher_name(&self, id: &LessonId) -> &str {
        if self.is_control(id) {
            "r6a-canonical-train"
        } else if *id == self.r2_id {
            "r2-canonical-train"
        } else {
            "r3-canonical-train"
        }
    }

    fn model_version(&self, id: &LessonId) -> &str {
        if self.is_control(id) {
            "sml-core-r6a-u8-v1"
        } else if *id == self.r2_id {
            "sml-core-r2-u8-v1"
        } else {
            "sml-core-r3-u8-v1"
        }
    }

    fn attempt(&self, job: &Job) -> AttemptOutput {
        if self.is_control(&job.id) {
            return self.attempt_control(job);
        }
        let parent = job.id == self.r2_id;
        let mut out = AttemptOutput {
            report: ExamReport {
                lesson: job.id,
                corpus: if parent {
                    self.r2_corpus
                } else {
                    self.r3_corpus
                },
                cohorts: Vec::new(),
            },
            checkpoint: None,
            verdicts: Vec::new(),
            teach_nanos: 0,
            learn_nanos: 0,
            validate_nanos: 0,
            abstained: false,
            detail: String::new(),
        };
        let memory = match job.prereqs.as_slice() {
            [] if parent => None,
            [(id, key, bytes)]
                if job.id == self.r3_id
                    && *id == self.r2_id
                    && *key == rust_composition_key(id) =>
            {
                match std::str::from_utf8(bytes) {
                    Ok(raw) => Some(raw),
                    Err(e) => {
                        out.detail = e.to_string();
                        return out;
                    }
                }
            }
            _ => {
                out.detail = "missing or wrong certified R2 prerequisite".into();
                return out;
            }
        };
        let start = Instant::now();
        let bank = match memory {
            Some(raw) => r3::induce(raw, &self.input.r3_train),
            None => r2::induce(&self.input.r2_train),
        };
        let bank = match bank {
            Ok(bank) => bank,
            Err(e) => {
                out.detail = e.to_string();
                out.verdicts.push(Verdict::Reject(out.detail.clone()));
                return out;
            }
        };
        out.learn_nanos = start.elapsed().as_nanos();
        out.verdicts = vec![Verdict::Accept; if parent { 112 } else { 168 }];
        let start = Instant::now();
        let checked = (|| -> Result<()> {
            let totals = match memory {
                Some(raw) => {
                    let retained = r2::examine(raw).map_err(|e| e.to_string())?;
                    let total = retained.iter().sum();
                    out.report.cohorts.push(CohortResult {
                        cohort: Cohort::Retention(rust_composition_key(&self.r2_id)),
                        correct: total,
                        total,
                        abstained: 0,
                    });
                    r3::examine(raw, &bank)
                }
                None => r2::examine(&bank),
            }
            .map_err(|e| e.to_string())?;
            add_exam(&mut out, totals);
            Ok(())
        })();
        match checked {
            Ok(()) => out.checkpoint = Some(bank.into_bytes()),
            Err(e) => out.detail = e,
        }
        out.validate_nanos = start.elapsed().as_nanos();
        out
    }
}

/// Receipt for extending a certified R2/R3 prefix with R6a.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ControlExtension {
    pub publication: crate::store::CommitOutcome,
    pub recalled: usize,
    pub induced: usize,
    /// Sum of the three independent exhaustive examinations, excluding
    /// duplicate retention and reload accounting in certificates.
    pub examined_cases: u64,
}

fn reconstruct_bank(
    spec: &LessonSpec,
    corpus: CorpusIdentity,
    bank: &str,
    totals: [u64; 4],
    retained: &[(Digest, [u64; 4])],
) -> Result<crate::store::StagedEntry> {
    let lesson = spec.id();
    let mut out = AttemptOutput {
        report: ExamReport {
            lesson,
            corpus,
            cohorts: Vec::new(),
        },
        checkpoint: None,
        verdicts: Vec::new(),
        teach_nanos: 0,
        learn_nanos: 0,
        validate_nanos: 0,
        abstained: false,
        detail: String::new(),
    };
    for (key, counts) in retained {
        let total = counts.iter().sum();
        out.report.cohorts.push(CohortResult {
            cohort: Cohort::Retention(*key),
            correct: total,
            total,
            abstained: 0,
        });
    }
    add_exam(&mut out, totals);
    let keys: Vec<_> = retained.iter().map(|(key, _)| *key).collect();
    let certificate =
        crate::mastery::certify(lesson, &out.report, &keys).map_err(|e| e.to_string())?;
    Ok(crate::store::StagedEntry::new(
        &certificate,
        rust_composition_key(&lesson),
        bank.as_bytes().to_vec(),
    ))
}

/// A teacher request is bound to the exact certified memory snapshot.
/// It contains only task definitions and TRAIN query coordinates, not labels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DynamicControlRequest {
    pub base_version: u64,
    pub text: String,
}

impl DynamicControlRequest {
    pub fn digest(&self) -> Digest {
        Digest::of(self.text.as_bytes())
    }
}

/// Produce an acquisition request from an independently examined R2/R3 prefix.
/// This first R7e contract admits only a missing R6a objective. If any R6a
/// bank already exists, refuse a new acquisition under different provenance.
/// Recovery of such a bank must use its original admitted lineage.
pub fn plan_dynamic_control(
    store: &KnowledgeStore,
    input: RustCompositionInput,
) -> Result<DynamicControlRequest> {
    let snapshot = store.snapshot().map_err(|e| e.to_string())?;
    if store.audit().map_err(|e| e.to_string())? != snapshot.entries.len() {
        return Err("dynamic control memory audit incomplete".into());
    }
    let (specs, backend) = CompositionBackend::new(input)?;
    let mut banks = Vec::new();
    for spec in &specs {
        let id = spec.id();
        let key = rust_composition_key(&id);
        let rec = snapshot
            .entries
            .get(&key)
            .ok_or("missing dynamic prerequisite")?;
        let bytes = store
            .get(&key)
            .map_err(|e| e.to_string())?
            .ok_or("missing dynamic prerequisite bank")?;
        if rec.lesson != id || Digest::of(&bytes) != rec.object {
            return Err("dynamic prerequisite identity mismatch".into());
        }
        banks.push(String::from_utf8(bytes).map_err(|e| e.to_string())?);
    }
    let a = r2::examine(&banks[0]).map_err(|e| e.to_string())?;
    let b = r3::examine(&banks[0], &banks[1]).map_err(|e| e.to_string())?;
    let first = reconstruct_bank(&specs[0], backend.r2_corpus, &banks[0], a, &[])?;
    let second = reconstruct_bank(
        &specs[1],
        backend.r3_corpus,
        &banks[1],
        b,
        &[(first.record().key, a)],
    )?;
    for entry in [&first, &second] {
        if snapshot.entries.get(&entry.record().key) != Some(entry.record()) {
            return Err("dynamic prerequisite certificate mismatch".into());
        }
    }
    for (key, rec) in &snapshot.entries {
        let bytes = store
            .get(key)
            .map_err(|e| e.to_string())?
            .ok_or("missing existing memory object")?;
        if Digest::of(&bytes) != rec.object {
            return Err("dynamic memory object changed".into());
        }
        if bytes.starts_with(b"SML_TUTOR_R6A_BANK_V1\n") {
            return Err("control bank already present; recall original lineage".into());
        }
    }
    let request = control_request(&snapshot, first.record().key, second.record().key)?;
    if store.snapshot().map_err(|e| e.to_string())? != snapshot {
        return Err("dynamic planning snapshot changed".into());
    }
    Ok(request)
}

fn control_request(
    snapshot: &crate::store::Snapshot,
    r2_key: Digest,
    r3_key: Digest,
) -> Result<DynamicControlRequest> {
    let manifest = snapshot.manifest.ok_or("missing dynamic base manifest")?;
    let text = format!(
        "SML_TUTOR_R7E_REQUEST_V1\nbase_version|{}\nbase_manifest|{}\nprerequisite|R2|{}\nprerequisite|R3|{}\n{}",
        snapshot.version,
        manifest.to_hex(),
        r2_key.to_hex(),
        r3_key.to_hex(),
        r6::teacher_request()
    );
    Ok(DynamicControlRequest {
        base_version: snapshot.version,
        text,
    })
}

/// Admit teacher labels only after re-binding the original request to the
/// current memory and verifying every row with the independent Rust oracle.
/// The controller supplies an attested digest of its raw response lineage;
/// this function binds that digest but does not authenticate external I/O.
pub fn admit_dynamic_control(
    store: &KnowledgeStore,
    input: RustCompositionInput,
    request: &DynamicControlRequest,
    train: String,
    raw_lineage: Digest,
) -> Result<RustControlInput> {
    if plan_dynamic_control(store, input.clone())? != *request {
        return Err("stale or foreign dynamic request".into());
    }
    control_input(input, request, train, raw_lineage)
}

fn control_input(
    input: RustCompositionInput,
    request: &DynamicControlRequest,
    train: String,
    raw_lineage: Digest,
) -> Result<RustControlInput> {
    if raw_lineage == Digest::ZERO {
        return Err("missing dynamic response lineage".into());
    }
    r6::admit_teacher_train(&train).map_err(|e| e.to_string())?;
    let mut provenance = Canonical::new("SML_TUTOR_R7E_ADMITTED_LINEAGE_V1");
    provenance
        .digest(&request.digest())
        .digest(&Digest::of(train.as_bytes()))
        .digest(&raw_lineage);
    Ok(RustControlInput {
        composition: input,
        r6_train: train,
        r6_provenance: provenance.finish(),
    })
}

/// Audit an imported R7e store against its original, independently attested
/// teacher lineage. Require the exact single-entry publication over the
/// originating snapshot. Never induce or publish a missing bank.
pub fn recall_dynamic_control(
    store: &KnowledgeStore,
    input: RustCompositionInput,
    request: &DynamicControlRequest,
    train: String,
    raw_lineage: Digest,
) -> Result<(crate::store::Snapshot, u64)> {
    let (checked, origin) = inspect_dynamic_origin(store, input, request, train, raw_lineage)?;
    if checked.snapshot != origin {
        return Err("dynamic recall requires the original acquisition head".into());
    }
    Ok((checked.snapshot, checked.examined_cases))
}

fn inspect_dynamic_origin(
    store: &KnowledgeStore,
    input: RustCompositionInput,
    request: &DynamicControlRequest,
    train: String,
    raw_lineage: Digest,
) -> Result<(ControlInspection, crate::store::Snapshot)> {
    let version = request
        .base_version
        .checked_add(1)
        .ok_or("invalid dynamic request base version")?;
    let admitted = control_input(input, request, train, raw_lineage)?;
    let checked = inspect_control_memory(
        store,
        admitted,
        store.version().map_err(|e| e.to_string())?,
        false,
    )?;
    if !checked.existing {
        return Err("missing certified dynamic control bank".into());
    }
    let parent = store
        .snapshot_at(request.base_version)
        .map_err(|e| e.to_string())?;
    let origin = store.snapshot_at(version).map_err(|e| e.to_string())?;
    let [first, second, control] = checked.entries.as_slice() else {
        return Err("incomplete dynamic control inspection".into());
    };
    if control_request(&parent, first.record().key, second.record().key)? != *request {
        return Err("dynamic control request differs from the original base".into());
    }
    let mut extended = parent.entries;
    if extended
        .insert(control.record().key, *control.record())
        .is_some()
        || extended != origin.entries
        || !origin
            .entries
            .iter()
            .all(|(key, entry)| checked.snapshot.entries.get(key) == Some(entry))
    {
        return Err("dynamic control memory is not the original single append".into());
    }
    if store.snapshot().map_err(|e| e.to_string())? != checked.snapshot {
        return Err("dynamic recall snapshot changed".into());
    }
    Ok((checked, origin))
}

struct ControlInspection {
    snapshot: crate::store::Snapshot,
    specs: Vec<LessonSpec>,
    entries: Vec<crate::store::StagedEntry>,
    existing: bool,
    examined_cases: u64,
    counts: Vec<[u64; 4]>,
}

fn inspect_control_memory(
    store: &KnowledgeStore,
    input: RustControlInput,
    base_version: u64,
    acquire_missing: bool,
) -> Result<ControlInspection> {
    let snapshot = store.snapshot().map_err(|e| e.to_string())?;
    if snapshot.version != base_version {
        return Err("stale control extension version".into());
    }
    if store.audit().map_err(|e| e.to_string())? != snapshot.entries.len() {
        return Err("incomplete control extension memory audit".into());
    }
    let (specs, backend) = CompositionBackend::with_control(input.clone())?;
    let keys: Vec<_> = specs
        .iter()
        .map(|spec| rust_composition_key(&spec.id()))
        .collect();
    let load = |index: usize| -> Result<String> {
        let rec = snapshot
            .entries
            .get(&keys[index])
            .ok_or("missing certified prerequisite")?;
        if rec.lesson != specs[index].id() {
            return Err("wrong recalled lesson identity".into());
        }
        let bytes = store
            .get(&keys[index])
            .map_err(|e| e.to_string())?
            .ok_or("missing recalled bank")?;
        if Digest::of(&bytes) != rec.object {
            return Err("recalled payload changed".into());
        }
        String::from_utf8(bytes).map_err(|e| e.to_string())
    };
    let parent = load(0)?;
    let child = load(1)?;
    let a = r2::examine(&parent).map_err(|e| e.to_string())?;
    let b = r3::examine(&parent, &child).map_err(|e| e.to_string())?;
    let first = reconstruct_bank(&specs[0], backend.r2_corpus, &parent, a, &[])?;
    let second = reconstruct_bank(&specs[1], backend.r3_corpus, &child, b, &[(keys[0], a)])?;
    for entry in [&first, &second] {
        if snapshot.entries.get(&entry.record().key) != Some(entry.record()) {
            return Err("recalled prerequisite certificate mismatch".into());
        }
    }
    let existing = snapshot.entries.contains_key(&keys[2]);
    if !existing && !acquire_missing {
        if store.snapshot().map_err(|e| e.to_string())? != snapshot {
            return Err("control inspection snapshot changed".into());
        }
        return Ok(ControlInspection {
            snapshot,
            specs,
            entries: vec![first, second],
            existing,
            examined_cases: a.iter().chain(&b).sum(),
            counts: vec![a, b],
        });
    }
    let control = if existing {
        load(2)?
    } else {
        r6::induce(&parent, &child, &input.r6_train).map_err(|e| e.to_string())?
    };
    let c = r6::examine(&parent, &child, &control).map_err(|e| e.to_string())?;
    let third = reconstruct_bank(
        &specs[2],
        backend.r3_corpus,
        &control,
        c,
        &[(keys[0], a), (keys[1], b)],
    )?;
    if existing && snapshot.entries.get(&keys[2]) != Some(third.record()) {
        return Err("recalled control certificate mismatch".into());
    }
    if store.snapshot().map_err(|e| e.to_string())? != snapshot {
        return Err("control extension snapshot changed".into());
    }
    Ok(ControlInspection {
        snapshot,
        specs,
        entries: vec![first, second, third],
        existing,
        examined_cases: a.iter().chain(&b).chain(&c).sum(),
        counts: vec![a, b, c],
    })
}

/// Recall the certified prefix and publish only a missing R6a.
pub fn extend_rust_control_from_memory(
    store: &KnowledgeStore,
    input: RustControlInput,
    base_version: u64,
) -> Result<ControlExtension> {
    let checked = inspect_control_memory(store, input, base_version, true)?;
    let publication = store
        .commit_certified_extension(base_version, checked.entries)
        .map_err(|e| e.to_string())?;
    Ok(ControlExtension {
        publication,
        recalled: 2 + usize::from(checked.existing),
        induced: usize::from(!checked.existing),
        examined_cases: checked.examined_cases,
    })
}

/// Plan over actual independently reconstructed shared-memory certificates.
/// The admitted R2/R3 prefix is required; this operation never induces R6a
/// or publishes any records, including when all three banks already exist.
pub fn plan_rust_control_memory(
    store: &KnowledgeStore,
    input: RustControlInput,
    budget: usize,
) -> Result<crate::gap::GapPlan> {
    let version = store.version().map_err(|e| e.to_string())?;
    let checked = inspect_control_memory(store, input, version, false)?;
    let mut registry = crate::registry::LessonRegistry::new();
    for spec in checked.specs {
        let id = spec.id();
        registry.register(spec).map_err(|e| e.to_string())?;
        if checked
            .snapshot
            .entries
            .contains_key(&rust_composition_key(&id))
        {
            registry
                .restore_state(&id, crate::domain::KnowledgeState::Consolidated)
                .map_err(|e| e.to_string())?;
        }
    }
    let plan = crate::gap::plan(&registry, store, rust_composition_key, budget)?;
    if store.snapshot().map_err(|e| e.to_string())? != checked.snapshot {
        return Err("control gap snapshot changed".into());
    }
    Ok(plan)
}

/// A bounded supervisor runner over the shared R2/R3/R6 memory.
pub struct SharedControlRunner<'a> {
    store: &'a KnowledgeStore,
    input: RustControlInput,
}

impl<'a> SharedControlRunner<'a> {
    pub fn new(store: &'a KnowledgeStore, input: RustControlInput) -> Self {
        Self { store, input }
    }

    fn control_id(&self) -> Result<LessonId> {
        let (specs, _) = CompositionBackend::with_control(self.input.clone())?;
        Ok(specs[2].id())
    }

    fn spec(&self, base: &crate::store::Snapshot) -> Result<crate::supervisor::JobSpec> {
        let manifest = base.manifest.ok_or("missing certified prefix manifest")?;
        Ok(crate::supervisor::JobSpec::new("rust-control-shared-v1")
            .param("lesson", self.control_id()?.to_hex())
            .param("base_version", base.version)
            .param("base_manifest", manifest.to_hex()))
    }

    /// Admit a real composition gap; do not enqueue already recalled banks.
    pub fn submit_gap(
        &self,
        supervisor: &mut crate::supervisor::Supervisor,
    ) -> Result<Option<crate::supervisor::JobId>> {
        if !supervisor.state().dispatches()
            || supervisor.pending() != 0
            || supervisor.breaker_tripped()
        {
            return Ok(None);
        }
        let base = self.store.snapshot().map_err(|e| e.to_string())?;
        let plan = plan_rust_control_memory(self.store, self.input.clone(), 1)?;
        if self.store.snapshot().map_err(|e| e.to_string())? != base || plan.version != base.version
        {
            return Err("shared control planning snapshot changed".into());
        }
        let lesson = self.control_id()?;
        if plan.selected.is_empty() {
            if !plan.gaps.is_empty() {
                return Err("shared control curriculum blocked".into());
            }
            return Ok(None);
        }
        if plan.selected != [lesson] {
            return Err("unexpected shared control objective".into());
        }
        let spec = self.spec(&base)?;
        if supervisor.known(&spec.id()) {
            return Err("unresolved shared control job already known".into());
        }
        supervisor
            .submit_gap_cycle(&[crate::supervisor::GapCandidate {
                spec,
                plan: &plan,
                lesson,
            }])
            .map_err(|e| e.to_string())
    }

    fn bound_base(
        &self,
        id: crate::supervisor::JobId,
        spec: &crate::supervisor::JobSpec,
    ) -> Result<crate::store::Snapshot> {
        let version = spec
            .params
            .get("base_version")
            .ok_or("missing shared control version")?
            .parse::<u64>()
            .map_err(|e| e.to_string())?;
        let base = self.store.snapshot_at(version).map_err(|e| e.to_string())?;
        let expected = self.spec(&base)?;
        if expected.id() != id || spec.id() != id {
            return Err("shared control job identity mismatch".into());
        }
        let (specs, _) = CompositionBackend::with_control(self.input.clone())?;
        for prior in &specs[..2] {
            if base
                .entries
                .get(&rust_composition_key(&prior.id()))
                .is_none_or(|record| record.lesson != prior.id())
            {
                return Err("missing original certified prefix".into());
            }
        }
        if base
            .entries
            .contains_key(&rust_composition_key(&specs[2].id()))
        {
            return Err("control objective was already present at admission".into());
        }
        Ok(base)
    }

    /// Only the exact one-entry extension of the admitted base is a valid
    /// receipt. This also handles a crash after HEAD but before Succeed.
    fn verify_extension(&self, base: &crate::store::Snapshot) -> Result<u64> {
        let current = self.store.snapshot().map_err(|e| e.to_string())?;
        let expected_version = base.version.checked_add(1).ok_or("version overflow")?;
        let key = rust_composition_key(&self.control_id()?);
        if current.version != expected_version
            || current.entries.len() != base.entries.len() + 1
            || !current.entries.contains_key(&key)
            || base
                .entries
                .iter()
                .any(|(key, record)| current.entries.get(key) != Some(record))
        {
            return Err("shared control receipt does not extend admitted base exactly".into());
        }
        let checked =
            inspect_control_memory(self.store, self.input.clone(), current.version, false)?;
        if !checked.existing || checked.snapshot != current {
            return Err("shared control receipt changed during examination".into());
        }
        Ok(checked.examined_cases)
    }
}

impl crate::supervisor::CycleRunner for SharedControlRunner<'_> {
    fn run(
        &mut self,
        id: crate::supervisor::JobId,
        spec: &crate::supervisor::JobSpec,
        mode: crate::supervisor::Mode,
        cancel: &crate::executor::CancellationToken,
    ) -> Result<crate::supervisor::CycleReport> {
        if mode != crate::supervisor::Mode::Simulation || cancel.is_cancelled() {
            return Err("shared control runner requires non-cancelled experimental mode".into());
        }
        let base = self.bound_base(id, spec)?;
        let current = self.store.snapshot().map_err(|e| e.to_string())?;
        let (induced, cases, replay) = if current == base {
            let receipt =
                extend_rust_control_from_memory(self.store, self.input.clone(), base.version)?;
            if receipt.induced != 1
                || receipt.recalled != 2
                || receipt.publication.added != 1
                || receipt.publication.idempotent != 2
            {
                return Err("unexpected shared control acquisition receipt".into());
            }
            (receipt.induced, receipt.examined_cases, false)
        } else {
            (0, self.verify_extension(&base)?, true)
        };
        Ok(crate::supervisor::CycleReport {
            new_certified: 1,
            reexamined: 2,
            rejected: 0,
            store_version: base.version + 1,
            detail: format!("shared-control induced={induced} cases={cases} exact_replay={replay}"),
        })
    }

    fn verify(
        &mut self,
        id: crate::supervisor::JobId,
        spec: &crate::supervisor::JobSpec,
    ) -> Result<()> {
        self.verify_extension(&self.bound_base(id, spec)?)
            .map(|_| ())
    }

    fn rollback(
        &mut self,
        _id: crate::supervisor::JobId,
        _spec: &crate::supervisor::JobSpec,
    ) -> Result<()> {
        Err("shared publication requires operator recovery; refusing rollback".into())
    }
}

/// Independently re-examine both stored banks, including the actual parent.
pub fn reexamine_rust_composition(
    store: &KnowledgeStore,
    input: RustCompositionInput,
) -> Result<(u64, u64)> {
    let (specs, _) = CompositionBackend::new(input)?;
    let snapshot = store.snapshot().map_err(|e| e.to_string())?;
    let mut banks = Vec::new();
    for spec in specs {
        let id = spec.id();
        let key = rust_composition_key(&id);
        let rec = snapshot
            .entries
            .get(&key)
            .ok_or("missing composition record")?;
        if rec.lesson != id {
            return Err("composition record identity mismatch".into());
        }
        let bytes = store
            .get(&key)
            .map_err(|e| e.to_string())?
            .ok_or("missing composition bank")?;
        banks.push(String::from_utf8(bytes).map_err(|e| e.to_string())?);
    }
    let parent = r2::examine(&banks[0]).map_err(|e| e.to_string())?;
    let child = r3::examine(&banks[0], &banks[1]).map_err(|e| e.to_string())?;
    if store.snapshot().map_err(|e| e.to_string())? != snapshot {
        return Err("composition store changed during exam".into());
    }
    Ok((parent.iter().sum(), child.iter().sum()))
}

/// Replay a bounded repair against a pinned shared-store snapshot. Publication
/// is append-only: the original certified bank and its history remain intact.
/// A repair of an externally damaged working copy is not a storage-corruption
/// recovery mechanism.
pub fn publish_control_repair(
    store: &KnowledgeStore,
    input: RustControlInput,
    damaged: &str,
    budget: usize,
    proposal: &r6::RepairProposal,
) -> Result<Option<crate::store::CommitOutcome>> {
    use crate::mastery::certify;
    use crate::store::{StagedEntry, Transaction};

    let snapshot = store.snapshot().map_err(|e| e.to_string())?;
    store.audit().map_err(|e| e.to_string())?;
    let (specs, backend) = CompositionBackend::with_control(input.clone())?;
    let load = |spec: &LessonSpec| -> Result<String> {
        let id = spec.id();
        let key = rust_composition_key(&id);
        let rec = snapshot.entries.get(&key).ok_or("missing certified bank")?;
        if rec.lesson != id {
            return Err("wrong certified bank identity".into());
        }
        let bytes = store
            .get(&key)
            .map_err(|e| e.to_string())?
            .ok_or("missing certified payload")?;
        if Digest::of(&bytes) != rec.object {
            return Err("certified payload changed".into());
        }
        String::from_utf8(bytes).map_err(|e| e.to_string())
    };
    let parent = load(&specs[0])?;
    let child = load(&specs[1])?;
    let original = load(&specs[2])?;
    r6::verify_repair(&parent, &child, damaged, &input.r6_train, budget, proposal)
        .map_err(|e| e.to_string())?;
    let Some(candidate) = proposal.candidate.as_ref() else {
        return Ok(None);
    };
    // Compile and independently examine before any write to the shared store.
    let a = r2::examine(&parent).map_err(|e| e.to_string())?;
    let b = r3::examine(&parent, &child).map_err(|e| e.to_string())?;
    let c = r6::examine(&parent, &child, candidate).map_err(|e| e.to_string())?;
    if candidate != &original || damaged == original {
        return Err("repair must exactly recover a changed certified bank".into());
    }
    let mut identity = Canonical::new("SML_TUTOR_R7C_REPAIR_V1");
    identity.digest(&specs[2].id());
    identity.digest(&Digest::of(damaged.as_bytes()));
    identity.digest(&Digest::of(candidate.as_bytes()));
    let lesson = identity.finish();
    let mut out = AttemptOutput {
        report: ExamReport {
            lesson,
            corpus: backend.r3_corpus,
            cohorts: Vec::new(),
        },
        checkpoint: None,
        verdicts: Vec::new(),
        teach_nanos: 0,
        learn_nanos: 0,
        validate_nanos: 0,
        abstained: false,
        detail: String::new(),
    };
    let keys = [
        rust_composition_key(&specs[0].id()),
        rust_composition_key(&specs[1].id()),
    ];
    for (key, totals) in keys.into_iter().zip([a, b]) {
        let total = totals.iter().sum();
        out.report.cohorts.push(CohortResult {
            cohort: Cohort::Retention(key),
            correct: total,
            total,
            abstained: 0,
        });
    }
    add_exam(&mut out, c);
    let certificate = certify(lesson, &out.report, &keys).map_err(|e| e.to_string())?;
    let entry = StagedEntry::new(
        &certificate,
        rust_composition_key(&lesson),
        candidate.as_bytes().to_vec(),
    );
    if store.snapshot().map_err(|e| e.to_string())? != snapshot {
        return Err("repair snapshot changed".into());
    }
    store
        .commit(&Transaction {
            base_version: snapshot.version,
            entries: vec![entry],
        })
        .map(Some)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::KnowledgeState;
    use crate::engine::{math_curriculum, Engine, EngineConfig};
    use crate::executor::CancellationToken;

    #[test]
    fn dynamic_teacher_request_admits_only_bound_oracle_verified_labels() {
        let root =
            std::env::temp_dir().join(format!("sml-tutor-r7e-request-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let composition = RustCompositionInput {
            r2_train: r2::fixture(),
            r2_provenance: Digest::of(b"dynamic-r2"),
            r3_train: r3::fixture(),
            r3_provenance: Digest::of(b"dynamic-r3"),
        };
        let cfg = EngineConfig {
            workers: 1,
            wave: 1,
            ..EngineConfig::default()
        };
        let store = KnowledgeStore::open(root.join("shared")).unwrap();
        assert!(plan_dynamic_control(&store, composition.clone()).is_err());
        let cancel = CancellationToken::new();
        let (mut prior, _) =
            Engine::open_rust_composition(&root.join("prior"), composition.clone(), cfg).unwrap();
        prior.run(&cancel).unwrap();
        prior.publish_certified_cycle(&store).unwrap();
        let before = store.snapshot().unwrap();
        let request = plan_dynamic_control(&store, composition.clone()).unwrap();
        assert_eq!(request.base_version, before.version);
        assert_eq!(
            request,
            plan_dynamic_control(&store, composition.clone()).unwrap()
        );
        assert_eq!(
            request
                .text
                .lines()
                .filter(|line| line.starts_with("query|"))
                .count(),
            96
        );
        assert!(request
            .text
            .lines()
            .filter(|line| line.starts_with("query|"))
            .all(|line| line.split('|').count() == 4));
        assert_eq!(store.snapshot().unwrap(), before);
        // Oracle fixture is used only by this unit test, never by acquisition.
        let train = r6::fixture();
        let lineage = Digest::of(b"synthetic-response-records");
        let mut foreign = request.clone();
        foreign.text.push_str("extra");
        assert!(admit_dynamic_control(
            &store,
            composition.clone(),
            &foreign,
            train.clone(),
            lineage,
        )
        .is_err());
        let wrong = train.replacen("0|0|0|0", "0|0|0|1", 1);
        assert_ne!(wrong, train);
        assert!(
            admit_dynamic_control(&store, composition.clone(), &request, wrong, lineage).is_err()
        );
        assert!(admit_dynamic_control(
            &store,
            composition.clone(),
            &request,
            train.clone(),
            Digest::ZERO,
        )
        .is_err());
        let admitted = admit_dynamic_control(
            &store,
            composition.clone(),
            &request,
            train.clone(),
            lineage,
        )
        .unwrap();
        assert_ne!(admitted.r6_provenance, lineage);
        assert_eq!(admitted.r6_train, train);
        assert_eq!(store.snapshot().unwrap(), before);
        let (mut math, _) =
            Engine::open(&root.join("math"), math_curriculum(4, 7, 2, 11), cfg).unwrap();
        math.run(&cancel).unwrap();
        math.publish_certified_cycle(&store).unwrap();
        assert!(admit_dynamic_control(
            &store,
            composition.clone(),
            &request,
            train.clone(),
            lineage,
        )
        .is_err());
        let request = plan_dynamic_control(&store, composition.clone()).unwrap();
        let admitted = admit_dynamic_control(
            &store,
            composition.clone(),
            &request,
            train.clone(),
            lineage,
        )
        .unwrap();
        assert!(recall_dynamic_control(
            &store,
            composition.clone(),
            &request,
            train.clone(),
            lineage,
        )
        .is_err());
        let receipt =
            extend_rust_control_from_memory(&store, admitted.clone(), request.base_version)
                .unwrap();
        assert_eq!((receipt.recalled, receipt.induced), (2, 1));
        assert_eq!(receipt.examined_cases, 1_179_648);
        let after = store.snapshot().unwrap();
        assert_eq!(after.entries.len(), 7);
        let reopened = KnowledgeStore::open(root.join("shared")).unwrap();
        assert!(recall_dynamic_control(
            &reopened,
            composition.clone(),
            &request,
            train.clone(),
            Digest::of(b"foreign-response-records"),
        )
        .is_err());
        assert_eq!(
            recall_dynamic_control(&reopened, composition.clone(), &request, train, lineage)
                .unwrap(),
            (after.clone(), 1_179_648)
        );
        assert_eq!(reopened.snapshot().unwrap(), after);
        assert!(plan_dynamic_control(&store, composition).is_err());
        assert_eq!(
            extend_rust_control_from_memory(&store, admitted, after.version)
                .unwrap()
                .induced,
            0
        );
        assert_eq!(store.snapshot().unwrap(), after);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn r7a_control_curriculum_preserves_composition_identity_and_reloads() {
        let root = std::env::temp_dir().join(format!("sml-tutor-r7a-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let input = RustControlInput {
            composition: RustCompositionInput {
                r2_train: r2::fixture(),
                r2_provenance: Digest::of(b"synthetic-r7a-r2"),
                r3_train: r3::fixture(),
                r3_provenance: Digest::of(b"synthetic-r7a-r3"),
            },
            r6_train: r6::fixture(),
            r6_provenance: Digest::of(b"synthetic-r7a-r6"),
        };
        let (old, _) = CompositionBackend::new(input.composition.clone()).unwrap();
        let (specs, _) = CompositionBackend::with_control(input.clone()).unwrap();
        assert_eq!(old[0].id(), specs[0].id());
        assert_eq!(old[1].id(), specs[1].id());
        let cfg = EngineConfig {
            workers: 1,
            wave: 1,
            ..EngineConfig::default()
        };
        let cancel = CancellationToken::new();
        let target = KnowledgeStore::open(root.join("shared")).unwrap();
        let (mut math, _) =
            Engine::open(&root.join("math"), math_curriculum(4, 7, 2, 11), cfg).unwrap();
        math.run(&cancel).unwrap();
        math.publish_certified_cycle(&target).unwrap();
        let (mut prior, _) =
            Engine::open_rust_composition(&root.join("prior"), input.composition.clone(), cfg)
                .unwrap();
        prior.run(&cancel).unwrap();
        assert_eq!(prior.publish_certified_cycle(&target).unwrap().added, 2);
        let before = target.snapshot().unwrap();
        assert_eq!(before.entries.len(), 6);
        let (mut engine, _) =
            Engine::open_rust_control(&root.join("rust"), input.clone(), cfg).unwrap();
        let summary = engine.run(&cancel).unwrap();
        assert_eq!(summary.states.get(&KnowledgeState::Consolidated), Some(&3));
        assert!(engine.publish_certified_cycle(&target).is_err());
        let receipt = engine
            .publish_certified_extension(&target, before.version)
            .unwrap();
        assert_eq!((receipt.added, receipt.idempotent), (1, 2));
        assert_eq!(receipt.version, before.version + 1);
        assert!(engine
            .publish_certified_extension(&target, before.version)
            .is_err());
        let after = target.snapshot().unwrap();
        assert_eq!(after.entries.len(), 7);
        for (key, record) in before.entries {
            assert_eq!(after.entries.get(&key), Some(&record));
        }
        drop(engine);
        drop(target);
        let target = KnowledgeStore::open(root.join("shared")).unwrap();
        assert_eq!(target.snapshot().unwrap(), after);
        assert_eq!(target.audit().unwrap(), 7);
        let banks: Vec<_> = specs
            .iter()
            .map(|spec| {
                String::from_utf8(
                    target
                        .get(&rust_composition_key(&spec.id()))
                        .unwrap()
                        .unwrap(),
                )
                .unwrap()
            })
            .collect();
        assert_eq!(
            r6::induce(&banks[0], &banks[1], &input.r6_train).unwrap(),
            banks[2]
        );
        assert_eq!(
            r6::examine(&banks[0], &banks[1], &banks[2])
                .unwrap()
                .iter()
                .sum::<u64>(),
            262144
        );
        assert_eq!(
            reexamine_rust_composition(&target, input.composition.clone()).unwrap(),
            (458752, 458752)
        );
        let (mut engine, _) = Engine::open_rust_control(&root.join("rust"), input, cfg).unwrap();
        engine.run(&cancel).unwrap();
        // A reopened engine has no live reports: never bypass the certificate gate.
        assert!(engine.publish_certified_cycle(&target).is_err());
        assert!(engine
            .publish_certified_extension(&target, after.version)
            .is_err());
        assert_eq!(target.snapshot().unwrap(), after);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn recall_extends_only_missing_control_and_reconstructs_certificates_on_restart() {
        let root =
            std::env::temp_dir().join(format!("sml-tutor-r7cd-recall-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let input = RustControlInput {
            composition: RustCompositionInput {
                r2_train: r2::fixture(),
                r2_provenance: Digest::of(b"recall-r2"),
                r3_train: r3::fixture(),
                r3_provenance: Digest::of(b"recall-r3"),
            },
            r6_train: r6::fixture(),
            r6_provenance: Digest::of(b"recall-r6"),
        };
        let cfg = EngineConfig {
            workers: 1,
            wave: 1,
            ..EngineConfig::default()
        };
        let mut target = KnowledgeStore::open(root.join("shared")).unwrap();
        assert!(extend_rust_control_from_memory(&target, input.clone(), 0).is_err());
        let cancel = CancellationToken::new();
        let (mut math, _) =
            Engine::open(&root.join("math"), math_curriculum(4, 7, 2, 11), cfg).unwrap();
        math.run(&cancel).unwrap();
        math.publish_certified_cycle(&target).unwrap();
        let (mut prior, _) =
            Engine::open_rust_composition(&root.join("prior"), input.composition.clone(), cfg)
                .unwrap();
        prior.run(&cancel).unwrap();
        prior.publish_certified_cycle(&target).unwrap();
        drop(prior);
        let before = target.snapshot().unwrap();
        let mut foreign = input.clone();
        foreign.composition.r2_provenance = Digest::of(b"foreign");
        assert!(extend_rust_control_from_memory(&target, foreign, before.version).is_err());
        assert!(extend_rust_control_from_memory(&target, input.clone(), 0).is_err());
        target.inject_failure(Some(crate::store::FailPoint::AfterManifest));
        assert!(extend_rust_control_from_memory(&target, input.clone(), before.version).is_err());
        assert_eq!(target.snapshot().unwrap(), before);
        target.inject_failure(None);
        let receipt =
            extend_rust_control_from_memory(&target, input.clone(), before.version).unwrap();
        assert_eq!((receipt.recalled, receipt.induced), (2, 1));
        assert_eq!(receipt.examined_cases, 1_179_648);
        assert_eq!(
            (receipt.publication.added, receipt.publication.idempotent),
            (1, 2)
        );
        let after = target.snapshot().unwrap();
        assert_eq!(after.version, before.version + 1);
        assert_eq!(after.entries.len(), 7);
        for (key, record) in before.entries {
            assert_eq!(after.entries.get(&key), Some(&record));
        }
        // Compare with the existing engine's independently reconstructed records.
        let (mut reference, _) =
            Engine::open_rust_control(&root.join("reference"), input.clone(), cfg).unwrap();
        reference.run(&cancel).unwrap();
        assert_eq!(
            reference
                .publish_certified_extension(&target, after.version)
                .unwrap()
                .idempotent,
            3
        );
        drop(target);
        let target = KnowledgeStore::open(root.join("shared")).unwrap();
        let replay = extend_rust_control_from_memory(&target, input, after.version).unwrap();
        assert_eq!((replay.recalled, replay.induced), (3, 0));
        assert_eq!(replay.examined_cases, 1_179_648);
        assert_eq!(
            (replay.publication.added, replay.publication.idempotent),
            (0, 3)
        );
        assert_eq!(target.snapshot().unwrap(), after);
        assert_eq!(target.audit().unwrap(), 7);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn shared_supervisor_recovers_committed_gap_without_reinduction() {
        use crate::supervisor::{
            CycleReport, CycleRunner, JobId, JobSpec, JobStatus, Mode, OpenGate, Supervisor,
            SupervisorConfig, Tick,
        };

        struct Interrupted<'a, 'b>(&'a mut SharedControlRunner<'b>);
        impl CycleRunner for Interrupted<'_, '_> {
            fn run(
                &mut self,
                id: JobId,
                spec: &JobSpec,
                mode: Mode,
                cancel: &CancellationToken,
            ) -> Result<CycleReport> {
                let report = self.0.run(id, spec, mode, cancel)?;
                assert!(report.detail.contains("induced=1"));
                Ok(report)
            }

            fn verify(&mut self, _: JobId, _: &JobSpec) -> Result<()> {
                panic!("simulated interruption after shared publication");
            }
        }

        let root =
            std::env::temp_dir().join(format!("sml-tutor-r7cd-supervisor-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let input = RustControlInput {
            composition: RustCompositionInput {
                r2_train: r2::fixture(),
                r2_provenance: Digest::of(b"supervisor-r2"),
                r3_train: r3::fixture(),
                r3_provenance: Digest::of(b"supervisor-r3"),
            },
            r6_train: r6::fixture(),
            r6_provenance: Digest::of(b"supervisor-r6"),
        };
        let cfg = EngineConfig {
            workers: 1,
            wave: 1,
            ..EngineConfig::default()
        };
        let cancel = CancellationToken::new();
        let store = KnowledgeStore::open(root.join("shared")).unwrap();
        let (mut math, _) =
            Engine::open(&root.join("math"), math_curriculum(4, 7, 2, 11), cfg).unwrap();
        math.run(&cancel).unwrap();
        math.publish_certified_cycle(&store).unwrap();
        let (mut prior, _) =
            Engine::open_rust_composition(&root.join("prior"), input.composition.clone(), cfg)
                .unwrap();
        prior.run(&cancel).unwrap();
        prior.publish_certified_cycle(&store).unwrap();
        let before = store.snapshot().unwrap();
        let plan = plan_rust_control_memory(&store, input.clone(), 1).unwrap();
        assert_eq!(plan.selected.len(), 1);
        assert_eq!(plan.gaps.len(), 1);
        assert_eq!(plan.gaps[0].kind, crate::gap::GapKind::Compose);
        assert_eq!(store.snapshot().unwrap(), before);
        let ledger = root.join("supervisor");
        let supervisor_cfg = SupervisorConfig::default();
        let id;
        {
            let mut runner = SharedControlRunner::new(&store, input.clone());
            let mut supervisor =
                Supervisor::open(&ledger, Mode::Simulation, supervisor_cfg, 0).unwrap();
            supervisor.start().unwrap();
            id = runner.submit_gap(&mut supervisor).unwrap().unwrap();
            assert!(runner.submit_gap(&mut supervisor).unwrap().is_none());
            let crash = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                supervisor.tick(&mut Interrupted(&mut runner), &mut OpenGate, &cancel, 0)
            }));
            assert!(crash.is_err());
            assert_eq!(supervisor.job(&id).unwrap().status, JobStatus::Running);
        }
        let after = store.snapshot().unwrap();
        assert_eq!(after.version, before.version + 1);
        assert_eq!(after.entries.len(), 7);
        for (key, record) in before.entries {
            assert_eq!(after.entries.get(&key), Some(&record));
        }
        drop(store);
        let store = KnowledgeStore::open(root.join("shared")).unwrap();
        let mut runner = SharedControlRunner::new(&store, input.clone());
        let mut supervisor =
            Supervisor::open(&ledger, Mode::Simulation, supervisor_cfg, 1).unwrap();
        assert_eq!(supervisor.interrupted_at_open, 1);
        supervisor.start().unwrap();
        assert_eq!(
            supervisor
                .tick(&mut runner, &mut OpenGate, &cancel, 1)
                .unwrap(),
            Tick::Succeeded(id)
        );
        let report = supervisor.job(&id).unwrap().report.as_ref().unwrap();
        assert_eq!((report.new_certified, report.reexamined), (1, 2));
        assert!(report.detail.contains("induced=0"));
        assert!(report.detail.contains("cases=1179648"));
        assert!(report.detail.contains("exact_replay=true"));
        assert!(runner.submit_gap(&mut supervisor).unwrap().is_none());
        assert_eq!(supervisor.pending(), 0);
        assert_eq!(supervisor.count_kind("rust-control-shared-v1"), 1);
        assert_eq!(store.snapshot().unwrap(), after);
        assert!(plan_rust_control_memory(&store, input, 1)
            .unwrap()
            .gaps
            .is_empty());
        drop(supervisor);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn r7c_repair_publication_is_atomic_and_append_only() {
        let root = std::env::temp_dir().join(format!("sml-tutor-r7c-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let input = RustControlInput {
            composition: RustCompositionInput {
                r2_train: r2::fixture(),
                r2_provenance: Digest::of(b"synthetic-r7c-r2"),
                r3_train: r3::fixture(),
                r3_provenance: Digest::of(b"synthetic-r7c-r3"),
            },
            r6_train: r6::fixture(),
            r6_provenance: Digest::of(b"synthetic-r7c-r6"),
        };
        let cfg = EngineConfig {
            workers: 1,
            wave: 1,
            ..EngineConfig::default()
        };
        let cancel = CancellationToken::new();
        let mut target = KnowledgeStore::open(root.join("shared")).unwrap();
        let (mut engine, _) =
            Engine::open_rust_control(&root.join("rust"), input.clone(), cfg).unwrap();
        engine.run(&cancel).unwrap();
        engine.publish_certified_cycle(&target).unwrap();
        let before = target.snapshot().unwrap();
        let parent = r2::induce(&input.composition.r2_train).unwrap();
        let child = r3::induce(&parent, &input.composition.r3_train).unwrap();
        let clean = r6::induce(&parent, &child, &input.r6_train).unwrap();
        let damaged = clean.replacen("a < b", "a == b", 1);
        assert_ne!(damaged, clean);
        let zero = r6::propose_repair(&parent, &child, &damaged, &input.r6_train, 0).unwrap();
        assert_eq!(
            publish_control_repair(&target, input.clone(), &damaged, 0, &zero).unwrap(),
            None
        );
        let proposal = r6::propose_repair(&parent, &child, &damaged, &input.r6_train, 8).unwrap();
        assert_eq!(proposal.candidate.as_deref(), Some(clean.as_str()));
        let mut forged = proposal.clone();
        forged.candidate = Some(damaged.clone());
        assert!(publish_control_repair(&target, input.clone(), &damaged, 8, &forged).is_err());
        assert_eq!(target.snapshot().unwrap(), before);
        target.inject_failure(Some(crate::store::FailPoint::AfterManifest));
        assert!(publish_control_repair(&target, input.clone(), &damaged, 8, &proposal).is_err());
        assert_eq!(target.snapshot().unwrap(), before);
        target.inject_failure(None);
        let outcome = publish_control_repair(&target, input.clone(), &damaged, 8, &proposal)
            .unwrap()
            .unwrap();
        assert_eq!(outcome.added, 1);
        let after = target.snapshot().unwrap();
        assert_eq!(after.version, before.version + 1);
        assert_eq!(after.entries.len(), before.entries.len() + 1);
        for (key, record) in before.entries {
            assert_eq!(after.entries.get(&key), Some(&record));
        }
        drop(target);
        let target = KnowledgeStore::open(root.join("shared")).unwrap();
        assert_eq!(target.snapshot().unwrap(), after);
        assert_eq!(target.audit().unwrap(), 4);
        let replay = publish_control_repair(&target, input, &damaged, 8, &proposal)
            .unwrap()
            .unwrap();
        assert_eq!(replay.idempotent, 1);
        assert_eq!(target.snapshot().unwrap(), after);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn r3_depends_on_consolidated_r2_and_shared_memory_retains_both() {
        let root = std::env::temp_dir().join(format!(
            "sml-tutor-composition-engine-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let input = RustCompositionInput {
            r2_train: r2::fixture(),
            r2_provenance: Digest::of(b"oracle-fixture-r2"),
            r3_train: r3::fixture(),
            r3_provenance: Digest::of(b"oracle-fixture-r3"),
        };
        let cfg = EngineConfig {
            workers: 1,
            wave: 1,
            max_attempts: 6,
            ..EngineConfig::default()
        };
        let target = KnowledgeStore::open(root.join("shared")).unwrap();
        let cancel = CancellationToken::new();
        let (mut math, _) =
            Engine::open(&root.join("math"), math_curriculum(4, 7, 2, 11), cfg).unwrap();
        math.run(&cancel).unwrap();
        math.publish_certified_cycle(&target).unwrap();
        let before = target.snapshot().unwrap();
        let (mut engine, _) =
            Engine::open_rust_composition(&root.join("rust"), input.clone(), cfg).unwrap();
        let summary = engine.run(&cancel).unwrap();
        assert_eq!(summary.states.get(&KnowledgeState::Consolidated), Some(&2));
        assert_eq!(engine.publish_certified_cycle(&target).unwrap().added, 2);
        assert_eq!(
            engine.publish_certified_cycle(&target).unwrap().idempotent,
            2
        );
        let after = target.snapshot().unwrap();
        assert_eq!(after.entries.len(), 6);
        for (key, record) in before.entries {
            assert_eq!(after.entries.get(&key), Some(&record));
        }
        assert_eq!(
            reexamine_rust_composition(&target, input.clone()).unwrap(),
            (458_752, 458_752)
        );
        let bad = RustCompositionInput {
            r2_train: input.r2_train.replacen("0|0|0|0", "0|0|0|1", 1),
            ..input
        };
        let (mut engine, _) = Engine::open_rust_composition(&root.join("bad"), bad, cfg).unwrap();
        let summary = engine.run(&cancel).unwrap();
        assert_eq!(summary.states.get(&KnowledgeState::Consolidated), None);
        assert!(engine.publish_certified_cycle(&target).is_err());
        assert_eq!(target.snapshot().unwrap(), after);
        let _ = std::fs::remove_dir_all(root);
    }
}

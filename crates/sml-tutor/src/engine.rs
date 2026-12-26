//! The continual-learning loop:
//! OBSERVE → IDENTIFY GAP → TEACH → LEARN → EXAMINE → VALIDATE → CONSOLIDATE →
//! REVISE → REPEAT.
//!
//! The original engine is wired to the native ANF induction learner
//! ([`crate::anf_lesson`]) because it has an exact, independent oracle. The
//! lesson domain tags (French, English, Mathematics, Rust) are used **only** to
//! exercise per-discipline lanes, fairness and telemetry with an identical
//! load; every lesson in [`anf_curriculum`] is a Mathematics/M2 Boolean-algebra
//! item and must not be reported as linguistic or Rust knowledge.
//!
//! Roles stay separate: the teacher proposes labelled rows, an independent
//! oracle filters them, the learner fits an ANF, the examiner
//! ([`crate::mastery::certify`]) applies the fixed 100 % rule, and the store
//! publishes transactionally. Learning runs in parallel; publication is a
//! single transaction per wave.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use crate::anf_lesson::{learn, monomials, partition, AnfTask, LearnOutcome, Partitions};
use crate::domain::{Domain, KnowledgeState, Lane};
use crate::executor::{run_parallel, CancellationToken, JobOutcome};
use crate::hash::{Canonical, Digest};
use crate::journal::{Journal, JournalError};
use crate::lesson::{ErrorStage, LessonId, LessonSpec, SourceRef};
use crate::mastery::{certify, check_partitions, Cohort, CohortResult, ExamReport};
use crate::registry::{LessonRegistry, RegistryError};
use crate::resources::{Lease, Machine, MachineRole, ResourceManager, Resources};
use crate::scheduler::{priority, AimdLimit, Scheduler, SubmitError};
use crate::store::{KnowledgeStore, StagedEntry, StoreError};
use crate::teacher::{
    admit_batch, LessonRequest, Oracle, Proposal, Residency, Teacher, TeacherKind, TeacherLedger,
    Verdict,
};
use crate::telemetry::Telemetry;

#[path = "g25_backend.rs"]
mod g25_backend;

#[path = "compose_backend.rs"]
mod compose_backend;
pub use crate::hypothesis::Hypothesis;
pub use compose_backend::{compose_learn, prerequisite_library, AnfFamily, AnfLearnerMode};

#[path = "linguistic_backend.rs"]
mod linguistic;
pub use linguistic::{linguistic_l1_identity, linguistic_l1_key, reexamine_l1, L1Input};

#[path = "rust_r1_backend.rs"]
mod rust_r1;
pub use rust_r1::{reexamine_r1, rust_r1_key, R1Input};

#[path = "rust_composition_backend.rs"]
mod rust_composition;
pub use rust_composition::curriculum as rust_curriculum;
pub use rust_composition::{
    admit_dynamic_control, extend_rust_control_from_memory, plan_dynamic_control,
    plan_rust_control_memory, publish_control_repair, recall_dynamic_control,
    reexamine_rust_composition, rust_composition_key, ControlExtension, DynamicControlRequest,
    RustCompositionInput, RustControlInput, SharedControlRunner,
};

/// Parameters of one ANF lesson. Everything is derived deterministically.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnfLessonParams {
    pub inputs: u8,
    pub degree: u8,
    pub seed: u64,
    /// TRAIN rows requested on the first attempt; doubled on each retry.
    pub base_train: usize,
    pub max_train: usize,
    pub dev: usize,
    pub test: usize,
    pub testtest: usize,
    /// Target family; `Dense` keeps the historical encoding and identity.
    pub family: AnfFamily,
}

impl AnfLessonParams {
    fn encode(&self) -> Vec<u8> {
        let mut c = Vec::new();
        c.extend_from_slice(b"SML_TUTOR_ANF_PARAMS_V1");
        c.push(self.inputs);
        c.push(self.degree);
        for v in [
            self.seed,
            self.base_train as u64,
            self.max_train as u64,
            self.dev as u64,
            self.test as u64,
            self.testtest as u64,
        ] {
            c.extend_from_slice(&v.to_le_bytes());
        }
        c.extend_from_slice(&self.family.encode());
        c
    }

    pub fn task(&self) -> AnfTask {
        compose_backend::family_task(self.family, self.inputs, self.degree, self.seed)
    }

    pub fn partitions(&self) -> Result<Partitions, EngineError> {
        partition(
            self.inputs,
            self.max_train,
            self.dev,
            self.test,
            self.testtest,
            self.seed ^ 0x5bd1_e995,
        )
        .map_err(|e| EngineError::Curriculum(e.to_string()))
    }

    pub fn unknowns(&self) -> usize {
        monomials(self.inputs, self.degree).len()
    }
}

pub struct AnfCurriculum {
    pub specs: Vec<LessonSpec>,
    pub params: BTreeMap<LessonId, AnfLessonParams>,
}

/// Knowledge key under which a lesson's checkpoint is published.
pub fn knowledge_key(lesson: &LessonId) -> Digest {
    let mut c = Canonical::new("SML_TUTOR_ANF_KNOWLEDGE_KEY_V1");
    c.digest(lesson);
    c.finish()
}

/// Builds an engine-qualification curriculum: `per_domain` lessons tagged with
/// each of the four domains (identical load), with intra-domain chains and
/// cross-domain prerequisite edges. Every 5th lesson starts deliberately
/// under-determined (TRAIN smaller than the number of unknowns) so that the
/// abstain → gap → re-teach loop is exercised.
pub fn anf_curriculum(per_domain: usize, inputs: u8, degree: u8, seed: u64) -> AnfCurriculum {
    let unknowns = monomials(inputs, degree).len();
    let space = 1usize << inputs;
    let held = (space / 8).max(1);
    let max_train = space.saturating_sub(3 * held);
    let mut specs = Vec::new();
    let mut params = BTreeMap::new();
    let mut last: BTreeMap<Domain, LessonId> = BTreeMap::new();
    let source = SourceRef {
        name: "sml-tutor-anf-generator".into(),
        version: "1".into(),
        license: "PolyForm-Noncommercial-1.0.0".into(),
        authors: "Memorithm".into(),
        sha256: Digest::of(b"sml_tutor::anf_lesson::random_task/splitmix64"),
    };
    for i in 0..per_domain {
        for domain in Domain::ALL {
            let p = AnfLessonParams {
                inputs,
                degree,
                seed: seed
                    .wrapping_mul(0x9e37_79b9_7f4a_7c15)
                    .wrapping_add((i as u64) << 8 | domain as u64),
                base_train: if i % 5 == 3 {
                    unknowns / 2
                } else {
                    (unknowns * 3 / 2).min(max_train)
                },
                max_train,
                dev: held,
                test: held,
                testtest: held,
                family: AnfFamily::Dense,
            };
            let mut prerequisites = Vec::new();
            if i % 4 != 0 {
                if let Some(prev) = last.get(&domain) {
                    prerequisites.push(*prev);
                }
            }
            if i % 8 == 5 && domain != Domain::Mathematics {
                if let Some(m) = last.get(&Domain::Mathematics) {
                    prerequisites.push(*m);
                }
            }
            prerequisites.dedup();
            let spec = LessonSpec {
                domain,
                level: "ENGINE-QUAL-M2-ANF".into(),
                skill: format!("anf-n{inputs}-d{degree}-{}-{i}", domain.name()),
                prerequisites,
                source: source.clone(),
                payload: Digest::of(&p.encode()),
                difficulty: (p.base_train * 1000 / unknowns.max(1)).min(1000) as u16,
                scientific_value: 100,
                expected_gain: 100,
                user_priority: 0,
            };
            let id = spec.id();
            last.insert(domain, id);
            params.insert(id, p);
            specs.push(spec);
        }
    }
    AnfCurriculum { specs, params }
}

/// Real mathematical curriculum, retaining the exact mathematical identities
/// and prerequisites from the existing ANF generator, without fake domain tags.
pub fn math_curriculum(lessons: usize, inputs: u8, degree: u8, seed: u64) -> AnfCurriculum {
    let mut curriculum = anf_curriculum(lessons, inputs, degree, seed);
    curriculum
        .specs
        .retain(|spec| spec.domain == Domain::Mathematics);
    let ids: BTreeSet<_> = curriculum.specs.iter().map(LessonSpec::id).collect();
    curriculum.params.retain(|id, _| ids.contains(id));
    curriculum
}

/// Compositional mathematics curriculum (CSL-1): one chained Mathematics
/// lesson per entry of `families`, each with its exact ANF as target and the
/// same `base_train`/`max_train` budget for every learner. Families whose ANF
/// has more monomials than `max_train` cannot be determined by the witness.
/// With `chain`, each lesson has the previous one as prerequisite (its
/// checkpoint is then re-examined and offered as a reusable library).
/// Families that need more distinct inputs than `inputs` are skipped.
pub fn compositional_curriculum(
    families: &[AnfFamily],
    inputs: u8,
    base_train: usize,
    max_train: usize,
    chain: bool,
    seed: u64,
) -> AnfCurriculum {
    let space = 1usize << inputs;
    let held = (space / 8).max(1);
    let max_train = max_train.min(space.saturating_sub(3 * held));
    let source = SourceRef {
        name: "sml-compose-task-generator".into(),
        version: "1".into(),
        license: "PolyForm-Noncommercial-1.0.0".into(),
        authors: "Memorithm".into(),
        sha256: Digest::of(b"sml_compose::tasks/splitmix64/mobius"),
    };
    let mut specs: Vec<LessonSpec> = Vec::new();
    let mut params = BTreeMap::new();
    for (i, &family) in families.iter().enumerate() {
        if !family.fits(inputs) {
            continue;
        }
        let lesson_seed = seed
            .wrapping_mul(0x9e37_79b9_7f4a_7c15)
            .wrapping_add(i as u64);
        let degree = family.anf(inputs, lesson_seed).map_or(1, |(d, _)| d.max(1));
        let p = AnfLessonParams {
            inputs,
            degree,
            seed: lesson_seed,
            base_train: base_train.min(max_train),
            max_train,
            dev: held,
            test: held,
            testtest: held,
            family,
        };
        let unknowns = monomials(inputs, degree).len();
        let spec = LessonSpec {
            domain: Domain::Mathematics,
            level: "CSL-1-COMPOSITION".into(),
            skill: format!("compose-n{inputs}-d{degree}-{family:?}-{i}"),
            prerequisites: specs
                .last()
                .filter(|_| chain)
                .map(LessonSpec::id)
                .into_iter()
                .collect(),
            source: source.clone(),
            payload: Digest::of(&p.encode()),
            difficulty: (unknowns * 1000 / max_train.max(1)).min(1000) as u16,
            scientific_value: 100,
            expected_gain: 100,
            user_priority: 0,
        };
        params.insert(spec.id(), p);
        specs.push(spec);
    }
    AnfCurriculum { specs, params }
}

/// Re-examine previously certified mathematical checkpoints from a cumulative
/// store against their original deterministic oracle over the complete input
/// space. No learner or teacher runs and no publication occurs.
pub fn reexamine_math(
    store: &KnowledgeStore,
    curriculum: &AnfCurriculum,
) -> Result<(usize, u64), EngineError> {
    reexamine_math_impl(store, curriculum, None).map(|(lessons, cases, _)| (lessons, cases))
}

/// Opt-in checkpoint re-examination through the single native packed ANF
/// execution contract. Historical default `reexamine_math` is unchanged.
pub fn reexamine_math_native(
    store: &KnowledgeStore,
    curriculum: &AnfCurriculum,
    policy: sml_core::anf_wide_sparse::WideAnfPruningPolicy,
    limits: crate::native_executor::NativeExamLimits,
) -> Result<(usize, u64, Vec<crate::native_executor::NativeExamReceipt>), EngineError> {
    reexamine_math_impl(store, curriculum, Some((policy, limits)))
}

fn reexamine_math_impl(
    store: &KnowledgeStore,
    curriculum: &AnfCurriculum,
    execution: Option<(
        sml_core::anf_wide_sparse::WideAnfPruningPolicy,
        crate::native_executor::NativeExamLimits,
    )>,
) -> Result<(usize, u64, Vec<crate::native_executor::NativeExamReceipt>), EngineError> {
    let invalid = |message: &str| EngineError::Curriculum(message.into());
    let mut receipts = Vec::new();
    if curriculum.specs.is_empty() || curriculum.specs.len() != curriculum.params.len() {
        return Err(invalid("invalid retention curriculum"));
    }
    let snapshot = store.snapshot()?;
    let mut seen = BTreeSet::new();
    let mut cases = 0u64;
    for spec in &curriculum.specs {
        let id = spec.id();
        if spec.domain != Domain::Mathematics || !seen.insert(id) {
            return Err(invalid("invalid retention lesson identity"));
        }
        let p = curriculum
            .params
            .get(&id)
            .ok_or_else(|| invalid("missing ANF parameters"))?;
        if spec.payload != Digest::of(&p.encode())
            || !(1..=crate::anf_lesson::MAX_INPUTS).contains(&p.inputs)
        {
            return Err(invalid("retention parameters differ from lesson"));
        }
        let key = knowledge_key(&id);
        let record = snapshot
            .entries
            .get(&key)
            .ok_or_else(|| invalid("missing retained lesson"))?;
        if record.lesson != id {
            return Err(invalid("retained lesson mismatch"));
        }
        let bytes = store
            .get(&key)?
            .ok_or_else(|| invalid("missing retained checkpoint"))?;
        let hypothesis = Hypothesis::decode(&bytes).map_err(|err| invalid(&err))?;
        let shape_ok = match &hypothesis {
            Hypothesis::Anf { inputs, degree, .. } => *inputs == p.inputs && *degree == p.degree,
            Hypothesis::Circuit { net, .. } => net.inputs() == p.inputs,
        };
        if !shape_ok {
            return Err(invalid("retained checkpoint shape mismatch"));
        }
        let rows: Vec<u32> = (0..1u32 << p.inputs).collect();
        let task = p.task();
        let (correct, total) = if let Some((policy, limits)) = execution {
            let receipt = crate::native_executor::exam(&hypothesis, &task, &rows, policy, limits)
                .map_err(|why| invalid(&why))?;
            let result = (receipt.correct, receipt.total);
            receipts.push(receipt);
            result
        } else {
            hypothesis.exam(&task, &rows)
        };
        if correct != total || total == 0 {
            return Err(invalid("mathematical retention failed"));
        }
        cases += total;
    }
    if store.snapshot()? != snapshot {
        return Err(invalid("store changed during retention exam"));
    }
    Ok((seen.len(), cases, receipts))
}

/// Deterministic teacher: labels TRAIN rows from the true function, but lies on
/// one row out of `lie_every` (0 = never). It is never trusted.
pub struct AnfTeacher {
    params: Arc<BTreeMap<LessonId, AnfLessonParams>>,
    lie_every: u64,
}

const ALL_DOMAINS: [Domain; 4] = Domain::ALL;

impl Teacher for AnfTeacher {
    fn name(&self) -> &str {
        "anf-generator-teacher"
    }
    fn kind(&self) -> TeacherKind {
        TeacherKind::MathSolver
    }
    fn residency(&self) -> Residency {
        Residency::Resident
    }
    fn domains(&self) -> &[Domain] {
        &ALL_DOMAINS
    }
    fn propose_batch(&self, requests: &[LessonRequest]) -> Vec<Proposal> {
        let mut out = Vec::new();
        for r in requests {
            let Some(p) = self.params.get(&r.lesson) else {
                continue;
            };
            let Ok(parts) = p.partitions() else {
                continue;
            };
            let task = p.task();
            let monos = monomials(p.inputs, p.degree);
            for &x in parts.train.iter().take(r.count as usize) {
                let mut bit = crate::anf_lesson::evaluate(&monos, &task.target, x);
                let item_key = Digest::of(&[r.lesson.0.as_slice(), &x.to_le_bytes()].concat());
                if self.lie_every > 0
                    && u64::from_le_bytes(item_key.0[..8].try_into().unwrap_or([0; 8]))
                        % self.lie_every
                        == 0
                {
                    bit = !bit;
                }
                out.push(Proposal {
                    lesson: r.lesson,
                    teacher: self.name().to_string(),
                    item_key,
                    payload: x.to_le_bytes().to_vec(),
                    claimed_answer: vec![u8::from(bit)],
                });
            }
        }
        out
    }
}

/// Independent exact oracle: re-evaluates the generator's function.
pub struct AnfOracle {
    params: Arc<BTreeMap<LessonId, AnfLessonParams>>,
}

impl Oracle for AnfOracle {
    fn name(&self) -> &str {
        "anf-exact-oracle"
    }
    fn verify(&self, proposal: &Proposal) -> Verdict {
        let Some(p) = self.params.get(&proposal.lesson) else {
            return Verdict::Reject("unknown lesson".into());
        };
        let Ok(bytes) = <[u8; 4]>::try_from(proposal.payload.as_slice()) else {
            return Verdict::Reject("malformed payload".into());
        };
        let x = u32::from_le_bytes(bytes);
        let task = p.task();
        let truth = crate::anf_lesson::evaluate(&monomials(p.inputs, p.degree), &task.target, x);
        match proposal.claimed_answer.as_slice() {
            [b] if (*b == 1) == truth => Verdict::Accept,
            [_] => Verdict::Reject("wrong label".into()),
            _ => Verdict::Reject("malformed answer".into()),
        }
    }
}

#[derive(Debug)]
pub enum EngineError {
    Registry(RegistryError),
    Journal(JournalError),
    Store(StoreError),
    Curriculum(String),
    ForeignJournal(LessonId),
}

impl core::fmt::Display for EngineError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            EngineError::Registry(e) => write!(f, "registry: {e}"),
            EngineError::Journal(e) => write!(f, "journal: {e}"),
            EngineError::Store(e) => write!(f, "store: {e}"),
            EngineError::Curriculum(e) => write!(f, "curriculum: {e}"),
            EngineError::ForeignJournal(l) => {
                write!(f, "journal mentions lesson {} not in curriculum", l.short())
            }
        }
    }
}

impl std::error::Error for EngineError {}

impl From<RegistryError> for EngineError {
    fn from(e: RegistryError) -> Self {
        EngineError::Registry(e)
    }
}
impl From<JournalError> for EngineError {
    fn from(e: JournalError) -> Self {
        EngineError::Journal(e)
    }
}
impl From<StoreError> for EngineError {
    fn from(e: StoreError) -> Self {
        EngineError::Store(e)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct EngineConfig {
    /// Worker threads for the learning phase (1 = sequential baseline).
    pub workers: usize,
    /// Lessons dispatched per wave (kept identical across worker counts so
    /// sequential and parallel runs do the same work and the same commits).
    pub wave: usize,
    pub max_attempts: u32,
    /// Teacher lies on one TRAIN row out of this many (0 = honest).
    pub teacher_lie_every: u64,
    /// Test hook: stop abruptly after this many waves, leaving in-flight
    /// lessons in the journal exactly as a crash would.
    pub crash_after_waves: Option<usize>,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            workers: 1,
            wave: 64,
            max_attempts: 6,
            teacher_lie_every: 0,
            crash_after_waves: None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct ResumeReport {
    pub replayed_records: u64,
    pub torn_tail: bool,
    pub interrupted_reset: usize,
    pub consolidated_missing_from_store: usize,
}

#[derive(Clone, Debug, Default)]
pub struct RunSummary {
    pub waves: usize,
    pub wall_nanos: u128,
    pub learn_phase_nanos: u128,
    pub stolen: u64,
    pub crashed: bool,
    pub store_version: u64,
    pub states: BTreeMap<KnowledgeState, usize>,
}

struct Job {
    lane: Lane,
    id: LessonId,
    attempt: u32,
    lease: Lease,
    prereqs: Vec<(LessonId, Digest, Vec<u8>)>,
}

struct AttemptOutput {
    report: ExamReport,
    checkpoint: Option<Vec<u8>>,
    verdicts: Vec<Verdict>,
    teach_nanos: u128,
    learn_nanos: u128,
    validate_nanos: u128,
    abstained: bool,
    detail: String,
}

// Only built-in, reviewed backends may produce an engine attempt. Teachers
// cannot install their own examiner or submit an ExamReport to the engine.
trait EngineBackend: Send + Sync {
    fn key(&self, id: &LessonId) -> Digest;
    fn teacher_name(&self, id: &LessonId) -> &str;
    fn model_version(&self, id: &LessonId) -> &str;
    fn actual_model_version(&self, id: &LessonId, _out: &AttemptOutput) -> &str {
        self.model_version(id)
    }
    fn external_retention(&self, _id: &LessonId) -> Vec<Digest> {
        Vec::new()
    }
    fn attempt(&self, job: &Job) -> AttemptOutput;
}

struct AnfBackend {
    params: Arc<BTreeMap<LessonId, AnfLessonParams>>,
    teacher: AnfTeacher,
    oracle: AnfOracle,
    learner: AnfLearnerMode,
}

impl EngineBackend for AnfBackend {
    fn key(&self, id: &LessonId) -> Digest {
        knowledge_key(id)
    }

    fn teacher_name(&self, _id: &LessonId) -> &str {
        self.teacher.name()
    }

    fn model_version(&self, _id: &LessonId) -> &str {
        self.learner.model_version()
    }

    fn actual_model_version(&self, id: &LessonId, out: &AttemptOutput) -> &str {
        if out.checkpoint.is_none() {
            return self.model_version(id);
        }
        match out.detail.as_str() {
            "" => "sml-tutor-anf-gf2-v1",
            "learner: witness-transfer" => "sml-tutor-anf-compose-v2-witness-transfer",
            "learner: witness-transfer-native" => {
                "sml-tutor-anf-compose-v3-witness-transfer-native"
            }
            "learner: compose" => "sml-tutor-anf-compose-v2-compose",
            "learner: sparse-anf" => "sml-tutor-anf-compose-v2-sparse-anf",
            _ => self.model_version(id),
        }
    }

    fn attempt(&self, job: &Job) -> AttemptOutput {
        attempt_lesson(&self.params, &self.teacher, &self.oracle, self.learner, job)
    }
}

/// Dispatch the two reviewed backend types without relabeling ANF as language.
struct MixedBackend {
    anf: AnfBackend,
    l1: linguistic::L1Backend,
    language_ids: BTreeSet<LessonId>,
    rust: Option<(LessonId, rust_r1::R1Backend)>,
}

impl MixedBackend {
    fn select(&self, id: &LessonId) -> &dyn EngineBackend {
        if let Some((rust_id, backend)) = &self.rust {
            if id == rust_id {
                return backend;
            }
        }
        if self.language_ids.contains(id) {
            &self.l1
        } else {
            &self.anf
        }
    }
}

impl EngineBackend for MixedBackend {
    fn key(&self, id: &LessonId) -> Digest {
        self.select(id).key(id)
    }

    fn teacher_name(&self, id: &LessonId) -> &str {
        self.select(id).teacher_name(id)
    }

    fn model_version(&self, id: &LessonId) -> &str {
        self.select(id).model_version(id)
    }

    fn actual_model_version(&self, id: &LessonId, out: &AttemptOutput) -> &str {
        self.select(id).actual_model_version(id, out)
    }

    fn external_retention(&self, id: &LessonId) -> Vec<Digest> {
        self.select(id).external_retention(id)
    }

    fn attempt(&self, job: &Job) -> AttemptOutput {
        self.select(&job.id).attempt(job)
    }
}

pub struct Engine {
    registry: LessonRegistry,
    scheduler: Scheduler,
    store: KnowledgeStore,
    journal: Journal,
    resources: ResourceManager,
    backend: Box<dyn EngineBackend>,
    pub ledger: TeacherLedger,
    pub telemetry: Telemetry,
    cfg: EngineConfig,
    root: PathBuf,
}

fn journal_transition(
    registry: &mut LessonRegistry,
    journal: &mut Journal,
    id: &LessonId,
    to: KnowledgeState,
) -> Result<(), EngineError> {
    let from = registry.transition(id, to)?;
    journal.append(id, from, to)?;
    Ok(())
}

impl Engine {
    /// Opens (or resumes) an engine rooted at `root`.
    pub fn open(
        root: &Path,
        curriculum: AnfCurriculum,
        cfg: EngineConfig,
    ) -> Result<(Self, ResumeReport), EngineError> {
        Self::open_with_learner(root, curriculum, cfg, AnfLearnerMode::default())
    }

    /// Same as [`Engine::open`] with an explicit ANF learner. `Witness` is the
    /// historical engine; `Compose` adds the compositional fallback (CSL-1).
    pub fn open_with_learner(
        root: &Path,
        curriculum: AnfCurriculum,
        cfg: EngineConfig,
        learner: AnfLearnerMode,
    ) -> Result<(Self, ResumeReport), EngineError> {
        if curriculum.params.values().any(|p| !p.family.fits(p.inputs)) {
            return Err(EngineError::Curriculum(
                "ANF family needs more inputs than the lesson declares".into(),
            ));
        }
        let params = Arc::new(curriculum.params);
        let backend = AnfBackend {
            teacher: AnfTeacher {
                params: Arc::clone(&params),
                lie_every: cfg.teacher_lie_every,
            },
            oracle: AnfOracle {
                params: Arc::clone(&params),
            },
            params,
            learner,
        };
        Self::open_with(root, curriculum.specs, Box::new(backend), cfg)
    }

    /// Software-only G25 fixture, not a production training entry point.
    /// The caller must independently obtain physical resource admission.
    pub fn open_g25_synthetic(
        root: &Path,
        unit: u32,
        cfg: EngineConfig,
    ) -> Result<(Self, ResumeReport), EngineError> {
        if cfg.workers != 1 || cfg.wave != 1 || cfg.max_attempts != 1 || cfg.teacher_lie_every > 1 {
            return Err(EngineError::Curriculum(
                "invalid G25 software bounds".into(),
            ));
        }
        let (spec, backend) = g25_backend::G25Backend::new(unit, cfg.teacher_lie_every == 1)
            .map_err(EngineError::Curriculum)?;
        Self::open_with(root, vec![spec], Box::new(backend), cfg)
    }

    /// One real Rust R1 bank, learned from independently admitted TRAIN labels.
    /// No arbitrary source is accepted; the compiler only receives closed grammar.
    pub fn open_rust_r1(
        root: &Path,
        input: R1Input,
        cfg: EngineConfig,
    ) -> Result<(Self, ResumeReport), EngineError> {
        if cfg.workers != 1 || cfg.wave != 1 || cfg.teacher_lie_every != 0 {
            return Err(EngineError::Curriculum("invalid R1 resource bounds".into()));
        }
        let (spec, backend) = rust_r1::R1Backend::new(input).map_err(EngineError::Curriculum)?;
        Self::open_with(root, vec![spec], Box::new(backend), cfg)
    }

    /// R2 then R3, through the real prerequisite graph. R3 receives R2
    /// checkpoint bytes from the engine store, never a fabricated parent.
    pub fn open_rust_composition(
        root: &Path,
        input: RustCompositionInput,
        cfg: EngineConfig,
    ) -> Result<(Self, ResumeReport), EngineError> {
        if cfg.workers != 1 || cfg.wave != 1 || cfg.teacher_lie_every != 0 {
            return Err(EngineError::Curriculum(
                "invalid Rust composition resource bounds".into(),
            ));
        }
        let (specs, backend) =
            rust_composition::CompositionBackend::new(input).map_err(EngineError::Curriculum)?;
        Self::open_with(root, specs, Box::new(backend), cfg)
    }

    /// R2/R3/R6a through the existing certified prerequisite graph.
    pub fn open_rust_control(
        root: &Path,
        input: RustControlInput,
        cfg: EngineConfig,
    ) -> Result<(Self, ResumeReport), EngineError> {
        if cfg.workers != 1 || cfg.wave != 1 || cfg.teacher_lie_every != 0 {
            return Err(EngineError::Curriculum(
                "invalid Rust control resource bounds".into(),
            ));
        }
        let (specs, backend) = rust_composition::CompositionBackend::with_control(input)
            .map_err(EngineError::Curriculum)?;
        Self::open_with(root, specs, Box::new(backend), cfg)
    }

    /// Controlled re-admission of the two L1 linguistic banks through the
    /// same scheduler, examiner, journal and store as ANF. The executable must
    /// be the trusted native L1 learner built by the caller's control plane.
    /// This does not start a GPU teacher or claim new language capabilities.
    pub fn open_bilingual_l1(
        root: &Path,
        native_learner: &Path,
        inputs: [L1Input; 2],
        cfg: EngineConfig,
    ) -> Result<(Self, ResumeReport), EngineError> {
        if !(1..=2).contains(&cfg.workers)
            || !(1..=2).contains(&cfg.wave)
            || cfg.teacher_lie_every != 0
        {
            return Err(EngineError::Curriculum("invalid L1 resource bounds".into()));
        }
        let (specs, backend) =
            linguistic::L1Backend::new(native_learner, inputs).map_err(EngineError::Curriculum)?;
        Self::open_with(root, specs, Box::new(backend), cfg)
    }

    /// A finite, genuinely mixed curriculum: two native language L1 lessons
    /// and six mathematical ANF lessons. The mathematical specs and keys
    /// are unchanged; fake language/Rust ANF lane tags are excluded.
    /// No cross-backend dependency is admitted in this first bridge.
    pub fn open_mixed_l1_anf(
        root: &Path,
        native_learner: &Path,
        inputs: [L1Input; 2],
        cfg: EngineConfig,
    ) -> Result<(Self, ResumeReport), EngineError> {
        Self::open_mixed_math(
            root,
            native_learner,
            inputs,
            math_curriculum(6, 7, 2, 11),
            cfg,
        )
    }

    /// Bootstrap the two frozen L1 banks and a bounded real math curriculum.
    pub fn open_mixed_math(
        root: &Path,
        native_learner: &Path,
        inputs: [L1Input; 2],
        curriculum: AnfCurriculum,
        cfg: EngineConfig,
    ) -> Result<(Self, ResumeReport), EngineError> {
        Self::open_four_domains(root, native_learner, inputs, curriculum, None, cfg)
    }

    /// The initial cycle may admit a bounded R1 bank alongside both L1 banks
    /// and new mathematical functions in one engine and atomic publication.
    pub fn open_four_domains(
        root: &Path,
        native_learner: &Path,
        inputs: [L1Input; 2],
        curriculum: AnfCurriculum,
        r1: Option<R1Input>,
        cfg: EngineConfig,
    ) -> Result<(Self, ResumeReport), EngineError> {
        Self::open_four_domains_with_learner(
            root,
            native_learner,
            inputs,
            curriculum,
            r1,
            cfg,
            AnfLearnerMode::default(),
        )
    }

    /// Explicit rollback/ablation of the mathematical learner in a mixed engine.
    pub fn open_four_domains_with_learner(
        root: &Path,
        native_learner: &Path,
        inputs: [L1Input; 2],
        curriculum: AnfCurriculum,
        r1: Option<R1Input>,
        cfg: EngineConfig,
        learner: AnfLearnerMode,
    ) -> Result<(Self, ResumeReport), EngineError> {
        if !(1..=2).contains(&cfg.workers)
            || !(1..=2).contains(&cfg.wave)
            || cfg.teacher_lie_every != 0
            || cfg.max_attempts < 6
        {
            return Err(EngineError::Curriculum(
                "invalid mixed resource bounds".into(),
            ));
        }
        let (mut specs, l1) =
            linguistic::L1Backend::new(native_learner, inputs).map_err(EngineError::Curriculum)?;
        let language_ids: BTreeSet<_> = specs.iter().map(LessonSpec::id).collect();
        let math = curriculum.specs;
        let math_ids: BTreeSet<_> = math.iter().map(LessonSpec::id).collect();
        if math.is_empty()
            || math.len() > 64
            || math.len() != math_ids.len()
            || math.len() != curriculum.params.len()
            || math.iter().any(|s| {
                s.domain != Domain::Mathematics
                    || !curriculum.params.get(&s.id()).is_some_and(|p| {
                        s.payload == Digest::of(&p.encode())
                            && p.family.fits(p.inputs)
                            && (4..=10).contains(&p.inputs)
                            && (1..=3).contains(&p.degree)
                    })
            })
            || math
                .iter()
                .any(|s| s.prerequisites.iter().any(|p| !math_ids.contains(p)))
            || !language_ids.is_disjoint(&math_ids)
        {
            return Err(EngineError::Curriculum("invalid mixed dependencies".into()));
        }
        let params = Arc::new(
            curriculum
                .params
                .into_iter()
                .filter(|(id, _)| math_ids.contains(id))
                .collect(),
        );
        let anf = AnfBackend {
            teacher: AnfTeacher {
                params: Arc::clone(&params),
                lie_every: 0,
            },
            oracle: AnfOracle {
                params: Arc::clone(&params),
            },
            params,
            learner,
        };
        specs.extend(math);
        let rust = match r1 {
            Some(input) => {
                let (spec, backend) =
                    rust_r1::R1Backend::new(input).map_err(EngineError::Curriculum)?;
                let id = spec.id();
                if specs.iter().any(|s| s.id() == id) {
                    return Err(EngineError::Curriculum("duplicate R1 lesson".into()));
                }
                specs.push(spec);
                Some((id, backend))
            }
            None => None,
        };
        Self::open_with(
            root,
            specs,
            Box::new(MixedBackend {
                anf,
                l1,
                language_ids,
                rust,
            }),
            cfg,
        )
    }

    fn open_with(
        root: &Path,
        specs: Vec<LessonSpec>,
        backend: Box<dyn EngineBackend>,
        cfg: EngineConfig,
    ) -> Result<(Self, ResumeReport), EngineError> {
        std::fs::create_dir_all(root).map_err(|e| EngineError::Store(StoreError::Io(e)))?;
        let store = KnowledgeStore::open(root.join("store"))?;
        let (mut journal, replay) = Journal::open(&root.join("journal.log"))?;
        let mut registry = LessonRegistry::new();
        for spec in specs {
            registry.register(spec)?;
        }
        for id in replay.states.keys() {
            if registry.get(id).is_none() {
                return Err(EngineError::ForeignJournal(*id));
            }
        }
        let mut report = ResumeReport {
            replayed_records: replay.records,
            torn_tail: replay.torn_tail,
            ..ResumeReport::default()
        };
        let ids: Vec<LessonId> = registry.iter().map(|l| l.id).collect();
        let snapshot = store.snapshot()?;
        for id in ids {
            match replay.states.get(&id) {
                None => journal
                    .append(&id, KnowledgeState::Unknown, KnowledgeState::Identified)
                    .map(|_| ())?,
                Some(s) => registry.restore_state(&id, *s)?,
            }
            // Work lost in a crash is redone; acquisition is idempotent and
            // republication of an identical entry is a no-op.
            let state = registry.state(&id).unwrap_or(KnowledgeState::Unknown);
            let path: &[KnowledgeState] = match state {
                KnowledgeState::Acquiring | KnowledgeState::Validating => {
                    &[KnowledgeState::Identified]
                }
                KnowledgeState::Learned => {
                    &[KnowledgeState::Validating, KnowledgeState::Identified]
                }
                KnowledgeState::Certified => &[KnowledgeState::Identified],
                _ => &[],
            };
            if !path.is_empty() {
                report.interrupted_reset += 1;
            }
            for to in path {
                journal_transition(&mut registry, &mut journal, &id, *to)?;
            }
            if state == KnowledgeState::Consolidated
                && !snapshot.entries.contains_key(&backend.key(&id))
            {
                report.consolidated_missing_from_store += 1;
                journal_transition(
                    &mut registry,
                    &mut journal,
                    &id,
                    KnowledgeState::NeedsRevision,
                )?;
            }
        }
        journal.sync()?;
        let wave = cfg.wave.max(1);
        let resources = ResourceManager::new(vec![Machine {
            name: "local".into(),
            role: MachineRole::AiCompute,
            capacity: Resources {
                cpu_milli: 1000 * wave as u64,
                gpu_slots: 0,
                ram_mib: 64 * wave as u64,
                vram_mib: 0,
                storage_mib: 1024,
            },
            measured: true,
            online: true,
        }])
        .map_err(|e| EngineError::Curriculum(e.to_string()))?;
        Ok((
            Self {
                registry,
                scheduler: Scheduler::new(AimdLimit::new(wave, wave, wave)),
                store,
                journal,
                resources,
                backend,
                ledger: TeacherLedger::default(),
                telemetry: Telemetry::new(),
                cfg,
                root: root.to_path_buf(),
            },
            report,
        ))
    }

    pub fn registry(&self) -> &LessonRegistry {
        &self.registry
    }

    pub fn store(&self) -> &KnowledgeStore {
        &self.store
    }

    /// Inspect admitted lessons and persistent prerequisites without mutating either.
    pub fn plan_gaps(&self, budget: usize) -> Result<crate::gap::GapPlan, EngineError> {
        crate::gap::plan(
            &self.registry,
            &self.store,
            |id| self.backend.key(id),
            budget,
        )
        .map_err(EngineError::Curriculum)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Publish one fully examined cycle into a separate cumulative store.
    /// No trust is placed in a certificate digest read from disk: the live
    /// engine reports must reconstruct exactly the records already certified
    /// and stored by this engine. A reopened engine without reports cannot
    /// use this path; the cycle must be independently re-examined first.
    pub fn publish_certified_cycle(
        &self,
        target: &KnowledgeStore,
    ) -> Result<crate::store::CommitOutcome, EngineError> {
        Ok(target.commit_exact_cycle(self.certified_entries()?)?)
    }

    /// Extend a shared store without replacing existing certified records.
    /// Unlike exact cycle publication, matching prior lessons may overlap.
    /// The caller pins the target version from its planning snapshot.
    pub fn publish_certified_extension(
        &self,
        target: &KnowledgeStore,
        base_version: u64,
    ) -> Result<crate::store::CommitOutcome, EngineError> {
        let before = target.snapshot()?;
        if before.version != base_version {
            return Err(StoreError::Conflict {
                base: base_version,
                current: before.version,
            }
            .into());
        }
        if target.audit()? != before.entries.len() || target.snapshot()? != before {
            return Err(EngineError::Curriculum(
                "extension target changed during audit".into(),
            ));
        }
        Ok(target.commit_certified_extension(base_version, self.certified_entries()?)?)
    }

    fn certified_entries(&self) -> Result<Vec<StagedEntry>, EngineError> {
        let source = self.store.snapshot()?;
        let invalid = |message: &str| EngineError::Curriculum(message.into());
        if source.entries.is_empty() || self.store.audit()? != source.entries.len() {
            return Err(invalid("empty or incomplete cycle store"));
        }
        let mut entries = Vec::new();
        for lesson in self.registry.iter() {
            if lesson.state != KnowledgeState::Consolidated {
                return Err(invalid("cycle has unconsolidated lessons"));
            }
            let report = lesson
                .exams
                .last()
                .ok_or_else(|| invalid("missing live exam"))?;
            for cohort in [Cohort::Dev, Cohort::TestTest] {
                if !report.cohorts.iter().any(|r| r.cohort == cohort) {
                    return Err(invalid("missing independent exam cohort"));
                }
            }
            let mut retained: Vec<_> = self
                .registry
                .graph()
                .prerequisites(&lesson.id)
                .map(|p| self.backend.key(p))
                .collect();
            retained.extend(self.backend.external_retention(&lesson.id));
            retained.sort();
            retained.dedup();
            let certificate =
                certify(lesson.id, report, &retained).map_err(|err| invalid(&err.to_string()))?;
            let key = self.backend.key(&lesson.id);
            let payload = self
                .store
                .get(&key)?
                .ok_or_else(|| invalid("missing cycle checkpoint"))?;
            let entry = StagedEntry::new(&certificate, key, payload);
            if source.entries.get(&key) != Some(entry.record()) {
                return Err(invalid("cycle certificate or object mismatch"));
            }
            entries.push(entry);
        }
        if entries.len() != source.entries.len() || self.store.snapshot()? != source {
            return Err(invalid("unexpected cycle entries or concurrent mutation"));
        }
        Ok(entries)
    }

    fn enqueue_ready(&mut self) -> Result<(), EngineError> {
        // Replan every wave from the current audited knowledge snapshot.
        // Do not retain queued decisions across a publication boundary.
        self.scheduler.cancel_queued();
        let plan = self.plan_gaps(self.registry.len())?;
        for id in plan.selected {
            let Some(l) = self.registry.get(&id) else {
                continue;
            };
            let lane = if l.state == KnowledgeState::NeedsRevision {
                Lane::Revision
            } else {
                l.spec.domain.acquisition_lane()
            };
            match self.scheduler.submit(lane, id, priority(l)) {
                Ok(()) | Err(SubmitError::Duplicate) | Err(SubmitError::Backpressure(_)) => {}
            }
        }
        Ok(())
    }

    fn prereq_checkpoints(
        &self,
        id: &LessonId,
    ) -> Result<Vec<(LessonId, Digest, Vec<u8>)>, EngineError> {
        let mut out = Vec::new();
        for p in self.registry.graph().prerequisites(id) {
            let key = self.backend.key(p);
            let bytes = self.store.get(&key)?.ok_or_else(|| {
                EngineError::Curriculum(format!("prerequisite {} not in store", p.short()))
            })?;
            out.push((*p, key, bytes));
        }
        Ok(out)
    }

    /// Runs waves until no lesson is dispatchable (or the crash hook fires).
    pub fn run(&mut self, cancel: &CancellationToken) -> Result<RunSummary, EngineError> {
        let started = Instant::now();
        let mut summary = RunSummary::default();
        loop {
            if cancel.is_cancelled() {
                self.scheduler.cancel_queued();
                break;
            }
            self.enqueue_ready()?;
            let wave = self.scheduler.next_wave();
            if wave.is_empty() {
                break;
            }
            let mut jobs = Vec::with_capacity(wave.len());
            for (lane, id) in wave {
                let lease = match self.resources.acquire(Resources {
                    cpu_milli: 1000,
                    ram_mib: 64,
                    ..Resources::default()
                }) {
                    Ok(l) => l,
                    Err(_) => {
                        self.scheduler.complete(lane, &id, true);
                        continue;
                    }
                };
                // Prerequisites are re-examined against the published store.
                let prereqs = self.prereq_checkpoints(&id)?;
                journal_transition(
                    &mut self.registry,
                    &mut self.journal,
                    &id,
                    KnowledgeState::Acquiring,
                )?;
                let attempt = match self.registry.get_mut(&id) {
                    Some(l) => {
                        l.attempts += 1;
                        l.attempts
                    }
                    None => 1,
                };
                jobs.push(Job {
                    lane,
                    id,
                    attempt,
                    lease,
                    prereqs,
                });
            }
            self.journal.sync()?;
            let keys: Vec<(Lane, LessonId, Lease, u32)> = jobs
                .iter()
                .map(|j| (j.lane, j.id, j.lease.clone(), j.attempt))
                .collect();
            let backend = &self.backend;
            let learn_start = Instant::now();
            let (outcomes, stats) =
                run_parallel(jobs, self.cfg.workers, cancel, |job| backend.attempt(&job));
            summary.learn_phase_nanos += learn_start.elapsed().as_nanos();
            summary.stolen += stats.stolen;
            summary.waves += 1;
            if self.cfg.crash_after_waves == Some(summary.waves) {
                summary.crashed = true;
                break;
            }
            let mut staged = Vec::new();
            for ((lane, id, lease, attempt), outcome) in keys.into_iter().zip(outcomes) {
                let _ = self.resources.release(&lease);
                let domain = self
                    .registry
                    .get(&id)
                    .map(|l| l.spec.domain)
                    .unwrap_or(Domain::Mathematics);
                let mut overload = false;
                match outcome {
                    JobOutcome::Completed(out) => {
                        if let Some(e) = self.process_attempt(&id, domain, attempt, out)? {
                            staged.push(e);
                        }
                    }
                    JobOutcome::Panicked(msg) => {
                        overload = true;
                        self.registry.record_error(
                            &id,
                            ErrorStage::Learner,
                            format!("panic: {msg}"),
                        )?;
                        self.retry_or_block(&id, KnowledgeState::Identified)?;
                    }
                    JobOutcome::Cancelled => {
                        journal_transition(
                            &mut self.registry,
                            &mut self.journal,
                            &id,
                            KnowledgeState::Identified,
                        )?;
                    }
                }
                self.scheduler.complete(lane, &id, overload);
            }
            self.consolidate(staged)?;
            self.journal.sync()?;
        }
        summary.wall_nanos = started.elapsed().as_nanos();
        summary.store_version = self.store.version()?;
        let mut states = BTreeMap::new();
        for l in self.registry.iter() {
            *states.entry(l.state).or_insert(0) += 1;
        }
        summary.states = states;
        Ok(summary)
    }

    fn retry_or_block(&mut self, id: &LessonId, via: KnowledgeState) -> Result<(), EngineError> {
        if self.registry.state(id) != Some(via) {
            journal_transition(&mut self.registry, &mut self.journal, id, via)?;
        }
        let attempts = self.registry.get(id).map_or(0, |l| l.attempts);
        if attempts >= self.cfg.max_attempts {
            journal_transition(
                &mut self.registry,
                &mut self.journal,
                id,
                KnowledgeState::Blocked,
            )?;
        }
        Ok(())
    }

    fn process_attempt(
        &mut self,
        id: &LessonId,
        domain: Domain,
        attempt: u32,
        out: AttemptOutput,
    ) -> Result<Option<(LessonId, StagedEntry)>, EngineError> {
        for v in &out.verdicts {
            self.ledger.record(
                self.backend.teacher_name(id),
                v,
                out.teach_nanos / out.verdicts.len().max(1) as u128,
            );
        }
        let rejected = out
            .verdicts
            .iter()
            .filter(|v| matches!(v, Verdict::Reject(_)))
            .count() as u64;
        {
            let c = self.telemetry.domain_mut(domain);
            c.processed += 1;
            c.attempts += 1;
            c.teacher_proposals += out.verdicts.len() as u64;
            c.teacher_rejections += rejected;
            c.learn_nanos += out.learn_nanos;
            c.validate_nanos += out.validate_nanos;
        }
        {
            let m = self.telemetry.machine_mut("local");
            m.processed += 1;
            m.learn_nanos += out.learn_nanos;
        }
        if rejected > 0 {
            self.registry.record_error(
                id,
                ErrorStage::Teacher,
                format!("{rejected} teacher labels rejected by independent oracle"),
            )?;
        }
        if let Some(l) = self.registry.get_mut(id) {
            l.measured_cost_nanos = out.learn_nanos + out.validate_nanos;
            l.teacher = Some(self.backend.teacher_name(id).to_string());
            l.test_corpus = Some(out.report.corpus.digest());
            l.train_digest = Some(out.report.corpus.train);
            l.model_version = Some(self.backend.actual_model_version(id, &out).to_string());
            l.exams.push(out.report.clone());
        }
        let Some(checkpoint) = out.checkpoint else {
            // Learner abstained or found inconsistent data: a gap to re-teach.
            let c = self.telemetry.domain_mut(domain);
            c.abstentions += u64::from(out.abstained);
            c.exam_failures += 1;
            // A gap is counted once per lesson; later failures are retries.
            if attempt == 1 {
                c.gaps_detected += 1;
            }
            self.registry
                .record_error(id, ErrorStage::Learner, out.detail)?;
            self.retry_or_block(id, KnowledgeState::Identified)?;
            return Ok(None);
        };
        journal_transition(
            &mut self.registry,
            &mut self.journal,
            id,
            KnowledgeState::Learned,
        )?;
        self.telemetry.domain_mut(domain).learned += 1;
        journal_transition(
            &mut self.registry,
            &mut self.journal,
            id,
            KnowledgeState::Validating,
        )?;
        let mut retained: Vec<Digest> = self
            .registry
            .graph()
            .prerequisites(id)
            .map(|p| self.backend.key(p))
            .collect();
        retained.extend(self.backend.external_retention(id));
        retained.sort();
        retained.dedup();
        match certify(*id, &out.report, &retained) {
            Ok(cert) => {
                journal_transition(
                    &mut self.registry,
                    &mut self.journal,
                    id,
                    KnowledgeState::Certified,
                )?;
                let c = self.telemetry.domain_mut(domain);
                c.certified += 1;
                if attempt > 1 {
                    c.gaps_resolved += 1;
                }
                Ok(Some((
                    *id,
                    StagedEntry::new(&cert, self.backend.key(id), checkpoint),
                )))
            }
            Err(e) => {
                let c = self.telemetry.domain_mut(domain);
                c.exam_failures += 1;
                if attempt == 1 {
                    c.gaps_detected += 1;
                }
                self.registry
                    .record_error(id, ErrorStage::Exam, e.to_string())?;
                self.retry_or_block(id, KnowledgeState::Identified)?;
                Ok(None)
            }
        }
    }

    fn consolidate(&mut self, staged: Vec<(LessonId, StagedEntry)>) -> Result<(), EngineError> {
        if staged.is_empty() {
            return Ok(());
        }
        let start = Instant::now();
        let entries: Vec<StagedEntry> = staged.iter().map(|(_, e)| e.clone()).collect();
        let ok: BTreeSet<LessonId> = match self.store.commit_rebasing(entries, 10_000) {
            Ok(_) => staged.iter().map(|(id, _)| *id).collect(),
            Err(StoreError::Contradiction { .. }) => {
                // Isolate the contradictory entries; publish the rest.
                let mut ok = BTreeSet::new();
                for (id, e) in &staged {
                    match self.store.commit_rebasing(vec![e.clone()], 10_000) {
                        Ok(_) => {
                            ok.insert(*id);
                        }
                        Err(StoreError::Contradiction { .. }) => {
                            journal_transition(
                                &mut self.registry,
                                &mut self.journal,
                                id,
                                KnowledgeState::Contradictory,
                            )?;
                            if let Some(d) = self.registry.get(id).map(|l| l.spec.domain) {
                                self.telemetry.domain_mut(d).contradictions += 1;
                            }
                        }
                        Err(other) => return Err(other.into()),
                    }
                }
                ok
            }
            Err(other) => return Err(other.into()),
        };
        let nanos = start.elapsed().as_nanos();
        let per = nanos / ok.len().max(1) as u128;
        for id in ok {
            journal_transition(
                &mut self.registry,
                &mut self.journal,
                &id,
                KnowledgeState::Consolidated,
            )?;
            if let Some(d) = self.registry.get(&id).map(|l| l.spec.domain) {
                let c = self.telemetry.domain_mut(d);
                c.consolidated += 1;
                c.consolidate_nanos += per;
            }
        }
        Ok(())
    }
}

/// What the LEARN step produced.
enum Learned {
    Hypothesis(Hypothesis),
    /// The witness outcome when no hypothesis was produced.
    Witness(LearnOutcome),
}

fn cohort(cohort: Cohort, correct: u64, total: u64) -> CohortResult {
    CohortResult {
        cohort,
        correct,
        abstained: 0,
        total,
    }
}

fn case_digests(lesson: &LessonId, xs: &[u32]) -> Vec<Digest> {
    xs.iter()
        .map(|x| Digest::of(&[lesson.0.as_slice(), &x.to_le_bytes()].concat()))
        .collect()
}

/// One isolated attempt: TEACH → (independent oracle) → LEARN → EXAMINE.
/// Pure with respect to engine state, so attempts run in parallel safely.
fn attempt_lesson(
    params: &BTreeMap<LessonId, AnfLessonParams>,
    teacher: &AnfTeacher,
    oracle: &AnfOracle,
    learner: AnfLearnerMode,
    job: &Job,
) -> AttemptOutput {
    let id = job.id;
    let fail = |detail: String| AttemptOutput {
        report: ExamReport {
            lesson: id,
            corpus: check_partitions(&[], &[], &[], &[]).unwrap_or(
                crate::mastery::CorpusIdentity {
                    train: Digest::ZERO,
                    dev: Digest::ZERO,
                    test: Digest::ZERO,
                    testtest: Digest::ZERO,
                },
            ),
            cohorts: vec![],
        },
        checkpoint: None,
        verdicts: vec![],
        teach_nanos: 0,
        learn_nanos: 0,
        validate_nanos: 0,
        abstained: false,
        detail,
    };
    let Some(p) = params.get(&id).copied() else {
        return fail("no lesson parameters".into());
    };
    let parts = match p.partitions() {
        Ok(x) => x,
        Err(e) => return fail(e.to_string()),
    };
    let task = p.task();
    let shift = (job.attempt.saturating_sub(1)).min(16);
    let count = (p.base_train << shift).min(p.max_train);

    // TEACH: the teacher proposes; the oracle independently filters.
    let t0 = Instant::now();
    let proposals = teacher.propose_batch(&[LessonRequest {
        lesson: id,
        domain: Domain::Mathematics,
        skill: "anf".into(),
        count: count as u32,
    }]);
    let mut local_ledger = TeacherLedger::default();
    let mut seen = BTreeSet::new();
    let admitted = admit_batch(oracle, &mut local_ledger, &mut seen, proposals);
    let rejected = local_ledger
        .stats(teacher.name())
        .map_or(0, |s| s.rejected as usize);
    let mut verdicts = vec![Verdict::Accept; admitted.len()];
    verdicts.extend((0..rejected).map(|_| Verdict::Reject("oracle rejected label".into())));
    let teach_nanos = t0.elapsed().as_nanos();
    let examples: Vec<(u32, bool)> = admitted
        .iter()
        .filter_map(|pr| {
            let x = u32::from_le_bytes(<[u8; 4]>::try_from(pr.payload.as_slice()).ok()?);
            Some((x, pr.claimed_answer.first() == Some(&1)))
        })
        .collect();
    let train_used: Vec<u32> = examples.iter().map(|(x, _)| *x).collect();

    // LEARN. The witness always runs first; the compositional portfolio is
    // consulted only when the witness does not determine the function.
    let t1 = Instant::now();
    let witness = learn(p.inputs, p.degree, &examples);
    let mut used = "witness";
    let outcome = match (learner, witness) {
        (_, LearnOutcome::Learned { coeffs }) => Learned::Hypothesis(Hypothesis::Anf {
            inputs: p.inputs,
            degree: p.degree,
            coeffs,
        }),
        (AnfLearnerMode::Witness, other) => Learned::Witness(other),
        (AnfLearnerMode::Compose, other) => {
            let prereq_bytes: Vec<&[u8]> =
                job.prereqs.iter().map(|(_, _, b)| b.as_slice()).collect();
            if let Some(h) =
                compose_backend::witness_from_compose(p.inputs, &examples, &prereq_bytes)
            {
                used = "witness-transfer-native";
                Learned::Hypothesis(h)
            } else {
                let library = prerequisite_library(p.inputs, &prereq_bytes);
                match compose_learn(p.inputs, &examples, library) {
                    Some((name, h)) => {
                        used = if name.starts_with("compose") {
                            "compose"
                        } else {
                            "sparse-anf"
                        };
                        Learned::Hypothesis(h)
                    }
                    None => Learned::Witness(other),
                }
            }
        }
    };
    let learn_nanos = t1.elapsed().as_nanos();

    // EXAMINE (independent cohorts, disjoint partitions)
    let t2 = Instant::now();
    let corpus = match check_partitions(
        &case_digests(&id, &train_used),
        &case_digests(&id, &parts.dev),
        &case_digests(&id, &parts.test),
        &case_digests(&id, &parts.testtest),
    ) {
        Ok(c) => c,
        Err(e) => return fail(e.to_string()),
    };
    let (checkpoint, cohorts, abstained, detail) = match outcome {
        Learned::Hypothesis(h) => {
            let mut cohorts = Vec::new();
            let (c, t) = h.exam(&task, &train_used);
            cohorts.push(cohort(Cohort::TrainRecall, c, t));
            let (c, t) = h.exam(&task, &parts.dev);
            cohorts.push(cohort(Cohort::Dev, c, t));
            let (c, t) = h.exam(&task, &parts.test);
            cohorts.push(cohort(Cohort::Test, c, t));
            let (c, t) = h.exam(&task, &parts.testtest);
            cohorts.push(cohort(Cohort::TestTest, c, t));
            let ckpt = h.encode();
            let reload = match Hypothesis::decode(&ckpt) {
                Ok(reloaded) => {
                    let all: Vec<u32> = parts.test.iter().chain(&parts.testtest).copied().collect();
                    let (c, t) = reloaded.exam(&task, &all);
                    cohort(Cohort::Reload, c, t)
                }
                Err(_) => cohort(Cohort::Reload, 0, 1),
            };
            cohorts.push(reload);
            for (prereq, key, bytes) in &job.prereqs {
                let Some(pp) = params.get(prereq) else {
                    cohorts.push(cohort(Cohort::Retention(*key), 0, 1));
                    continue;
                };
                let r = match (Hypothesis::decode(bytes), pp.partitions()) {
                    (Ok(prior), Ok(pparts)) => {
                        let all: Vec<u32> = pparts
                            .test
                            .iter()
                            .chain(&pparts.testtest)
                            .copied()
                            .collect();
                        let (c, t) = prior.exam(&pp.task(), &all);
                        cohort(Cohort::Retention(*key), c, t)
                    }
                    _ => cohort(Cohort::Retention(*key), 0, 1),
                };
                cohorts.push(r);
            }
            let detail = if used == "witness" {
                String::new()
            } else {
                format!("learner: {used}")
            };
            (Some(ckpt), cohorts, false, detail)
        }
        Learned::Witness(LearnOutcome::Learned { .. }) => {
            unreachable!("a determined witness is always kept")
        }
        Learned::Witness(LearnOutcome::Underdetermined { rank, unknowns }) => {
            let n = parts.test.len() as u64;
            (
                None,
                vec![CohortResult {
                    cohort: Cohort::Test,
                    correct: 0,
                    abstained: n,
                    total: n,
                }],
                true,
                format!(
                    "abstained: rank {rank} < {unknowns} unknowns with {} admitted rows",
                    examples.len()
                ),
            )
        }
        Learned::Witness(LearnOutcome::Inconsistent) => (
            None,
            vec![cohort(Cohort::Test, 0, parts.test.len() as u64)],
            false,
            "inconsistent admitted labels".into(),
        ),
    };
    let validate_nanos = t2.elapsed().as_nanos();
    AttemptOutput {
        report: ExamReport {
            lesson: id,
            corpus,
            cohorts,
        },
        checkpoint,
        verdicts,
        teach_nanos,
        learn_nanos,
        validate_nanos,
        abstained,
        detail,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let p =
            std::env::temp_dir().join(format!("sml-tutor-engine-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        p
    }

    fn run_fresh(name: &str, workers: usize, lie: u64) -> (Engine, RunSummary) {
        let dir = tmp(name);
        let cfg = EngineConfig {
            workers,
            wave: 16,
            teacher_lie_every: lie,
            ..EngineConfig::default()
        };
        let (mut e, _) = Engine::open(&dir, anf_curriculum(6, 7, 2, 11), cfg).unwrap();
        let s = e.run(&CancellationToken::new()).unwrap();
        (e, s)
    }

    #[test]
    fn cumulative_math_cycles_retain_prior_functions_and_reject_unexamined_replay() {
        let root = tmp("cumulative-math");
        let target = KnowledgeStore::open(root.join("cumulative")).unwrap();
        let cfg = EngineConfig {
            workers: 2,
            wave: 4,
            ..EngineConfig::default()
        };
        let mut previous = BTreeMap::new();
        for seed in [11, 12] {
            let path = root.join(seed.to_string());
            let (mut engine, _) = Engine::open(&path, math_curriculum(6, 7, 2, seed), cfg).unwrap();
            engine.run(&CancellationToken::new()).unwrap();
            let outcome = engine.publish_certified_cycle(&target).unwrap();
            assert_eq!(outcome.added, 6);
            let snapshot = target.snapshot().unwrap();
            for (key, record) in &previous {
                assert_eq!(snapshot.entries.get(key), Some(record));
            }
            assert_eq!(
                engine.publish_certified_cycle(&target).unwrap().idempotent,
                6
            );
            assert_eq!(target.snapshot().unwrap(), snapshot);
            for prior in 11..=seed {
                assert_eq!(
                    reexamine_math(&target, &math_curriculum(6, 7, 2, prior)).unwrap(),
                    (6, 768)
                );
            }
            previous = snapshot.entries;
            drop(engine);
            let (reopened, _) = Engine::open(&path, math_curriculum(6, 7, 2, seed), cfg).unwrap();
            assert!(reopened.publish_certified_cycle(&target).is_err());
        }
        assert_eq!(target.audit().unwrap(), 12);
        assert_eq!(target.version().unwrap(), 2);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn gap_driven_waves_close_admitted_curriculum() {
        let dir = tmp("gap-driven-waves");
        let cfg = EngineConfig {
            workers: 1,
            wave: 1,
            ..EngineConfig::default()
        };
        let (mut engine, _) = Engine::open(&dir, math_curriculum(4, 7, 2, 11), cfg).unwrap();
        let initial = engine.plan_gaps(1).unwrap();
        assert_eq!(initial.selected.len(), 1);
        assert_eq!(initial.version, 0);
        let summary = engine.run(&CancellationToken::new()).unwrap();
        assert_eq!(summary.states.get(&KnowledgeState::Consolidated), Some(&4));
        let final_plan = engine.plan_gaps(4).unwrap();
        assert!(final_plan.selected.is_empty());
        assert!(final_plan.gaps.is_empty());
        assert_eq!(engine.store().audit().unwrap(), 4);
        drop(engine);
        let (mut reopened, _) = Engine::open(&dir, math_curriculum(4, 7, 2, 11), cfg).unwrap();
        assert!(reopened.plan_gaps(4).unwrap().selected.is_empty());
        assert_eq!(reopened.run(&CancellationToken::new()).unwrap().waves, 0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn every_lesson_is_consolidated_including_gap_retries() {
        let (e, s) = run_fresh("all", 4, 0);
        assert_eq!(
            s.states.get(&KnowledgeState::Consolidated),
            Some(&24),
            "{:?}",
            s.states
        );
        assert_eq!(e.store().audit().unwrap(), 24);
        let total = e.telemetry.total();
        assert!(
            total.gaps_detected > 0,
            "under-determined lessons must abstain first"
        );
        assert_eq!(total.gaps_detected, total.gaps_resolved);
        assert_eq!(total.certified, 24);
        let _ = std::fs::remove_dir_all(e.root());
    }

    #[test]
    fn sequential_and_parallel_publish_identical_knowledge() {
        let (a, _) = run_fresh("seq", 1, 0);
        let (b, _) = run_fresh("par", 4, 0);
        assert_eq!(
            a.store().snapshot().unwrap().entries,
            b.store().snapshot().unwrap().entries
        );
        let _ = std::fs::remove_dir_all(a.root());
        let _ = std::fs::remove_dir_all(b.root());
    }

    #[test]
    fn lying_teacher_is_filtered_by_independent_oracle() {
        let (e, s) = run_fresh("lie", 2, 7);
        assert_eq!(s.states.get(&KnowledgeState::Consolidated), Some(&24));
        let total = e.telemetry.total();
        assert!(total.teacher_rejections > 0);
        let _ = std::fs::remove_dir_all(e.root());
    }

    #[test]
    fn crash_and_resume_reaches_the_same_store() {
        let (reference, _) = run_fresh("ref", 2, 0);
        let dir = tmp("crash");
        let cfg = EngineConfig {
            workers: 2,
            wave: 16,
            crash_after_waves: Some(2),
            ..EngineConfig::default()
        };
        let (mut e, _) = Engine::open(&dir, anf_curriculum(6, 7, 2, 11), cfg).unwrap();
        let s = e.run(&CancellationToken::new()).unwrap();
        assert!(s.crashed);
        drop(e);
        let cfg = EngineConfig {
            crash_after_waves: None,
            ..cfg
        };
        let (mut e, resume) = Engine::open(&dir, anf_curriculum(6, 7, 2, 11), cfg).unwrap();
        assert!(resume.interrupted_reset > 0, "{resume:?}");
        let s = e.run(&CancellationToken::new()).unwrap();
        assert_eq!(s.states.get(&KnowledgeState::Consolidated), Some(&24));
        assert_eq!(
            e.store().snapshot().unwrap().entries,
            reference.store().snapshot().unwrap().entries
        );
        // A third open is a no-op: nothing left to learn.
        drop(e);
        let (mut e, resume) = Engine::open(&dir, anf_curriculum(6, 7, 2, 11), cfg).unwrap();
        assert_eq!(resume.interrupted_reset, 0);
        let s = e.run(&CancellationToken::new()).unwrap();
        assert_eq!(s.waves, 0);
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(reference.root());
    }

    #[test]
    fn prerequisites_are_reexamined_as_retention_cohorts() {
        let (e, _) = run_fresh("ret", 2, 0);
        let with_prereq = e
            .registry()
            .iter()
            .find(|l| !l.spec.prerequisites.is_empty())
            .unwrap();
        let last = with_prereq.exams.last().unwrap();
        let retention = last
            .cohorts
            .iter()
            .filter(|c| matches!(c.cohort, Cohort::Retention(_)))
            .count();
        assert_eq!(retention, with_prereq.spec.prerequisites.len());
        assert!(e.registry().graph().cross_domain_edges() > 0);
        let _ = std::fs::remove_dir_all(e.root());
    }
}

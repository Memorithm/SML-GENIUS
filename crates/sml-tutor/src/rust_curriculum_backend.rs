//! Automatic native acquisition over the independently recalled physical memory.
use super::{corpus, inspect_dynamic_origin, reconstruct_bank, rust_composition_key, Result};
use super::{DynamicControlRequest, RustCompositionInput};
use crate::domain::{Domain, KnowledgeState};
use crate::hash::{Canonical, Digest};
use crate::lesson::{LessonId, LessonSpec, SourceRef};
use crate::mastery::CorpusIdentity;
use crate::registry::LessonRegistry;
use crate::store::{KnowledgeStore, Snapshot};
pub use sml_core::tutor_rust_r6::curriculum::Goal;
use sml_core::{tutor_rust_r3 as r3, tutor_rust_r6::curriculum};
use std::time::Instant;

const EVIDENCE: &str = "SML_TUTOR_R7G_EVIDENCE_V1";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Request {
    pub goal: Goal,
    pub base_version: u64,
    pub text: String,
}

impl Request {
    pub fn digest(&self) -> Digest {
        Digest::of(self.text.as_bytes())
    }
}

/// Frozen inputs from the original R7e acquisition.
#[derive(Clone)]
pub struct Origin {
    pub composition: RustCompositionInput,
    pub request: DynamicControlRequest,
    pub train: String,
    pub raw_lineage: Digest,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Receipt {
    pub version: u64,
    pub induced: bool,
    pub cases: u64,
    pub learning_nanos: u128,
    pub examination_nanos: u128,
    pub payload_bytes: usize,
}

struct Evidence<'a> {
    request: Digest,
    train: Digest,
    lineage: Digest,
    bank: &'a str,
}

impl<'a> Evidence<'a> {
    fn decode(raw: &'a str) -> Result<Self> {
        let mut lines = raw.splitn(5, '\n');
        if lines.next() != Some(EVIDENCE) {
            return Err("invalid curriculum evidence marker".into());
        }
        let mut digest = || {
            lines
                .next()
                .and_then(Digest::from_hex)
                .filter(|value| *value != Digest::ZERO)
                .ok_or("invalid curriculum evidence digest")
        };
        let request = digest()?;
        let train = digest()?;
        let lineage = digest()?;
        let bank = lines.next().ok_or("missing curriculum evidence bank")?;
        Ok(Self {
            request,
            train,
            lineage,
            bank,
        })
    }

    fn encode(&self) -> String {
        format!(
            "{EVIDENCE}\n{}\n{}\n{}\n{}",
            self.request.to_hex(),
            self.train.to_hex(),
            self.lineage.to_hex(),
            self.bank
        )
    }
}

fn request(goal: Goal, parent: &Snapshot, origin: Digest) -> Result<Request> {
    let manifest = parent.manifest.ok_or("missing curriculum base manifest")?;
    let text = format!(
        "SML_TUTOR_R7G_REQUEST_V1\nbase_version|{}\nbase_manifest|{}\norigin_manifest|{}\ngoal|{}\n{}",
        parent.version,
        manifest.to_hex(),
        origin.to_hex(),
        goal.id(),
        goal.teacher_request(),
    );
    Ok(Request {
        goal,
        base_version: parent.version,
        text,
    })
}

fn specification(goal: Goal, parent: LessonId, corpus: CorpusIdentity) -> LessonSpec {
    let mut payload = Canonical::new("SML_TUTOR_R7G_CURRICULUM_V1");
    payload.str(goal.id()).digest(&corpus.digest());
    let difficulty = match goal {
        Goal::BranchOnSecondOperand => 100,
        Goal::ComposeControl => 110,
        Goal::RepeatControl => 120,
    };
    LessonSpec {
        domain: Domain::Rust,
        level: "R7g".into(),
        skill: goal.id().into(),
        prerequisites: vec![parent],
        source: SourceRef {
            name: "R7g closed Rust grammar and independent oracle".into(),
            version: "R7G-U8-V1".into(),
            license: "PolyForm-Noncommercial-1.0.0".into(),
            authors: "Memorithm".into(),
            sha256: Digest::of(goal.teacher_request().as_bytes()),
        },
        payload: payload.finish(),
        difficulty,
        scientific_value: 100,
        expected_gain: 100,
        user_priority: 0,
    }
}

struct Curriculum {
    current: Snapshot,
    base_manifest: Digest,
    registry: LessonRegistry,
    labels: CorpusIdentity,
    specs: Vec<(Goal, LessonSpec)>,
    banks: [String; 3],
    retained: Vec<(Digest, [u64; 4])>,
    completed: Vec<(Goal, u64, Digest, Digest, Digest)>,
}

impl Curriculum {
    fn open(store: &KnowledgeStore, origin: Origin) -> Result<Self> {
        let (checked, base) = inspect_dynamic_origin(
            store,
            origin.composition,
            &origin.request,
            origin.train,
            origin.raw_lineage,
        )?;
        let base_manifest = base.manifest.ok_or("missing certified curriculum origin")?;
        let mut registry = LessonRegistry::new();
        let control = checked
            .specs
            .last()
            .ok_or("missing curriculum prerequisite")?
            .id();
        for spec in checked.specs {
            let (id, _) = registry.register(spec).map_err(|e| e.to_string())?;
            registry
                .restore_state(&id, KnowledgeState::Consolidated)
                .map_err(|e| e.to_string())?;
        }
        let retained: Vec<_> = checked
            .entries
            .iter()
            .zip(checked.counts)
            .map(|(entry, counts)| (entry.record().key, counts))
            .collect();
        let mut banks = Vec::new();
        for (key, _) in &retained {
            banks.push(read_payload(store, key)?);
        }
        let labels = corpus(&r3::TRAIN, &r3::DEV)?;
        let specs: Vec<_> = Goal::ALL
            .into_iter()
            .map(|goal| (goal, specification(goal, control, labels)))
            .collect();
        for (_, spec) in &specs {
            registry.register(spec.clone()).map_err(|e| e.to_string())?;
        }
        let mut curriculum = Self {
            current: checked.snapshot,
            base_manifest,
            registry,
            labels,
            specs,
            banks: banks
                .try_into()
                .map_err(|_| "incomplete curriculum prerequisites")?,
            retained,
            completed: Vec::new(),
        };
        curriculum.recall_history(store, base)?;
        Ok(curriculum)
    }

    fn recall_history(&mut self, store: &KnowledgeStore, mut parent: Snapshot) -> Result<()> {
        let distance = self
            .current
            .version
            .checked_sub(parent.version)
            .ok_or("curriculum base is newer than the current snapshot")?;
        if distance > Goal::ALL.len() as u64 {
            return Err("curriculum history exceeds the admitted objective count".into());
        }
        while parent.version < self.current.version {
            let next = store
                .snapshot_at(parent.version + 1)
                .map_err(|e| e.to_string())?;
            let spec = self
                .specs
                .iter()
                .find(|(_, spec)| {
                    let key = rust_composition_key(&spec.id());
                    next.entries.contains_key(&key) && !parent.entries.contains_key(&key)
                })
                .ok_or("missing curriculum entry in history")?;
            let (goal, spec) = spec;
            let key = rust_composition_key(&spec.id());
            let raw = read_payload(store, &key)?;
            let evidence = Evidence::decode(&raw)?;
            let original = request(*goal, &parent, self.base_manifest)?;
            if evidence.request != original.digest() || evidence.encode() != raw {
                return Err("curriculum history lost its request identity".into());
            }
            let counts = self.examine(*goal, evidence.bank)?;
            let entry = reconstruct_bank(spec, self.labels, &raw, counts, &self.retained)?;
            let mut expected = parent.entries;
            expected.insert(key, *entry.record());
            if expected != next.entries {
                return Err("curriculum history is not a certified single append".into());
            }
            self.registry
                .restore_state(&spec.id(), KnowledgeState::Consolidated)
                .map_err(|e| e.to_string())?;
            self.retained.push((key, counts));
            self.completed.push((
                *goal,
                next.version,
                evidence.request,
                evidence.train,
                evidence.lineage,
            ));
            parent = next;
        }
        if store.snapshot().map_err(|e| e.to_string())? != self.current {
            return Err("curriculum snapshot changed during verification".into());
        }
        Ok(())
    }

    fn next(&self, store: &KnowledgeStore) -> Result<Option<Request>> {
        let report = crate::gap::plan(&self.registry, store, rust_composition_key, 1)?;
        if report.version != self.current.version {
            return Err("curriculum snapshot changed before selection".into());
        }
        report
            .selected
            .first()
            .map(|selected| {
                let (goal, _) = self
                    .specs
                    .iter()
                    .find(|(_, spec)| spec.id() == *selected)
                    .ok_or("selected lesson is not a curriculum objective")?;
                request(*goal, &self.current, self.base_manifest)
            })
            .transpose()
    }

    fn examine(&self, goal: Goal, bank: &str) -> Result<[u64; 4]> {
        let [r2, r3, r6] = &self.banks;
        curriculum::examine(goal, r2, r3, r6, bank).map_err(|e| e.to_string())
    }
}

fn read_payload(store: &KnowledgeStore, key: &Digest) -> Result<String> {
    let bytes = store
        .get(key)
        .map_err(|e| e.to_string())?
        .ok_or("missing curriculum object")?;
    String::from_utf8(bytes).map_err(|_| "curriculum payload is not UTF-8".into())
}

/// Audit history and schedule one missing objective using the admitted gap policy.
pub fn next(store: &KnowledgeStore, origin: Origin) -> Result<Option<Request>> {
    Curriculum::open(store, origin)?.next(store)
}

/// Bind the external teacher lineage and amend the store once. If a
/// previously committed acquisition is retried, reconstruct its certificate
/// and return its original version without learning or publishing again.
pub fn consolidate(
    store: &KnowledgeStore,
    origin: Origin,
    request: &Request,
    train: &str,
    lineage: Digest,
) -> Result<Receipt> {
    if lineage == Digest::ZERO {
        return Err("missing curriculum response lineage".into());
    }
    let goal = request.goal;
    goal.admit_teacher_train(train).map_err(|e| e.to_string())?;
    let train_digest = Digest::of(train.as_bytes());
    let curriculum = Curriculum::open(store, origin)?;
    if let Some(&(_, version, original, original_train, original_lineage)) =
        curriculum.completed.iter().find(|(done, ..)| *done == goal)
    {
        if request.base_version.checked_add(1) != Some(version)
            || (request.digest(), train_digest, lineage)
                != (original, original_train, original_lineage)
        {
            return Err("curriculum retry changed the original acquisition".into());
        }
        return Ok(Receipt {
            version,
            induced: false,
            cases: 0,
            learning_nanos: 0,
            examination_nanos: 0,
            payload_bytes: 0,
        });
    }
    if curriculum.next(store)?.as_ref() != Some(request) {
        return Err("stale or foreign curriculum request".into());
    }
    let (_, spec) = curriculum
        .specs
        .iter()
        .find(|(active, _)| *active == goal)
        .ok_or("unknown curriculum objective")?;
    let [r2, r3, r6] = &curriculum.banks;
    let began = Instant::now();
    let bank = curriculum::induce(goal, r2, r3, r6, train).map_err(|e| e.to_string())?;
    let learning_nanos = began.elapsed().as_nanos();
    let began = Instant::now();
    let counts = curriculum.examine(goal, &bank)?;
    let examination_nanos = began.elapsed().as_nanos();
    let payload = Evidence {
        request: request.digest(),
        train: train_digest,
        lineage,
        bank: &bank,
    }
    .encode();
    let entry = reconstruct_bank(
        spec,
        curriculum.labels,
        &payload,
        counts,
        &curriculum.retained,
    )?;
    let publication = store
        .commit_certified_extension(curriculum.current.version, vec![entry])
        .map_err(|e| e.to_string())?;
    if publication.added != 1 {
        return Err("curriculum did not publish exactly one new entry".into());
    }
    Ok(Receipt {
        version: publication.version,
        induced: true,
        cases: counts.iter().sum(),
        learning_nanos,
        examination_nanos,
        payload_bytes: payload.len(),
    })
}

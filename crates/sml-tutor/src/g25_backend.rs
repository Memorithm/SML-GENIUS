//! Reviewed synthetic G25 backend. Deliberately limited to one independent
//! lesson, one worker and one attempt. No production curriculum or remote
//! teacher installation is authorized by this entry point.
use super::{cohort, AttemptOutput, EngineBackend, Job};
use crate::domain::Domain;
use crate::g25::{
    query, verify_batch, DenseLearner, DenseModel, LessonBinding, Vector, DENSE_BYTES, MAX_BATCH,
    ROWS, UNITS,
};
use crate::hash::{Canonical, Digest};
use crate::lesson::{LessonId, LessonSpec, SourceRef};
use crate::mastery::{check_partitions, Cohort, CorpusIdentity, ExamReport};
use crate::teacher::{Oracle, Proposal, Verdict};
use std::collections::BTreeSet;
use std::time::Instant;

const EXAM_ROWS: usize = 32;
const TEACHER: &str = "g25-synthetic-byte-teacher-v1";
const PROFILE: &str = "g25-quadratic-dense-v1";

/// The fixture teacher computes a rotation and a quadratic adjacent-bit term
/// using bytes. The oracle below uses independent bit indexing.
fn teacher_label(x: Vector) -> Vector {
    std::array::from_fn(|i| {
        let r17 = (x[(i + 30) % 32] << 1) | (x[(i + 29) % 32] >> 7);
        let r1 = (x[i] << 1) | (x[(i + 31) % 32] >> 7);
        x[i] ^ r17 ^ (x[i] & r1)
    })
}

fn oracle_label(x: Vector) -> Vector {
    let bit = |i: usize| (x[i / 8] >> (i % 8)) & 1;
    let mut y = [0; 32];
    for i in 0..256 {
        let b = bit(i) ^ bit((i + 239) % 256) ^ (bit(i) & bit((i + 255) % 256));
        y[i / 8] |= b << (i % 8);
    }
    y
}

struct ExactOracle;

impl Oracle for ExactOracle {
    fn name(&self) -> &str {
        "g25-synthetic-bit-oracle-v1"
    }

    fn verify(&self, proposal: &Proposal) -> Verdict {
        let Ok(input) = Vector::try_from(proposal.payload.as_slice()) else {
            return Verdict::Reject("invalid input width".into());
        };
        if proposal.claimed_answer.as_slice() == oracle_label(input).as_slice() {
            Verdict::Accept
        } else {
            Verdict::Reject("wrong vector label".into())
        }
    }
}

/// Three fixed, disjoint high-weight cohorts, independent from basis TRAIN.
/// No sampling retries, no domain enumeration, no tuning after any exam.
fn exam_rows(split: u8) -> Vec<Vector> {
    (0..EXAM_ROWS)
        .map(|row| {
            let mut rng = crate::anf_lesson::SplitMix64::new(
                0xa409_3822_299f_31d0 ^ (u64::from(split) << 32) ^ row as u64,
            );
            let mut x = [0; 32];
            for chunk in x.chunks_exact_mut(8) {
                chunk.copy_from_slice(&rng.next_u64().to_le_bytes());
            }
            x[0] = split;
            x[1] = row as u8;
            x[2] |= 7;
            x
        })
        .collect()
}

pub(super) struct G25Backend {
    binding: LessonBinding,
    id: LessonId,
    unit: u32,
    lie: bool,
}

impl G25Backend {
    pub(super) fn new(unit: u32, lie: bool) -> Result<(LessonSpec, Self), String> {
        if unit >= UNITS {
            return Err("G25 unit out of range".into());
        }
        let mut identity = Canonical::new("SML_TUTOR_G25_SYNTHETIC_LESSON_V1");
        identity.u64(u64::from(unit)).str(PROFILE);
        let revision = identity.finish();
        let spec = LessonSpec {
            domain: Domain::Mathematics,
            level: "ENGINE-QUAL-G25-V1".into(),
            skill: format!("g25-synthetic-unit-{unit}"),
            prerequisites: vec![],
            source: SourceRef {
                name: "sml-tutor-g25-synthetic-fixture".into(),
                version: "1".into(),
                license: "PolyForm-Noncommercial-1.0.0".into(),
                authors: "Memorithm".into(),
                sha256: Digest::of(b"g25-byte-rotation17-adjacent-product-v1"),
            },
            payload: revision,
            difficulty: 100,
            scientific_value: 100,
            expected_gain: 100,
            user_priority: 0,
        };
        let id = spec.id();
        let binding = LessonBinding::new(id, unit, revision).map_err(|e| format!("{e:?}"))?;
        Ok((
            spec,
            Self {
                binding,
                id,
                unit,
                lie,
            },
        ))
    }

    fn proposal(&self, index: u32) -> Proposal {
        let input = query(index).expect("bounded index");
        let mut label = teacher_label(input);
        if self.lie && index == 1 {
            label[0] ^= 1;
        }
        Proposal {
            lesson: self.id,
            teacher: TEACHER.into(),
            item_key: self.binding.case_key(index).expect("bounded index"),
            payload: input.to_vec(),
            claimed_answer: label.to_vec(),
        }
    }
}

fn fail(id: LessonId, detail: String, verdicts: Vec<Verdict>) -> AttemptOutput {
    AttemptOutput {
        report: ExamReport {
            lesson: id,
            corpus: CorpusIdentity {
                train: Digest::ZERO,
                dev: Digest::ZERO,
                test: Digest::ZERO,
                testtest: Digest::ZERO,
            },
            cohorts: vec![],
        },
        checkpoint: None,
        verdicts,
        teach_nanos: 0,
        learn_nanos: 0,
        validate_nanos: 0,
        abstained: false,
        detail,
    }
}

fn examine(model: &DenseModel, rows: impl Iterator<Item = Vector>) -> (u64, u64) {
    let mut correct = 0;
    let mut total = 0;
    for x in rows {
        total += 1;
        if model.evaluate(x, ROWS as usize) == Ok(oracle_label(x)) {
            correct += 1;
        }
    }
    (correct, total)
}

impl EngineBackend for G25Backend {
    fn key(&self, id: &LessonId) -> Digest {
        let mut c = Canonical::new("SML_TUTOR_G25_SYNTHETIC_KEY_V1");
        c.digest(id).u64(u64::from(self.unit));
        c.finish()
    }

    fn teacher_name(&self, _id: &LessonId) -> &str {
        TEACHER
    }

    fn model_version(&self, _id: &LessonId) -> &str {
        PROFILE
    }

    fn attempt(&self, job: &Job) -> AttemptOutput {
        if job.id != self.id || !job.prereqs.is_empty() || job.attempt != 1 {
            return fail(job.id, "invalid G25 synthetic job".into(), vec![]);
        }
        let mut learner = match DenseLearner::new(self.binding, DENSE_BYTES) {
            Ok(x) => x,
            Err(e) => return fail(job.id, format!("{e:?}"), vec![]),
        };
        let mut teach_nanos = 0;
        let mut learn_nanos = 0;
        let mut verdicts = Vec::new();
        while learner.next_row() < ROWS {
            let first = learner.next_row();
            let end = (first + MAX_BATCH as u32).min(ROWS);
            let t = Instant::now();
            let proposals: Vec<_> = (first..end).map(|i| self.proposal(i)).collect();
            // Record actual individual verdicts, including every failed row;
            // the batch is discarded as a whole on any rejection.
            let before = verdicts.len();
            verdicts.extend(proposals.iter().map(|p| ExactOracle.verify(p)));
            let batch = verify_batch(self.binding, first, &proposals, &ExactOracle);
            teach_nanos += t.elapsed().as_nanos();
            let batch = match batch {
                Ok(x) if verdicts[before..].iter().all(|v| *v == Verdict::Accept) => x,
                _ => {
                    learner.stop();
                    return fail(job.id, "G25 batch rejected".into(), verdicts);
                }
            };
            let t = Instant::now();
            if let Err(e) = learner.consume(batch) {
                return fail(job.id, format!("{e:?}"), verdicts);
            }
            learn_nanos += t.elapsed().as_nanos();
        }
        if learner.vector_xors() != 98_176 {
            return fail(job.id, "unexpected vector XOR count".into(), verdicts);
        }
        let model = match learner.finish() {
            Ok(x) => x,
            Err(e) => return fail(job.id, format!("{e:?}"), verdicts),
        };
        let t = Instant::now();
        let train = || (0..ROWS).map(|i| query(i).expect("bounded TRAIN index"));
        let dev = exam_rows(1);
        let test = exam_rows(2);
        let testtest = exam_rows(3);
        let train_ids: Vec<_> = train().map(|x| Digest::of(&x)).collect();
        let digests = |rows: &[Vector]| rows.iter().map(|x| Digest::of(x)).collect::<Vec<_>>();
        let dev_ids = digests(&dev);
        let test_ids = digests(&test);
        let testtest_ids = digests(&testtest);
        for ids in [&train_ids, &dev_ids, &test_ids, &testtest_ids] {
            if ids.iter().collect::<BTreeSet<_>>().len() != ids.len() {
                return fail(job.id, "duplicate exam input".into(), verdicts);
            }
        }
        let corpus = match check_partitions(&train_ids, &dev_ids, &test_ids, &testtest_ids) {
            Ok(x) => x,
            Err(e) => return fail(job.id, e.to_string(), verdicts),
        };
        let checkpoint = match model.checkpoint(DENSE_BYTES) {
            Ok(x) => x,
            Err(e) => return fail(job.id, format!("{e:?}"), verdicts),
        };
        let mut cohorts = Vec::new();
        let (c, n) = examine(&model, train());
        cohorts.push(cohort(Cohort::TrainRecall, c, n));
        for (kind, rows) in [
            (Cohort::Dev, &dev),
            (Cohort::Test, &test),
            (Cohort::TestTest, &testtest),
        ] {
            let (c, n) = examine(&model, rows.iter().copied());
            cohorts.push(cohort(kind, c, n));
        }
        drop(model);
        let restored = match DenseModel::restore(&checkpoint, DENSE_BYTES) {
            Ok(x) => x,
            Err(e) => return fail(job.id, format!("{e:?}"), verdicts),
        };
        let (c, n) = examine(&restored, test.iter().chain(&testtest).copied());
        cohorts.push(cohort(Cohort::Reload, c, n));
        AttemptOutput {
            report: ExamReport {
                lesson: job.id,
                corpus,
                cohorts,
            },
            checkpoint: Some(checkpoint),
            verdicts,
            teach_nanos,
            learn_nanos,
            validate_nanos: t.elapsed().as_nanos(),
            abstained: false,
            detail: String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::KnowledgeState;
    use crate::engine::{Engine, EngineConfig};
    use crate::executor::CancellationToken;

    #[test]
    fn g25_engine_certifies_only_independently_verified_lesson() {
        let root = std::env::temp_dir().join(format!("sml-g25-v1-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let cfg = EngineConfig {
            workers: 1,
            wave: 1,
            max_attempts: 1,
            ..EngineConfig::default()
        };
        let (mut engine, _) = Engine::open_g25_synthetic(&root.join("ok"), 24_999, cfg).unwrap();
        let result = engine.run(&CancellationToken::new()).unwrap();
        assert_eq!(result.states.get(&KnowledgeState::Consolidated), Some(&1));
        assert_eq!(engine.store().audit().unwrap(), 1);
        let entry = engine.store().snapshot().unwrap();
        let key = entry.entries.keys().next().unwrap();
        let payload = engine.store().get(key).unwrap().unwrap();
        assert_eq!(payload.len(), DENSE_BYTES);
        let model = DenseModel::restore(&payload, DENSE_BYTES).unwrap();
        let x = [0xff; 32];
        assert_eq!(model.evaluate(x, ROWS as usize), Ok(oracle_label(x)));
        assert_eq!(
            model.evaluate(x, ROWS as usize - 1),
            Err(crate::g25::Error::Budget)
        );
        drop(engine);
        let (mut reopened, _) = Engine::open_g25_synthetic(&root.join("ok"), 24_999, cfg).unwrap();
        assert_eq!(reopened.run(&CancellationToken::new()).unwrap().waves, 0);
        drop(reopened);
        let bad_cfg = EngineConfig {
            teacher_lie_every: 1,
            ..cfg
        };
        let (mut bad, _) = Engine::open_g25_synthetic(&root.join("bad"), 0, bad_cfg).unwrap();
        let summary = bad.run(&CancellationToken::new()).unwrap();
        assert_eq!(summary.states.get(&KnowledgeState::Blocked), Some(&1));
        assert_eq!(bad.store().audit().unwrap(), 0);
        assert!(Engine::open_g25_synthetic(&root.join("invalid"), UNITS, cfg).is_err());
        assert!(!root.join("invalid").exists());
        drop(bad);
        std::fs::remove_dir_all(&root).unwrap();
    }
}

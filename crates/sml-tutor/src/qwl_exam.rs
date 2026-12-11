//! First exact-domain examination adapter for Qwen4 capability candidates.
//! The caller is a trusted independent examiner, not the proposing model.
//! No checkpoint publication or model execution is implemented here.

use std::collections::BTreeSet;

use crate::hash::{Canonical, Digest};
use crate::mastery::{certify, check_partitions, Cohort, CohortResult, ExamReport};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Xor,
    WrappingAdd,
    Conditional,
    Compose,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Case {
    pub operation: Operation,
    pub a: u8,
    pub b: u8,
}

impl Case {
    fn id(self) -> Digest {
        let mut c = Canonical::new("QWL_TUTOR_EXACT_CASE_V1");
        c.u64(self.operation as u64)
            .u64(u64::from(self.a))
            .u64(u64::from(self.b));
        c.finish()
    }

    fn expected(self) -> u8 {
        match self.operation {
            Operation::Xor => self.a ^ self.b,
            Operation::WrappingAdd => self.a.wrapping_add(self.b),
            Operation::Conditional => {
                if self.b & 1 == 0 {
                    self.a ^ self.b
                } else {
                    self.a.wrapping_add(self.b)
                }
            }
            Operation::Compose => (self.a ^ self.b).wrapping_add(self.b),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Panel {
    pub train: Vec<Case>,
    pub dev: Vec<Case>,
    pub test: Vec<Case>,
    pub testtest: Vec<Case>,
    pub retention: Vec<(Digest, Vec<Case>)>,
}

/// Opaque immutable identity of the base model and learned candidate bytes.
/// The actual trusted runtime must verify what it loads; these identities do
/// not attest an external process or prove that a model ran.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Artifact {
    pub model: Digest,
    pub patch: Digest,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Load {
    Parent,
    Candidate,
    Reload,
}

pub trait ExaminerRuntime {
    /// Load exactly this identity and return the independently observed one.
    /// Reload must use a fresh runtime and the serialized candidate.
    fn load(&mut self, phase: Load, artifact: Artifact) -> Result<Artifact, String>;
    /// Strict answer parsing belongs in the trusted runtime. None abstains.
    fn answer(&mut self, case: Case) -> Result<Option<u8>, String>;
}

#[derive(Clone, Debug)]
pub struct Qualification {
    pub parent: Artifact,
    pub candidate: Artifact,
    pub exam: ExamReport,
    pub parent_independent_failures: u64,
    pub parent_retention_failures: u64,
    /// Eligibility only. No certificate or store write is returned.
    pub eligible: bool,
}

const MAX_CASES: usize = 65_536;
const MAX_RETENTION: usize = 64;

fn score(
    runtime: &mut impl ExaminerRuntime,
    cohort: Cohort,
    cases: &[Case],
) -> Result<CohortResult, String> {
    let mut result = CohortResult {
        cohort,
        correct: 0,
        abstained: 0,
        total: cases.len() as u64,
    };
    for &case in cases {
        match runtime.answer(case)? {
            Some(value) if value == case.expected() => result.correct += 1,
            None => result.abstained += 1,
            _ => {}
        }
    }
    Ok(result)
}

fn load(runtime: &mut impl ExaminerRuntime, phase: Load, artifact: Artifact) -> Result<(), String> {
    if runtime.load(phase, artifact)? != artifact {
        return Err("runtime identity mismatch".into());
    }
    Ok(())
}

/// Freeze candidate identity, validate all partitions before touching a
/// runtime, compare the parent, run every candidate cohort, and reload.
/// This uses native mastery semantics for exact tasks only. A passing result
/// is evidence on the declared panel, not general intelligence or a
/// certificate of complete domain coverage.
pub fn qualify(
    panel: &Panel,
    parent: Artifact,
    candidate: Artifact,
    runtime: &mut impl ExaminerRuntime,
) -> Result<Qualification, String> {
    if parent.model != candidate.model
        || parent.model == Digest::ZERO
        || parent.patch == candidate.patch
        || candidate.patch == Digest::ZERO
        || panel.retention.len() > MAX_RETENTION
    {
        return Err("invalid candidate lineage or retention budget".into());
    }
    let parts = [&panel.train, &panel.dev, &panel.test, &panel.testtest];
    let mut ids = BTreeSet::new();
    let mut retained = BTreeSet::new();
    for cases in parts
        .into_iter()
        .chain(panel.retention.iter().map(|(_, rows)| rows))
    {
        if cases.is_empty() || cases.len() > MAX_CASES {
            return Err("empty or oversized cohort".into());
        }
        for &case in cases {
            if !ids.insert(case.id()) || ids.len() > MAX_CASES {
                return Err("duplicate case or panel budget exceeded".into());
            }
        }
    }
    for (skill, _) in &panel.retention {
        if *skill == Digest::ZERO || !retained.insert(*skill) {
            return Err("invalid retained skill identity".into());
        }
    }
    let partition_ids: Vec<Vec<Digest>> = parts
        .iter()
        .map(|cases| cases.iter().map(|case| case.id()).collect())
        .collect();
    let corpus = check_partitions(
        &partition_ids[0],
        &partition_ids[1],
        &partition_ids[2],
        &partition_ids[3],
    )
    .map_err(|e| e.to_string())?;
    let mut identity = Canonical::new("QWL_TUTOR_EXACT_EXAM_V1");
    identity
        .digest(&parent.model)
        .digest(&parent.patch)
        .digest(&candidate.patch)
        .digest(&corpus.digest());
    for (skill, rows) in &panel.retention {
        identity.digest(skill).u64(rows.len() as u64);
        for case in rows {
            identity.digest(&case.id());
        }
    }
    let lesson = identity.finish();

    load(runtime, Load::Parent, parent)?;
    let parent_independent_failures = score(runtime, Cohort::Test, &panel.test)?.failed()
        + score(runtime, Cohort::TestTest, &panel.testtest)?.failed();
    let mut parent_retention_failures = 0;
    for (skill, rows) in &panel.retention {
        parent_retention_failures += score(runtime, Cohort::Retention(*skill), rows)?.failed();
    }

    load(runtime, Load::Candidate, candidate)?;
    let mut cohorts = vec![
        score(runtime, Cohort::TrainRecall, &panel.train)?,
        score(runtime, Cohort::Dev, &panel.dev)?,
        score(runtime, Cohort::Test, &panel.test)?,
        score(runtime, Cohort::TestTest, &panel.testtest)?,
    ];
    for (skill, rows) in &panel.retention {
        cohorts.push(score(runtime, Cohort::Retention(*skill), rows)?);
    }
    // Repeat every cohort after a fresh load, including the retention panel.
    load(runtime, Load::Reload, candidate)?;
    let mut reload = CohortResult {
        cohort: Cohort::Reload,
        correct: 0,
        abstained: 0,
        total: 0,
    };
    for cases in parts
        .into_iter()
        .chain(panel.retention.iter().map(|(_, rows)| rows))
    {
        let r = score(runtime, Cohort::Reload, cases)?;
        reload.correct += r.correct;
        reload.abstained += r.abstained;
        reload.total += r.total;
    }
    cohorts.push(reload);
    let exam = ExamReport {
        lesson,
        corpus,
        cohorts,
    };
    let retention_keys: Vec<_> = retained.into_iter().collect();
    // Native examiner requires perfection, including every retained skill.
    // We additionally require genuine gain and an intact certified parent.
    let eligible = parent_independent_failures > 0
        && parent_retention_failures == 0
        && certify(lesson, &exam, &retention_keys).is_ok();
    Ok(Qualification {
        parent,
        candidate,
        exam,
        parent_independent_failures,
        parent_retention_failures,
        eligible,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Mock {
        phase: Load,
        calls: usize,
        already_perfect: bool,
        bad_reload: bool,
        bad_retention: bool,
        wrong_identity: bool,
    }

    impl ExaminerRuntime for Mock {
        fn load(&mut self, phase: Load, artifact: Artifact) -> Result<Artifact, String> {
            self.phase = phase;
            self.calls += 1;
            if self.wrong_identity {
                return Ok(Artifact {
                    model: artifact.model,
                    patch: Digest::ZERO,
                });
            }
            Ok(artifact)
        }

        fn answer(&mut self, case: Case) -> Result<Option<u8>, String> {
            if (self.phase == Load::Parent
                && !self.already_perfect
                && case.operation == Operation::Compose)
                || (self.phase == Load::Reload && self.bad_reload)
                || (self.phase == Load::Candidate
                    && self.bad_retention
                    && case.operation == Operation::Xor)
            {
                return Ok(None);
            }
            Ok(Some(case.expected()))
        }
    }

    fn panel() -> Panel {
        let rows = |a| {
            vec![Case {
                operation: Operation::Compose,
                a,
                b: 7,
            }]
        };
        Panel {
            train: rows(1),
            dev: rows(2),
            test: rows(3),
            testtest: rows(4),
            retention: vec![(
                Digest::of(b"prior-skill"),
                vec![Case {
                    operation: Operation::Xor,
                    a: 12,
                    b: 7,
                }],
            )],
        }
    }

    fn artifacts() -> (Artifact, Artifact) {
        let model = Digest::of(b"synthetic-model");
        (
            Artifact {
                model,
                patch: Digest::of(b"parent"),
            },
            Artifact {
                model,
                patch: Digest::of(b"candidate"),
            },
        )
    }

    fn runtime() -> Mock {
        Mock {
            phase: Load::Parent,
            calls: 0,
            already_perfect: false,
            bad_reload: false,
            bad_retention: false,
            wrong_identity: false,
        }
    }

    #[test]
    fn exact_gain_with_retention_and_reload() {
        let (parent, candidate) = artifacts();
        let mut rt = runtime();
        let report = qualify(&panel(), parent, candidate, &mut rt).unwrap();
        assert!(report.eligible);
        assert_eq!(report.parent_independent_failures, 2);
        assert_eq!(report.parent_retention_failures, 0);
        assert_eq!(rt.calls, 3);
    }

    #[test]
    fn rejects_no_gain_regression_and_reload_failure() {
        let (parent, candidate) = artifacts();
        for mut rt in [
            Mock {
                already_perfect: true,
                ..runtime()
            },
            Mock {
                bad_retention: true,
                ..runtime()
            },
            Mock {
                bad_reload: true,
                ..runtime()
            },
        ] {
            assert!(
                !qualify(&panel(), parent, candidate, &mut rt)
                    .unwrap()
                    .eligible
            );
        }
    }

    #[test]
    fn rejects_overlap_before_load_and_wrong_loaded_identity() {
        let (parent, candidate) = artifacts();
        let mut p = panel();
        p.testtest = p.train.clone();
        let mut rt = runtime();
        assert!(qualify(&p, parent, candidate, &mut rt).is_err());
        assert_eq!(rt.calls, 0);
        rt.wrong_identity = true;
        assert!(qualify(&panel(), parent, candidate, &mut rt).is_err());
    }
}

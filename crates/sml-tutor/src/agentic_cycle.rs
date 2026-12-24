//! Operator-admitted AL2 cycle at the real Tutor supervisor entry point.
//! Runs one local experimental candidate; never starts a host, acquires a
//! source, writes a model, creates a certificate, or promotes weights.
use crate::{
    agentic_learning::{
        connected::{
            examine_candidate, fit_candidate, preflight, ExamAdmission, ExamRow, Fitted, TrainRow,
        },
        Assessment, Plan, Revision,
    },
    executor::CancellationToken,
    hash::Digest,
    supervisor::{CycleReport, CycleRunner, JobId, JobSpec, Mode},
};
use sml_core::posit::nli::progressive::Bank;

#[derive(Clone, Copy, Debug)]
pub struct Admission {
    pub plan: Digest,
    pub training: Digest,
    pub examination: Digest,
    pub limit: usize,
}

pub struct Outcome {
    pub candidate_revision: Revision,
    pub assessment: Assessment,
    /// Rejected candidates are discarded. Even Some is for an independent
    /// reviewer, not a model writer or an execution capability.
    pub candidate: Option<Fitted>,
}

/// Only a trusted caller with admitted inputs can construct this runner.
/// This is not a new unbounded daemon command or a source-discovery agent.
pub struct AgenticCycle<'a> {
    plan: &'a Plan,
    reference: &'a [u8],
    bank: &'a Bank,
    train: &'a [TrainRow<'a>],
    exam: &'a [ExamRow<'a>],
    admission: Admission,
    spec: JobSpec,
    attempted: bool,
    outcome: Option<Outcome>,
}

impl<'a> AgenticCycle<'a> {
    pub fn new(
        plan: &'a Plan,
        reference: &'a [u8],
        bank: &'a Bank,
        train: &'a [TrainRow<'a>],
        exam: &'a [ExamRow<'a>],
        admission: Admission,
    ) -> Result<Self, &'static str> {
        preflight(
            plan,
            admission.plan,
            admission.training,
            train,
            admission.examination,
            exam,
        )?;
        let revision = plan.revision();
        if Digest::of(reference) != revision.checkpoint
            || bank.revision() != revision.bank_revision
            || !sml_core::tutor::posit_nli::progressive::STAGES.contains(&admission.limit)
            || admission.limit > bank.count()
        {
            return Err("unbound experimental model or route budget");
        }
        let mut spec = JobSpec::new("agentic-native-anchor-review-v1")
            .param("plan", admission.plan.to_hex())
            .param("training", admission.training.to_hex())
            .param("examination", admission.examination.to_hex())
            .param("checkpoint", revision.checkpoint.to_hex())
            .param("bank", revision.bank_revision.to_hex())
            .param("protocol", revision.inference_protocol.to_hex())
            .param("limit", admission.limit);
        // No retry on an unsuccessful run of an independent examination.
        spec.max_attempts = 1;
        Ok(Self {
            plan,
            reference,
            bank,
            train,
            exam,
            admission,
            spec,
            attempted: false,
            outcome: None,
        })
    }

    pub fn job(&self) -> JobSpec {
        self.spec.clone()
    }
    pub fn outcome(&self) -> Option<&Outcome> {
        self.outcome.as_ref()
    }
}

impl CycleRunner for AgenticCycle<'_> {
    fn run(
        &mut self,
        id: JobId,
        spec: &JobSpec,
        mode: Mode,
        cancel: &CancellationToken,
    ) -> Result<CycleReport, String> {
        if mode != Mode::Simulation
            || spec != &self.spec
            || id != self.spec.id()
            || self.attempted
            || cancel.is_cancelled()
        {
            return Err("unadmitted or already attempted agentic cycle".into());
        }
        self.attempted = true;
        let a = self.admission;
        let fitted = fit_candidate(
            self.plan,
            a.plan,
            self.reference,
            self.bank,
            a.training,
            self.train,
            || cancel.is_cancelled(),
        )?;
        let assessment = examine_candidate(
            self.plan,
            self.reference,
            self.bank,
            &fitted,
            ExamAdmission {
                pin: a.examination,
                limit: a.limit,
            },
            self.exam,
            || cancel.is_cancelled(),
        )?;
        let revision = fitted.revision();
        let recommended = assessment.recommended_for_independent_review;
        let detail = format!(
            "experimental_anchor_fit=true checkpoint={} train={} FR_correct={} FR_gains={} FR_losses={} EN_correct={} EN_gains={} EN_losses={} recommended={} certified=0 promotion=none",
            revision.checkpoint.to_hex(), fitted.training().to_hex(),
            assessment.french.correct, assessment.french.gains, assessment.french.losses,
            assessment.english.correct, assessment.english.gains, assessment.english.losses, recommended,
        );
        self.outcome = Some(Outcome {
            candidate_revision: revision,
            assessment,
            candidate: if recommended { Some(fitted) } else { None },
        });
        Ok(CycleReport {
            detail,
            ..CycleReport::default()
        })
    }

    fn verify(&mut self, id: JobId, spec: &JobSpec) -> Result<(), String> {
        let o = self.outcome.as_ref().ok_or("missing agentic result")?;
        if id != self.spec.id()
            || spec != &self.spec
            || Digest::of(self.reference) != self.plan.revision().checkpoint
            || self.bank.revision() != self.plan.revision().bank_revision
            || o.candidate.is_some() != o.assessment.recommended_for_independent_review
            || o.candidate
                .as_ref()
                .is_some_and(|c| Digest::of(c.checkpoint()) != c.revision().checkpoint)
        {
            return Err("agentic candidate identity or retention mismatch".into());
        }
        Ok(())
    }

    fn rollback(&mut self, _id: JobId, _spec: &JobSpec) -> Result<(), String> {
        self.outcome = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agentic_learning::{
        case_id, connected::training_pin, held_out_pin, plan, Evidence, Feedback, HeldOutCase,
        Hypothesis, Limits, NativeObservation, Origin, Verdict,
    };
    use crate::domain::Domain;
    use crate::supervisor::{OpenGate, Supervisor, SupervisorConfig, Tick};
    use sml_core::posit::nli::Inference;
    use sml_core::tutor::posit_nli::restore;
    use std::{
        fs,
        path::PathBuf,
        time::{SystemTime, UNIX_EPOCH},
    };

    fn bank_fixture() -> Bank {
        let mut bytes = b"SMLCTX01".to_vec();
        bytes.extend([1; 32]);
        bytes.extend([0; 32]);
        bytes.extend(0u32.to_le_bytes());
        bytes.extend(64u32.to_le_bytes());
        for i in 0..64u32 {
            bytes.extend(i.to_le_bytes());
            bytes.extend(50u32.to_le_bytes());
            for tag in [0, 1, 2] {
                bytes.extend(Digest::of(&[i as u8, tag]).0);
            }
            let key = format!(
                "p:{}{}",
                (b'a' + (i / 26) as u8) as char,
                (b'a' + (i % 26) as u8) as char
            );
            bytes.extend((key.len() as u16).to_le_bytes());
            bytes.extend(key.as_bytes());
            bytes.extend(8u16.to_le_bytes());
            for j in 0..8u16 {
                bytes.extend((256 * j).to_le_bytes());
                bytes.extend([85, 85, 85, 24]);
            }
        }
        let pin = Digest::of(&bytes);
        Bank::restore(&[bytes], pin).unwrap()
    }

    fn parent_weights() -> Vec<u8> {
        // Deliberately weak synthetic anchor, not a held-out benchmark or a
        // claim of capability. These examples are disjoint from subsequent fit.
        let mut initial = Inference::initial_training();
        for (lang, rows) in [
            [
                ("A dog runs.", "A dog runs.", 0),
                ("A boat floats.", "A light is lit.", 1),
                ("A key turns.", "No key turns.", 2),
            ],
            [
                ("Un chat dort.", "Un chat dort.", 2),
                ("Le ballon tombe.", "Un arbre pousse.", 0),
                ("La porte ferme.", "La porte ne ferme pas.", 1),
            ],
        ]
        .into_iter()
        .enumerate()
        {
            for (p, h, label) in rows {
                initial.teach(lang, p, h, label).unwrap();
            }
        }
        initial.freeze().unwrap()
    }

    fn tmp() -> PathBuf {
        std::env::temp_dir().join(format!(
            "sml-al2-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn native_plan_fit_exam_supervisor_is_connected_and_fail_closed() {
        let bank = bank_fixture();
        let bytes = parent_weights();
        let revision = Revision {
            checkpoint: Digest::of(&bytes),
            bank_revision: bank.revision(),
            inference_protocol: Digest::of(b"synthetic-full-64"),
        };
        let parent = restore(&bytes, revision.checkpoint).unwrap();

        // Fixed independent labels on synthetic DEV cases, not labels chosen
        // according to the answer or passed to the inference call.
        let cases = [
            (
                "An inspection checks a cable.",
                "A person checks a cable.",
                Verdict::Entailment,
            ),
            (
                "The crate is red.",
                "The motor has a fault.",
                Verdict::Indeterminate,
            ),
            (
                "A window is open.",
                "The window is not open.",
                Verdict::Contradiction,
            ),
            (
                "Le contrôle ne révèle aucun défaut.",
                "Un défaut est détecté.",
                Verdict::Contradiction,
            ),
        ];
        let feedback: Vec<_> = cases
            .into_iter()
            .enumerate()
            .map(|(i, (p, h, gold))| Feedback {
                observation: NativeObservation::observe(&parent, &bank, revision, p, h, 64)
                    .unwrap(),
                family: Digest::of(&[10, i as u8]),
                language: if i == 3 {
                    Domain::French
                } else {
                    Domain::English
                },
                origin: Origin::Development,
                gold: Some(gold),
                adjudication: Digest::of(&[11, i as u8]),
                evidence: if gold == Verdict::Indeterminate {
                    Evidence::Insufficient
                } else {
                    Evidence::Present { retrieved: true }
                },
                given: if gold == Verdict::Indeterminate {
                    None
                } else {
                    Some(gold)
                },
            })
            .collect();
        let p = plan(
            revision,
            &feedback,
            Limits {
                observations: 8,
                proposals: 5,
                min_families: 1,
                candidate_train_rows: 12,
            },
        )
        .unwrap();
        let target = p
            .proposals()
            .iter()
            .find(|x| x.hypothesis != Hypothesis::Unresolved)
            .unwrap()
            .hypothesis;
        let train_data = [
            (
                Domain::English,
                "The valve is open.",
                "The valve is open.",
                Verdict::Entailment,
            ),
            (
                Domain::English,
                "A bulb is lit.",
                "The bearing has failed.",
                Verdict::Indeterminate,
            ),
            (
                Domain::English,
                "The cable is connected.",
                "The cable is not connected.",
                Verdict::Contradiction,
            ),
            (
                Domain::French,
                "Un moteur tourne.",
                "Le moteur tourne.",
                Verdict::Entailment,
            ),
            (
                Domain::French,
                "Le moteur tourne.",
                "La pompe est rouge.",
                Verdict::Indeterminate,
            ),
            (
                Domain::French,
                "La vis est serrée.",
                "La vis n'est pas serrée.",
                Verdict::Contradiction,
            ),
        ];
        let train: Vec<_> = train_data
            .into_iter()
            .enumerate()
            .map(|(i, (language, p, h, label))| TrainRow {
                premise: p,
                hypothesis: h,
                family: Digest::of(&[20, i as u8]),
                language,
                label,
                adjudication: Digest::of(&[21, i as u8]),
                target: if i == 0 { Some(target) } else { None },
            })
            .collect();
        let exam_data = [
            (
                Domain::English,
                "A lamp lights.",
                "A lamp lights.",
                Verdict::Entailment,
            ),
            (
                Domain::English,
                "A belt moves.",
                "The tank is blue.",
                Verdict::Indeterminate,
            ),
            (
                Domain::English,
                "The tank leaks.",
                "The tank does not leak.",
                Verdict::Contradiction,
            ),
            (
                Domain::French,
                "Le ressort revient.",
                "Le ressort revient.",
                Verdict::Entailment,
            ),
            (
                Domain::French,
                "Un capteur émet.",
                "La clé est perdue.",
                Verdict::Indeterminate,
            ),
            (
                Domain::French,
                "Le joint fuit.",
                "Le joint ne fuit pas.",
                Verdict::Contradiction,
            ),
        ];
        let exam: Vec<_> = exam_data
            .into_iter()
            .enumerate()
            .map(|(i, (language, p, h, label))| ExamRow {
                premise: p,
                hypothesis: h,
                case: HeldOutCase {
                    case: case_id(p, h),
                    family: Digest::of(&[30, i as u8]),
                    language,
                    label,
                },
            })
            .collect();
        let admission = Admission {
            plan: p.id(),
            training: training_pin(&train),
            examination: held_out_pin(&exam.iter().map(|r| r.case).collect::<Vec<_>>()),
            limit: 64,
        };
        // AL4: independently fitted controls, same class counts and bank.
        // This synthetic integration proves the genuine native prediction
        // path and candidate selection contract, not improved model quality.
        use crate::adaptive_review::{native_anchor, Limits as AdaptiveLimits, Lineage, Snapshot};
        use std::collections::BTreeSet;
        let other_pairs = [
            ("Inspectors opened the panel.", "A panel was opened."),
            ("The gauge reads ten.", "A circuit is broken."),
            ("The fan stops.", "The fan never stops."),
            (
                "Les opérateurs vérifient les roues.",
                "Les roues sont vérifiées.",
            ),
            ("Le réservoir est plein.", "La peinture est sèche."),
            ("Le voyant reste allumé.", "Le voyant est éteint."),
        ];
        let control: Vec<_> = train
            .iter()
            .zip(other_pairs)
            .enumerate()
            .map(|(i, (r, (premise, hypothesis)))| TrainRow {
                premise,
                hypothesis,
                family: Digest::of(&[40, i as u8]),
                adjudication: Digest::of(&[41, i as u8]),
                ..*r
            })
            .collect();
        let empty = BTreeSet::new();
        let snapshot = Snapshot {
            weights: &bytes,
            links: &[],
        };
        let mut lineage = Lineage::new(
            snapshot,
            AdaptiveLimits {
                rounds: 2,
                rows: 12,
                weight_bytes: bytes.len(),
                changed_bytes: bytes.len(),
                links: 1,
                operations_per_case: 64,
                min_gain: 1,
                min_families_per_language: 3,
            },
        )
        .unwrap();
        let starting = lineage.current();
        let native_admission = || native_anchor::NativeAdmission {
            plan: admission.plan,
            candidate_train: admission.training,
            control_train: training_pin(&control),
            examination: admission.examination,
            limit: 64,
            exposed_families: &empty,
            exposed_cases: &empty,
        };
        let mut mismatched_control = control.clone();
        mismatched_control[0].family = train[0].family;
        let mut mismatched_admission = native_admission();
        mismatched_admission.control_train = training_pin(&mismatched_control);
        assert!(native_anchor::fit_and_qualify(
            &mut lineage,
            native_anchor::NativeTrial {
                plan: &p,
                reference: &bytes,
                bank: &bank,
                train: &train,
                control: &mismatched_control,
                exam: &exam,
                admission: mismatched_admission
            },
            || false
        )
        .is_err());
        assert_eq!(lineage.current(), starting);
        let ledger_path = tmp();
        let mut ledger = crate::adaptive_session::ExamLedger::open(&ledger_path).unwrap();
        let native = ledger
            .review(
                &mut lineage,
                native_anchor::NativeTrial {
                    plan: &p,
                    reference: &bytes,
                    bank: &bank,
                    train: &train,
                    control: &control,
                    exam: &exam,
                    admission: native_admission(),
                },
                || false,
            )
            .unwrap();
        assert_eq!(native.training_rows_per_arm, 6);
        assert!(native.decision.changed_bytes > 0);
        assert!(native.decision.control_changed_bytes > 0);
        assert_eq!(native.decision.parent, starting);
        assert_eq!(
            native.decision.accepted_in_sandbox,
            native.candidate.is_some()
        );
        assert_eq!(
            lineage.current(),
            if native.decision.accepted_in_sandbox {
                native.decision.candidate
            } else {
                starting
            }
        );
        // Independently refit the two controls and recompute paired outcomes
        // from the native examiner, not through the AL4 callback.
        let baseline = fit_candidate(
            &p,
            admission.plan,
            &bytes,
            &bank,
            admission.training,
            &train,
            || false,
        )
        .unwrap();
        let comparison = fit_candidate(
            &p,
            admission.plan,
            &bytes,
            &bank,
            training_pin(&control),
            &control,
            || false,
        )
        .unwrap();
        let c = restore(baseline.checkpoint(), baseline.revision().checkpoint).unwrap();
        let r = restore(comparison.checkpoint(), comparison.revision().checkpoint).unwrap();
        let mut gains = [0; 2];
        let mut losses = [0; 2];
        let mut control_gains = [0; 2];
        let mut control_losses = [0; 2];
        for row in &exam {
            let prediction = |model: &Inference| {
                model
                    .predict_progressive(
                        row.premise,
                        row.hypothesis,
                        &bank,
                        64,
                        sml_core::posit::nli::progressive::Arm::Full,
                    )
                    .unwrap()
                    .class
                    == row.case.label as u8
            };
            let (before, after, control) = (prediction(&parent), prediction(&c), prediction(&r));
            let lang = usize::from(row.case.language == Domain::English);
            gains[lang] += usize::from(!before && after);
            losses[lang] += usize::from(before && !after);
            control_gains[lang] += usize::from(!control && after);
            control_losses[lang] += usize::from(control && !after);
        }
        assert_eq!(native.decision.gains, gains);
        assert_eq!(native.decision.losses, losses);
        assert_eq!(native.decision.control_gains, control_gains);
        assert_eq!(native.decision.control_losses, control_losses);
        assert_eq!(
            native.decision.accepted_in_sandbox,
            losses == [0; 2]
                && control_losses == [0; 2]
                && gains.iter().sum::<usize>() > 0
                && control_gains.iter().sum::<usize>() > 0
        );
        assert_eq!(Digest::of(&bytes), revision.checkpoint);
        assert!(native_anchor::fit_and_qualify(
            &mut lineage,
            native_anchor::NativeTrial {
                plan: &p,
                reference: &bytes,
                bank: &bank,
                train: &train,
                control: &control,
                exam: &exam,
                admission: native_admission()
            },
            || false
        )
        .is_err());
        drop(ledger);
        let mut reopened_ledger = crate::adaptive_session::ExamLedger::open(&ledger_path).unwrap();
        assert!(reopened_ledger
            .review(
                &mut lineage,
                native_anchor::NativeTrial {
                    plan: &p,
                    reference: &bytes,
                    bank: &bank,
                    train: &train,
                    control: &control,
                    exam: &exam,
                    admission: native_admission()
                },
                || false
            )
            .is_err());
        drop(reopened_ledger);
        fs::remove_file(ledger_path).unwrap();
        println!("AL4 native gains={gains:?} losses={losses:?} control_gains={control_gains:?} control_losses={control_losses:?}");

        assert!(AgenticCycle::new(
            &p,
            &bytes,
            &bank,
            &train,
            &exam,
            Admission {
                training: Digest::ZERO,
                ..admission
            }
        )
        .is_err());
        let mut contaminated = exam.clone();
        contaminated[0].case.family = train[0].family;
        let altered = held_out_pin(&contaminated.iter().map(|r| r.case).collect::<Vec<_>>());
        assert!(AgenticCycle::new(
            &p,
            &bytes,
            &bank,
            &train,
            &contaminated,
            Admission {
                examination: altered,
                ..admission
            }
        )
        .is_err());
        // Relabel a duplicate actual case with a distinct family: still rejected.
        contaminated[0].premise = train[0].premise;
        contaminated[0].hypothesis = train[0].hypothesis;
        contaminated[0].case.case = case_id(train[0].premise, train[0].hypothesis);
        contaminated[0].case.family = Digest::of(b"relabeled duplicate");
        let altered = held_out_pin(&contaminated.iter().map(|r| r.case).collect::<Vec<_>>());
        assert!(AgenticCycle::new(
            &p,
            &bytes,
            &bank,
            &train,
            &contaminated,
            Admission {
                examination: altered,
                ..admission
            }
        )
        .is_err());
        let mut runner = AgenticCycle::new(&p, &bytes, &bank, &train, &exam, admission).unwrap();
        let spec = runner.job();
        let cancel = CancellationToken::new();
        assert!(runner
            .run(spec.id(), &spec, Mode::Production, &cancel)
            .is_err());
        let root = tmp();
        let mut supervisor =
            Supervisor::open(&root, Mode::Simulation, SupervisorConfig::default(), 0).unwrap();
        supervisor.start().unwrap();
        let (id, added) = supervisor.submit(spec.clone()).unwrap();
        assert!(added);
        assert!(
            matches!(supervisor.tick(&mut runner,&mut OpenGate,&cancel,1).unwrap(), Tick::Succeeded(job) if job==id)
        );
        let o = runner.outcome().unwrap();
        println!(
            "AL2 synthetic FR={:?} EN={:?} retained={}",
            o.assessment.french,
            o.assessment.english,
            o.candidate.is_some()
        );
        assert_ne!(o.candidate_revision.checkpoint, revision.checkpoint);
        assert_eq!(o.candidate_revision.bank_revision, revision.bank_revision);
        assert_eq!(
            o.candidate.is_some(),
            o.assessment.recommended_for_independent_review
        );
        assert_eq!(Digest::of(&bytes), revision.checkpoint);
        assert!(runner.run(id, &spec, Mode::Simulation, &cancel).is_err());
        let retained = restore(&bytes, revision.checkpoint).unwrap();
        for r in &exam {
            let a = parent
                .predict_progressive(
                    r.premise,
                    r.hypothesis,
                    &bank,
                    64,
                    sml_core::posit::nli::progressive::Arm::Full,
                )
                .unwrap();
            let b = retained
                .predict_progressive(
                    r.premise,
                    r.hypothesis,
                    &bank,
                    64,
                    sml_core::posit::nli::progressive::Arm::Full,
                )
                .unwrap();
            assert_eq!(a.class, b.class);
            assert_eq!(a.units, b.units);
        }
        drop(supervisor);
        let mut reopened =
            Supervisor::open(&root, Mode::Simulation, SupervisorConfig::default(), 10).unwrap();
        reopened.start().unwrap();
        assert!(!reopened.submit(spec).unwrap().1);
        assert!(matches!(
            reopened
                .tick(&mut runner, &mut OpenGate, &cancel, 11)
                .unwrap(),
            Tick::NothingReady
        ));
        drop(reopened);
        fs::remove_dir_all(root).unwrap();
    }
}

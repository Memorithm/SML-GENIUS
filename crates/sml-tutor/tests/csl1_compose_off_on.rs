//! CSL-1 destination test: the same curricula, partitions, TRAIN budgets and
//! examiner, with the compositional learner OFF (witness) and ON.

use sml_core::anf_native_program::NativeProgramLimits;
use sml_core::anf_wide_sparse::{WideAnfLimits, WideAnfPruningPolicy};
use sml_tutor::native_executor::NativeExamLimits;
use std::path::PathBuf;

use sml_tutor::domain::KnowledgeState;
use sml_tutor::engine::{
    anf_curriculum, compositional_curriculum, knowledge_key, reexamine_math, reexamine_math_native,
    AnfCurriculum, AnfFamily, AnfLearnerMode, Engine, EngineConfig, RunSummary,
};
use sml_tutor::executor::CancellationToken;
use sml_tutor::store::KnowledgeStore;

fn tmp(name: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("sml-tutor-csl1-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    p
}

fn run(name: &str, curriculum: AnfCurriculum, mode: AnfLearnerMode) -> (Engine, RunSummary) {
    let cfg = EngineConfig {
        workers: 2,
        wave: 8,
        ..EngineConfig::default()
    };
    let (mut e, _) = Engine::open_with_learner(&tmp(name), curriculum, cfg, mode).unwrap();
    let s = e.run(&CancellationToken::new()).unwrap();
    (e, s)
}

fn certified(s: &RunSummary) -> usize {
    s.states
        .get(&KnowledgeState::Consolidated)
        .copied()
        .unwrap_or(0)
}

/// Same TRAIN ceiling for both learners (the witness needs one row per
/// monomial of the declared degree).
const MAX_TRAIN: usize = 512;

const FAMILIES: [AnfFamily; 5] = [
    AnfFamily::ProductOfParities {
        factors: 4,
        width: 3,
    },
    AnfFamily::MaskedInnerProduct { pairs: 3, width: 4 },
    AnfFamily::ProductOfParities {
        factors: 3,
        width: 2,
    },
    AnfFamily::MajorityOfParities { width: 3 },
    AnfFamily::ProductOfParities {
        factors: 5,
        width: 2,
    },
];

fn off_on(chain: bool) {
    let make = || compositional_curriculum(&FAMILIES, 12, 64, MAX_TRAIN, chain, 0xC511);
    let curriculum = make();
    let witness_reachable = curriculum
        .params
        .values()
        .filter(|p| sml_tutor::anf_lesson::monomials(p.inputs, p.degree).len() + 6 <= MAX_TRAIN)
        .count();
    let tag = if chain { "chained" } else { "independent" };
    let (_off, s_off) = run(&format!("{tag}-off"), make(), AnfLearnerMode::Witness);
    let (on, s_on) = run(&format!("{tag}-on"), make(), AnfLearnerMode::Compose);
    assert_eq!(certified(&s_on), FAMILIES.len());
    assert!(certified(&s_off) <= witness_reachable);
    assert!(certified(&s_on) > certified(&s_off));
    // Every ON checkpoint survives an exhaustive re-examination (all 4096
    // points) against the lesson's own ANF oracle, from the store alone.
    let (lessons, cases) = reexamine_math(on.store(), &make()).unwrap();
    assert_eq!(
        (lessons, cases),
        (FAMILIES.len(), FAMILIES.len() as u64 * 4096)
    );
}

#[test]
fn compose_on_certifies_independent_compositional_lessons_the_witness_cannot() {
    off_on(false);
}

#[test]
fn compose_on_certifies_a_chained_compositional_curriculum() {
    off_on(true);
}

#[test]
fn compose_on_keeps_the_witness_result_on_the_historical_curriculum() {
    let (off, s_off) = run(
        "dense-off",
        anf_curriculum(4, 7, 2, 11),
        AnfLearnerMode::Witness,
    );
    let (on, s_on) = run(
        "dense-on",
        anf_curriculum(4, 7, 2, 11),
        AnfLearnerMode::Compose,
    );
    assert_eq!(s_off.states, s_on.states);
    let curriculum = anf_curriculum(4, 7, 2, 11);
    for spec in &curriculum.specs {
        let key = knowledge_key(&spec.id());
        let a = off.store().get(&key).unwrap();
        let b = on.store().get(&key).unwrap();
        assert_eq!(
            a, b,
            "checkpoint bytes differ for a witness-determined lesson"
        );
    }
    let _: &KnowledgeStore = on.store();
}

#[test]
fn engine_refuses_a_custom_curriculum_with_an_oversized_family() {
    let mut curriculum = compositional_curriculum(
        &[AnfFamily::ProductOfParities {
            factors: 3,
            width: 2,
        }],
        8,
        64,
        512,
        false,
        7,
    );
    for p in curriculum.params.values_mut() {
        p.family = AnfFamily::ProductOfParities {
            factors: 3,
            width: 3,
        };
    }
    let opened = Engine::open_with_learner(
        &tmp("oversized"),
        curriculum,
        EngineConfig::default(),
        AnfLearnerMode::Compose,
    );
    assert!(
        opened.is_err(),
        "an oversized family must be refused, not certified as a constant task"
    );
}

#[test]
fn normal_tutor_entry_point_uses_compose_and_retains_historical_witness() {
    assert_eq!(AnfLearnerMode::default(), AnfLearnerMode::Compose);
    let make = || compositional_curriculum(&FAMILIES, 12, 64, MAX_TRAIN, true, 0xC511);
    let (_baseline, off) = run("default-control", make(), AnfLearnerMode::Witness);
    assert_eq!(certified(&off), 0);
    let cfg = EngineConfig {
        workers: 2,
        wave: 8,
        ..EngineConfig::default()
    };
    let path = tmp("default-routed");
    let (mut on, _) = Engine::open(&path, make(), cfg).unwrap();
    let summary = on.run(&CancellationToken::new()).unwrap();
    assert_eq!(certified(&summary), FAMILIES.len());
    assert_eq!(reexamine_math(on.store(), &make()).unwrap(), (5, 5 * 4096));
    let curriculum = make();
    assert!(curriculum.specs.iter().any(|spec| on
        .registry()
        .get(&spec.id())
        .and_then(|lesson| lesson.model_version.as_deref())
        .is_some_and(|version| version == "sml-tutor-anf-compose-v2-compose")));
}

/// Actual certified checkpoint transfer, rather than a hand-built library.
/// With these frozen seeds, the first task discovers AND(x5,x7); the next
/// target XORs that learned feature with a distinct parity. Both tasks are
/// underdetermined in the historical dense degree-two basis at 64 TRAIN rows.
#[test]
fn normal_tutor_witness_learns_a_new_task_from_a_certified_compose_checkpoint() {
    let make = || {
        let mut parent = compositional_curriculum(
            &[AnfFamily::ProductOfParities {
                factors: 2,
                width: 1,
            }],
            12,
            64,
            64,
            false,
            4,
        );
        let mut child = compositional_curriculum(
            &[AnfFamily::MaskedInnerProduct { pairs: 1, width: 3 }],
            12,
            64,
            64,
            false,
            14,
        );
        let mut spec = child.specs.pop().unwrap();
        let params = child.params.remove(&spec.id()).unwrap();
        spec.prerequisites.push(parent.specs[0].id());
        parent.params.insert(spec.id(), params);
        parent.specs.push(spec);
        parent
    };
    let curriculum = make();
    assert!(curriculum.params.values().all(|p| p.unknowns() > 64));
    let cfg = EngineConfig {
        workers: 1,
        wave: 1,
        max_attempts: 1,
        ..EngineConfig::default()
    };
    let dir = tmp("actual-transfer");
    let (mut on, _) = Engine::open(&dir, curriculum, cfg).unwrap();
    let result = on.run(&CancellationToken::new()).unwrap();
    assert_eq!(certified(&result), 2);
    let same = make();
    assert_eq!(
        on.registry()
            .get(&same.specs[0].id())
            .unwrap()
            .model_version
            .as_deref(),
        Some("sml-tutor-anf-compose-v2-compose")
    );
    assert_eq!(
        on.registry()
            .get(&same.specs[1].id())
            .unwrap()
            .model_version
            .as_deref(),
        Some("sml-tutor-anf-compose-v3-witness-transfer-native")
    );
    assert_eq!(reexamine_math(on.store(), &same).unwrap(), (2, 8192));
    fn limits() -> NativeExamLimits {
        NativeExamLimits {
            max_compose_nodes: 8192,
            max_cases: 8192,
            max_extra_bytes: 1 << 22,
            max_compile_payload_bytes: 1 << 25,
            program: NativeProgramLimits {
                max_inputs: 64,
                max_operations: 8192,
                max_program_payload_bytes: 1 << 24,
                max_scratch_words: 1 << 20,
            },
            gate: WideAnfLimits::new(1024, 4096, 65536, 65536, 65536),
        }
    }

    let before = on.store().snapshot().unwrap();
    drop(on);
    let (reopened, _) = Engine::open(&dir, make(), EngineConfig::default()).unwrap();
    for policy in [
        WideAnfPruningPolicy::Unconditional,
        WideAnfPruningPolicy::Adaptive,
    ] {
        let (tasks, cases, receipts) =
            reexamine_math_native(reopened.store(), &same, policy, limits()).unwrap();
        assert_eq!((tasks, cases, receipts.len()), (2, 8192, 2));
        assert!(receipts
            .iter()
            .all(|r| r.correct == 4096 && r.total == 4096));
        assert_eq!(before, reopened.store().snapshot().unwrap());
    }
    let (mut off, _) = Engine::open_with_learner(
        &tmp("actual-transfer-control"),
        make(),
        EngineConfig {
            workers: 1,
            wave: 1,
            max_attempts: 1,
            ..EngineConfig::default()
        },
        AnfLearnerMode::Witness,
    )
    .unwrap();
    assert_eq!(certified(&off.run(&CancellationToken::new()).unwrap()), 0);
}

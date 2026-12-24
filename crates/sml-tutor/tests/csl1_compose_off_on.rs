//! CSL-1 destination test: the same curricula, partitions, TRAIN budgets and
//! examiner, with the compositional learner OFF (witness) and ON.

use std::path::PathBuf;

use sml_tutor::domain::KnowledgeState;
use sml_tutor::engine::{
    anf_curriculum, compositional_curriculum, knowledge_key, reexamine_math, AnfCurriculum,
    AnfFamily, AnfLearnerMode, Engine, EngineConfig, RunSummary,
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

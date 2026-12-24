//! Actual persisted Witness and Compose checkpoints, one native evaluator.
use sml_core::anf_native_program::NativeProgramLimits;
use sml_core::anf_wide_sparse::{WideAnfLimits, WideAnfPruningPolicy};
use sml_tutor::domain::{Domain, KnowledgeState};
use sml_tutor::engine::{
    anf_curriculum, compositional_curriculum, reexamine_math, reexamine_math_native, AnfCurriculum,
    AnfFamily, AnfLearnerMode, Engine, EngineConfig,
};
use sml_tutor::executor::CancellationToken;
use sml_tutor::native_executor::{NativeCheckpointKind, NativeExamLimits};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
fn limits() -> NativeExamLimits {
    NativeExamLimits {
        max_compose_nodes: 8192,
        max_cases: 4096,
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
fn temp(name: &str) -> PathBuf {
    let ns = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let p = std::env::temp_dir().join(format!(
        "sml-native-convergence-{name}-{}-{ns}",
        std::process::id()
    ));
    std::fs::create_dir(&p).unwrap();
    p
}
fn cfg() -> EngineConfig {
    EngineConfig {
        workers: 2,
        wave: 8,
        ..EngineConfig::default()
    }
}
fn run(root: &Path, c: AnfCurriculum, mode: AnfLearnerMode) -> usize {
    let (mut e, _) = Engine::open_with_learner(root, c, cfg(), mode).unwrap();
    let s = e.run(&CancellationToken::new()).unwrap();
    s.states
        .get(&KnowledgeState::Consolidated)
        .copied()
        .unwrap_or(0)
}
fn math_only(mut c: AnfCurriculum) -> AnfCurriculum {
    c.specs.retain(|s| s.domain == Domain::Mathematics);
    c.params
        .retain(|id, _| c.specs.iter().any(|s| s.id() == *id));
    c
}
#[test]
fn both_checkpoint_kinds_run_on_one_native_executor_without_mutating_store() {
    let historical = || anf_curriculum(1, 7, 2, 11);
    let p = temp("witness");
    assert_eq!(
        run(&p, historical(), AnfLearnerMode::Witness),
        historical().specs.len()
    );
    let (e, _) =
        Engine::open_with_learner(&p, historical(), cfg(), AnfLearnerMode::Witness).unwrap();
    let c = math_only(historical());
    let legacy = reexamine_math(e.store(), &c).unwrap();
    let before = e.store().snapshot().unwrap();
    let (a, b, report) =
        reexamine_math_native(e.store(), &c, WideAnfPruningPolicy::Adaptive, limits()).unwrap();
    assert_eq!((a, b), legacy);
    assert_eq!(report.len(), 1);
    assert_eq!(report[0].kind, NativeCheckpointKind::Witness);
    assert!(report[0].wide_evaluated > 0);
    assert_eq!(report[0].truth2_evaluated, 0);
    assert_eq!(e.store().snapshot().unwrap(), before);
    drop(e);
    let structured = || {
        compositional_curriculum(
            &[AnfFamily::ProductOfParities {
                factors: 4,
                width: 3,
            }],
            12,
            64,
            512,
            false,
            0xC511,
        )
    };
    let q = temp("compose");
    assert_eq!(run(&q, structured(), AnfLearnerMode::Compose), 1);
    let (e, _) =
        Engine::open_with_learner(&q, structured(), cfg(), AnfLearnerMode::Compose).unwrap();
    let before = e.store().snapshot().unwrap();
    let legacy = reexamine_math(e.store(), &structured()).unwrap();
    assert_eq!(legacy, (1, 4096));
    let (a, b, off) = reexamine_math_native(
        e.store(),
        &structured(),
        WideAnfPruningPolicy::Unconditional,
        limits(),
    )
    .unwrap();
    let (x, y, on) = reexamine_math_native(
        e.store(),
        &structured(),
        WideAnfPruningPolicy::Adaptive,
        limits(),
    )
    .unwrap();
    assert_eq!((a, b), legacy);
    assert_eq!((x, y), legacy);
    assert_eq!(off[0].kind, NativeCheckpointKind::Compose);
    assert_eq!(on[0].kind, NativeCheckpointKind::Compose);
    assert!(on[0].truth2_evaluated > 0 || on[0].wide_evaluated > 0);
    assert_eq!(off[0].correct, on[0].correct);
    assert_eq!(e.store().snapshot().unwrap(), before);
    let mut tiny = limits();
    tiny.program.max_operations = 0;
    assert!(reexamine_math_native(
        e.store(),
        &structured(),
        WideAnfPruningPolicy::Adaptive,
        tiny
    )
    .is_err());
    assert_eq!(e.store().snapshot().unwrap(), before);
    drop(e);
    for root in [p, q] {
        std::fs::remove_dir_all(root).unwrap()
    }
}

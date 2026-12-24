//! Reopen actual Witness and Compose checkpoints, then identify their executor.
//! This does not claim that a wide-gate pruning plan is used by CSL-1.
use sml_compose::net::Net;
use sml_tutor::anf_lesson::{decode_checkpoint, evaluate, monomials};
use sml_tutor::domain::KnowledgeState;
use sml_tutor::engine::{
    anf_curriculum, compositional_curriculum, knowledge_key, reexamine_math, AnfCurriculum,
    AnfFamily, AnfLearnerMode, Engine, EngineConfig,
};
use sml_tutor::executor::CancellationToken;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

fn temp(name: &str) -> PathBuf {
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!(
        "sml-anf-executor-{name}-{}-{time}",
        std::process::id()
    ));
    std::fs::create_dir(&root).unwrap();
    root
}
fn cfg() -> EngineConfig {
    EngineConfig {
        workers: 2,
        wave: 8,
        ..EngineConfig::default()
    }
}
fn run(root: &Path, curr: AnfCurriculum, mode: AnfLearnerMode) -> usize {
    let (mut e, _) = Engine::open_with_learner(root, curr, cfg(), mode).unwrap();
    let s = e.run(&CancellationToken::new()).unwrap();
    s.states
        .get(&KnowledgeState::Consolidated)
        .copied()
        .unwrap_or(0)
}

#[test]
fn reopen_witness_success_and_real_compose_fallback() {
    let historical = || anf_curriculum(1, 7, 2, 11);
    let off = temp("witness");
    let on = temp("witness-compose");
    assert_eq!(
        run(&off, historical(), AnfLearnerMode::Witness),
        historical().specs.len()
    );
    assert_eq!(
        run(&on, historical(), AnfLearnerMode::Compose),
        historical().specs.len()
    );
    let (a, _) =
        Engine::open_with_learner(&off, historical(), cfg(), AnfLearnerMode::Witness).unwrap();
    let (b, _) =
        Engine::open_with_learner(&on, historical(), cfg(), AnfLearnerMode::Compose).unwrap();
    let curr = historical();
    let spec = &curr.specs[0];
    let id = spec.id();
    let key = knowledge_key(&id);
    let av = a.store().get(&key).unwrap().unwrap();
    let bv = b.store().get(&key).unwrap().unwrap();
    assert_eq!(av, bv);
    assert!(!bv.starts_with(b"SMLCMP01"));
    let (input, degree, coeff) = decode_checkpoint(&bv).unwrap();
    let p = &curr.params[&id];
    let task = p.task();
    let parts = p.partitions().unwrap();
    assert!(parts.is_disjoint());
    let basis = monomials(input, degree);
    let truth = monomials(task.inputs, task.max_degree);
    for x in parts.test.iter().chain(&parts.testtest) {
        assert_eq!(
            evaluate(&basis, &coeff, *x),
            evaluate(&truth, &task.target, *x)
        );
    }
    drop(a);
    drop(b);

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
    let off2 = temp("fallback-off");
    let on2 = temp("fallback-on");
    assert_eq!(run(&off2, structured(), AnfLearnerMode::Witness), 0);
    assert_eq!(run(&on2, structured(), AnfLearnerMode::Compose), 1);
    let (e, _) =
        Engine::open_with_learner(&on2, structured(), cfg(), AnfLearnerMode::Compose).unwrap();
    let curr = structured();
    let id = curr.specs[0].id();
    let p = &curr.params[&id];
    let key = knowledge_key(&id);
    let before = e.store().snapshot().unwrap();
    let bytes = e.store().get(&key).unwrap().unwrap();
    assert!(bytes.starts_with(b"SMLCMP01"));
    let (net, root) = Net::decode(&bytes).unwrap();
    let task = p.task();
    let truth = monomials(task.inputs, task.max_degree);
    let parts = p.partitions().unwrap();
    assert!(parts.is_disjoint());
    for x in parts.test.iter().chain(&parts.testtest) {
        assert_eq!(
            net.eval(root, u64::from(*x)),
            evaluate(&truth, &task.target, *x)
        );
    }
    assert_eq!(reexamine_math(e.store(), &structured()).unwrap(), (1, 4096));
    assert_eq!(e.store().snapshot().unwrap(), before);
    drop(e);
    for root in [off, on, off2, on2] {
        std::fs::remove_dir_all(root).unwrap();
    }
}

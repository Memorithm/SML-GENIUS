use super::*;
use crate::semantic::{SemanticBitField as Bits, SemanticState as State};

type R = Registry<8>;
type M = Mutation<8>;
fn bits(indices: &[usize]) -> Bits<8> {
    Bits::from_set_indices(indices).unwrap()
}
fn registry() -> R {
    let a = State {
        value: bits(&[1]),
        meaning_mask: bits(&[0, 1]),
        ambiguity: bits(&[0]),
        routing: bits(&[5]),
    };
    let mut b = a.clone();
    b.value = bits(&[6]);
    R::new(1, Pool::new(vec![a, b]).unwrap()).unwrap()
}
fn bind(i: usize) -> M {
    M::Bind {
        hypothesis: i,
        role: bits(&[1, 3]),
    }
}
fn split() -> M {
    M::Split {
        hypothesis: 0,
        left_mask: bits(&[0]),
        right_mask: bits(&[1]),
    }
}
fn enroll(r: &mut R, id: u64, m: &M, fail: bool) -> (Probe<8>, Registration) {
    let targets: Vec<_> = match *m {
        M::Bind { hypothesis, .. } | M::Split { hypothesis, .. } => {
            vec![r.targets[hypothesis].clone()]
        }
        M::Merge { left, right, .. } => vec![r.targets[left].clone(), r.targets[right].clone()],
    };
    let expected = m.preview(&r.pool).unwrap();
    let control = Probe {
        source: 4,
        expected: if fail {
            r.pool.clone()
        } else {
            expected.clone()
        },
    };
    let token = r
        .register(id, m.clone(), &targets, control.clone())
        .unwrap();
    for source in 1..=3 {
        r.observe(
            &token,
            Probe {
                source,
                expected: expected.clone(),
            },
        )
        .unwrap();
    }
    (control, token)
}
fn commit(r: &mut R, id: u64, m: M) {
    let (c, _) = enroll(r, id, &m, false);
    let p = r.prepare(id).unwrap();
    let report = r.commit(&p, &m, &c).unwrap();
    assert!(report.committed);
    assert_eq!(
        (
            report.train_baseline_loss_ppm,
            report.train_candidate_loss_ppm
        ),
        (SCALE, 0)
    );
}
fn rejected(r: &mut R, p: &Prepared<8>, m: &M, c: &Probe<8>, e: Reject) {
    let snapshot = |x: &R| {
        (
            x.generation.clone(),
            x.schema,
            x.revision,
            x.next,
            x.targets.clone(),
            x.pool.clone(),
            x.issued.clone(),
            x.trials.clone(),
        )
    };
    let before = snapshot(r);
    assert_eq!(r.commit(p, m, c), Err(e));
    assert_eq!(snapshot(r), before);
}

#[test]
fn unknown_zero_two_and_duplicate_observations_do_not_qualify() {
    let mut r = registry();
    let m = bind(0);
    let mut e = Probe {
        source: 4,
        expected: m.preview(&r.pool).unwrap(),
    };
    assert_eq!(r.prepare(5), Err(Reject::Unknown));
    let token = r
        .register(5, m.clone(), &[r.targets[0].clone()], e.clone())
        .unwrap();
    assert_eq!(r.prepare(5), Err(Reject::Unqualified));
    assert_eq!(r.observe(&token, e.clone()), Err(Reject::RepeatedSource));
    for s in 1..=2 {
        e.source = s;
        r.observe(&token, e.clone()).unwrap();
        assert_eq!(r.observe(&token, e.clone()), Err(Reject::RepeatedSource));
        assert_eq!(r.prepare(5), Err(Reject::Unqualified));
    }
    assert_eq!(r.register(5, m, &[], e), Err(Reject::Duplicate));
}

#[test]
fn shifted_index_cannot_redirect_a_registered_or_new_bind() {
    let mut r = registry();
    let (c, _) = enroll(&mut r, 7, &bind(1), false);
    let p = r.prepare(7).unwrap();
    let prior = r.targets[1].clone();
    commit(&mut r, 8, split());
    assert_eq!(r.targets[2], prior);
    rejected(&mut r, &p, &bind(1), &c, Reject::StaleTarget);
    assert_eq!(
        r.register(9, bind(1), &[prior], c),
        Err(Reject::StaleTarget)
    );
}

#[test]
fn reverse_merge_restores_same_size_and_values_but_no_retired_id() {
    let mut r = registry();
    let before = r.pool.clone();
    let first = r.targets[0].clone();
    let (c, _) = enroll(&mut r, 7, &bind(0), false);
    let p = r.prepare(7).unwrap();
    commit(&mut r, 8, split());
    let children = r.targets[..2].to_vec();
    commit(
        &mut r,
        9,
        M::Merge {
            left: 1,
            right: 0,
            anchor: before.hypotheses()[0].clone(),
        },
    );
    assert_eq!(r.pool, before);
    for retired in children.iter().chain([&first]) {
        assert!(!r.targets[0].same_identity(retired));
    }
    rejected(&mut r, &p, &bind(0), &c, Reject::StaleTarget);
    commit(&mut r, 10, split());
    assert!(children
        .iter()
        .all(|t| !r.targets.iter().any(|u| t.same_identity(u))));
}

#[test]
fn bind_keeps_identity_advances_target_and_invalidates_unrelated_ticket() {
    let mut r = registry();
    let old = r.targets[0].clone();
    let (c, _) = enroll(&mut r, 7, &bind(1), false);
    let p = r.prepare(7).unwrap();
    commit(&mut r, 8, bind(0));
    assert!(r.targets[0].same_identity(&old));
    assert_eq!(r.targets[0].revision(), 1);
    assert_eq!(
        r.register(9, bind(0), &[old], c.clone()),
        Err(Reject::StaleTarget)
    );
    rejected(&mut r, &p, &bind(1), &c, Reject::StaleRegistry);
}

#[test]
fn identical_confidence_does_not_authorize_another_proof() {
    let mut r = registry();
    let (c, token) = enroll(&mut r, 7, &bind(0), false);
    let p = r.prepare(7).unwrap();
    r.observe(
        &token,
        Probe {
            source: 5,
            ..c.clone()
        },
    )
    .unwrap();
    assert_eq!(
        p.candidate.confidence_ppm,
        r.prepare(7).unwrap().candidate.confidence_ppm
    );
    rejected(&mut r, &p, &bind(0), &c, Reject::DifferentEvidence);
}

#[test]
fn swapped_control_mutation_schema_and_candidate_are_rejected() {
    let mut r = registry();
    let (c, _) = enroll(&mut r, 7, &bind(0), false);
    let mut p = r.prepare(7).unwrap();
    rejected(
        &mut r,
        &p,
        &M::Bind {
            hypothesis: 0,
            role: bits(&[4]),
        },
        &c,
        Reject::DifferentMutation,
    );
    let mut wrong = c.clone();
    wrong.source = 1;
    rejected(&mut r, &p, &bind(0), &wrong, Reject::DifferentEvidence);
    wrong.source = 4;
    wrong.expected = r.pool.clone();
    rejected(&mut r, &p, &bind(0), &wrong, Reject::DifferentEvidence);
    p.schema = 2;
    rejected(&mut r, &p, &bind(0), &c, Reject::Schema);
    p.schema = 1;
    p.candidate.observations += 1;
    rejected(&mut r, &p, &bind(0), &c, Reject::DifferentEvidence);
    p.candidate.proposal_id = 999;
    rejected(&mut r, &p, &bind(0), &c, Reject::Unknown);
}

#[test]
fn native_independent_holdout_veto_is_atomic() {
    let mut r = registry();
    let (c, _) = enroll(&mut r, 7, &split(), true);
    let p = r.prepare(7).unwrap();
    rejected(
        &mut r,
        &p,
        &split(),
        &c,
        Reject::Gate(BooleanCommitDecision::RejectHoldout),
    );
}

#[test]
fn repeated_native_reload_restore_and_parallel_registry_have_fresh_generations() {
    let mut r = registry();
    let (c, _) = enroll(&mut r, 7, &bind(0), false);
    let p = r.prepare(7).unwrap();
    let image = r.image().unwrap();
    let mut other = R::reload(1, &image).unwrap();
    assert_eq!(r.pool, other.pool);
    enroll(&mut other, 7, &bind(0), false);
    rejected(&mut other, &p, &bind(0), &c, Reject::Generation);
    for _ in 0..2 {
        let old = r.targets.clone();
        r.restore(&image).unwrap();
        assert_eq!(r.pool, other.pool);
        assert_ne!(r.targets, old);
        assert_ne!(r.targets, other.targets);
        assert_eq!(r.prepare(7), Err(Reject::Unknown));
        rejected(&mut r, &p, &bind(0), &c, Reject::Generation);
    }
    assert_eq!(r.revision(), 2);
}

#[test]
fn invalid_store_leaves_existing_qualification_live() {
    let mut r = registry();
    let (c, _) = enroll(&mut r, 7, &bind(0), false);
    let p = r.prepare(7).unwrap();
    let mut image = r.image().unwrap();
    image[0] = 2;
    assert_eq!(r.restore(&image), Err(Reject::Schema));
    image[0] = 1;
    image.pop();
    assert!(matches!(r.restore(&image), Err(Reject::Store(_))));
    assert_eq!(p, r.prepare(7).unwrap());
    assert!(r.commit(&p, &bind(0), &c).unwrap().committed);
}

#[test]
fn second_child_overflow_never_publishes_the_first() {
    let mut r = registry();
    r.next = u64::MAX - 1;
    let (c, _) = enroll(&mut r, 7, &split(), false);
    let p = r.prepare(7).unwrap();
    rejected(&mut r, &p, &split(), &c, Reject::Overflow);
}

#[test]
fn late_observation_cannot_cross_commit_or_reload() {
    let mut r = registry();
    let image = r.image().unwrap();
    let (c, old) = enroll(&mut r, 7, &bind(0), false);
    commit(&mut r, 8, split());
    let late = Probe {
        source: 20,
        ..c.clone()
    };
    assert_eq!(r.observe(&old, late.clone()), Err(Reject::StaleRegistry));
    assert_eq!(
        r.register(7, bind(0), &[r.targets[0].clone()], c.clone()),
        Err(Reject::Duplicate)
    );
    r.restore(&image).unwrap();
    let new = r.register(7, bind(0), &[r.targets[0].clone()], c).unwrap();
    for source in 1..=3 {
        assert_eq!(
            r.observe(
                &old,
                Probe {
                    source,
                    ..late.clone()
                }
            ),
            Err(Reject::Generation)
        );
    }
    assert_eq!(r.prepare(7), Err(Reject::Unqualified));
    assert_ne!(old, new);
}

#[test]
fn an_irrelevant_control_cannot_pass_on_a_tie() {
    let mut r = registry();
    let c = Probe {
        source: 4,
        expected: split().preview(r.pool()).unwrap(),
    };
    let t = r
        .register(1, bind(0), &[r.targets()[0].clone()], c.clone())
        .unwrap();
    for source in 1..=3 {
        r.observe(
            &t,
            Probe {
                source,
                expected: bind(0).preview(r.pool()).unwrap(),
            },
        )
        .unwrap();
    }
    let p = r.prepare(1).unwrap();
    rejected(
        &mut r,
        &p,
        &bind(0),
        &c,
        Reject::Gate(BooleanCommitDecision::RejectHoldout),
    );
}

#[test]
fn historical_gate_accepts_unobserved_candidate_but_overlay_refuses() {
    let mut r = registry();
    let m = split();
    let expected = m.preview(r.pool()).unwrap();
    let c = Probe {
        source: 4,
        expected,
    };
    let mut baseline = r.pool().clone();
    let forged = Candidate {
        proposal_id: 7,
        mutation: m.clone(),
        observations: 0,
        confidence_ppm: 0,
    };
    assert!(
        commit_structural_candidate(
            &mut baseline,
            &forged,
            BooleanCommitPolicy::default(),
            |a| Ok::<_, ()>(c.loss(a)),
            |a| Ok(c.loss(a))
        )
        .unwrap()
        .committed
    );
    r.register(7, m, &[r.targets()[0].clone()], c).unwrap();
    assert_eq!(r.prepare(7), Err(Reject::Unqualified));
    assert_ne!(r.pool(), &baseline);
}

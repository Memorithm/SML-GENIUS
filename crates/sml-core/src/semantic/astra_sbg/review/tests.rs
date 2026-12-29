use super::*;
type C = Controller<8>;
fn bits(i: usize) -> Bits<8> {
    Bits::from_set_indices(&[i]).unwrap()
}
fn state() -> State<8> {
    State::zeroed().unwrap()
}
fn p(edits: Vec<Edit<8>>, pending: &[u64]) -> Proposal<8> {
    Proposal {
        after: origin(),
        source: 7,
        edits,
        pending: pending.iter().copied().collect(),
        expressions: 1,
        tree_ops: 0,
    }
}
fn origin() -> Meaning {
    Meaning {
        interpretation: 123,
        frame: 1,
    }
}
fn controller(plan: Vec<Proposal<8>>, limit: u32) -> C {
    C::new(state(), origin(), [9].into(), [7].into(), plan, limit).unwrap()
}
fn exam(
    c: &C,
    before: State<8>,
    predicted: State<8>,
    pending: &[u64],
    finding: Finding,
) -> Exam<8> {
    Exam {
        prior: c.current.seen.last().unwrap().meaning.clone(),
        prior_pending: c.current.seen.last().unwrap().pending.clone(),
        proposal: c
            .proposal(c.current.session.depth() as usize)
            .unwrap()
            .clone(),
        before,
        predicted,
        pending: pending.iter().copied().collect(),
        finding,
    }
}
fn noop(pending: &[u64]) -> Proposal<8> {
    p(vec![Edit::RequestAlternative], pending)
}

#[test]
fn unchanged_fields_with_new_open_distinction_veto_then_exam_resolves() {
    let mut c = controller(vec![noop(&[8]), noop(&[])], 2);
    assert_eq!(
        c.advance(Some(&exam(&c, state(), state(), &[8], Finding::Continue))),
        Status::Next
    );
    assert!(c.journal()[0].stability_blocked);
    assert!(c.journal()[0].stages[0].is_zero());
    assert_eq!(
        c.advance(Some(&exam(&c, state(), state(), &[], Finding::Resolved))),
        Status::ReviewedResolution
    );
    assert_eq!(c.spent().exams, 2);
}
#[test]
fn stability_without_clearance_never_resolves() {
    let mut c = controller(vec![noop(&[])], 1);
    assert_eq!(
        c.advance(Some(&exam(&c, state(), state(), &[], Finding::Continue))),
        Status::Abstain(Stop::Unresolved)
    );
    let mut c = controller(vec![noop(&[8])], 1);
    assert_eq!(
        c.advance(Some(&exam(&c, state(), state(), &[8], Finding::Resolved))),
        Status::Abstain(Stop::Disagreement)
    );
    assert_eq!(c.current.session.depth(), 0);
}
#[test]
fn cancelling_edits_are_logged_even_when_logical_identity_repeats() {
    let mut c = controller(
        vec![
            p(vec![Edit::Bind(bits(3)), Edit::Unbind(bits(3))], &[9]),
            noop(&[]),
        ],
        2,
    );
    assert_eq!(
        c.advance(Some(&exam(&c, state(), state(), &[9], Finding::Continue))),
        Status::Abstain(Stop::Cycle)
    );
    assert_eq!(c.journal()[0].stages.len(), 2);
    assert!(c.journal()[0].stages.iter().all(|d| d.value == 1));
    assert!(c.current.session.inner().stages.is_empty());
    assert_eq!(c.current.session.depth(), 0);
    assert_eq!(c.current.session.trace(), &[]);
}
#[test]
fn full_cycle_across_revisions_cannot_bypass_canonical_check() {
    let mut c = controller(
        vec![
            p(vec![Edit::Bind(bits(3))], &[9]),
            p(vec![Edit::Unbind(bits(3))], &[9]),
        ],
        2,
    );
    let mut b = state();
    b.value = bits(3);
    assert_eq!(
        c.advance(Some(&exam(&c, state(), b.clone(), &[9], Finding::Continue))),
        Status::Next
    );
    assert_eq!(
        c.advance(Some(&exam(&c, b.clone(), state(), &[9], Finding::Continue))),
        Status::Abstain(Stop::Cycle)
    );
    assert_eq!(c.state(), &b);
    assert_eq!(c.current.session.depth(), 1);
}
#[test]
fn provenance_missing_exam_disagreement_and_rejection_are_atomic() {
    for reason in [
        Stop::Provenance,
        Stop::MissingExam,
        Stop::Disagreement,
        Stop::Insufficient,
    ] {
        let mut action = p(vec![Edit::Project(bits(1))], &[]);
        if reason == Stop::Provenance {
            action.source = 19;
        }
        let mut c = controller(vec![action], 1);
        let mut b = state();
        b.meaning_mask = bits(1);
        let mut e = exam(&c, state(), b, &[], Finding::Insufficient);
        if reason == Stop::Disagreement {
            e.predicted = state();
        }
        let outcome = c.advance((reason != Stop::MissingExam).then_some(&e));
        assert_eq!(outcome, Status::Abstain(reason));
        assert_eq!(c.state(), &state());
        assert_eq!(c.spent().cycles, 1);
        assert_eq!(
            c.spent().exams,
            u32::from(matches!(reason, Stop::Disagreement | Stop::Insufficient))
        );
        assert_eq!(c.journal()[0].stages[0].meaning_mask, 1);
        assert_eq!(c.current.session.depth(), 0);
    }
}
#[test]
fn deterministic_replay_spends_again_never_restores_counters() {
    let plan = vec![noop(&[8]), noop(&[])];
    let mut c = controller(plan.clone(), 2);
    let initial = c.checkpoint();
    assert_eq!(
        c.resume(&controller(plan, 2).checkpoint()),
        Err(Stop::ForeignCheckpoint)
    );
    let e = exam(&c, state(), state(), &[8], Finding::Continue);
    assert_eq!(c.advance(Some(&e)), Status::Next);
    let once = c.current.session.trace().to_vec();
    c.resume(&initial).unwrap();
    assert_eq!(c.advance(Some(&e)), Status::Next);
    assert_eq!(c.current.session.trace(), once);
    assert_eq!(c.spent().cycles, 2);
    assert_eq!(c.journal().len(), 2);
    c.resume(&initial).unwrap();
    assert_eq!(c.advance(Some(&e)), Status::Abstain(Stop::Budget));
    assert_eq!(c.spent().exams, 2);
}
#[test]
fn source_expression_candidate_and_tree_caps_are_global() {
    assert!(matches!(
        C::new(
            state(),
            origin(),
            [9].into(),
            (0..17).collect(),
            vec![noop(&[])],
            20
        ),
        Err(Stop::InvalidPlan)
    ));
    for (expressions, tree_ops, n) in [(2048, 0, 1), (0, 3, 1), (0, 0, 12)] {
        let mut proposal = noop(&[]);
        proposal.expressions = expressions;
        proposal.tree_ops = tree_ops;
        let mut c = controller(vec![proposal], 20);
        let start = c.checkpoint();
        for _ in 0..n {
            assert_eq!(c.advance(None), Status::Abstain(Stop::MissingExam));
            c.resume(&start).unwrap();
        }
        assert_eq!(c.advance(None), Status::Abstain(Stop::Budget));
        assert_eq!(c.spent().candidates, n);
    }
}
#[test]
fn same_projection_is_not_the_same_interpretation_and_exam_cannot_be_substituted() {
    let mut next = noop(&[9]);
    next.after.interpretation = 124;
    let mut c = controller(vec![next, noop(&[])], 2);
    let e = exam(&c, state(), state(), &[9], Finding::Continue);
    assert_eq!(c.advance(Some(&e)), Status::Next);
    let mut wrong = exam(&c, state(), state(), &[], Finding::Resolved);
    wrong.proposal.edits = vec![Edit::Bind(bits(0)), Edit::Unbind(bits(0))];
    assert_eq!(c.advance(Some(&wrong)), Status::Abstain(Stop::Disagreement));
    assert_eq!(c.current.session.depth(), 1);
}

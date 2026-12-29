use sml_tutor::episodic::operations::extended::ir::characterization::{
    analogy::train,
    grounded_problem::{GroundedScalar, ScalarSource},
    grounded_program::{GroundedProgram, Op, ProgramNode},
    problem::Evidence,
    synthesis::WeakDocument,
};
fn number(p: &str, x: &str) -> ProgramNode {
    let start = p.find(x).unwrap();
    ProgramNode::Source {
        scalar: GroundedScalar {
            source: ScalarSource::Number {
                number: Evidence {
                    question: false,
                    start,
                    end: start + x.len(),
                },
            },
            negate: false,
        },
    }
}
#[test]
fn analogue_reuses_structure_not_source_values() {
    let p = "Mara had 3 tokens and found 4 tokens.";
    let q = "How many tokens in total?";
    let d = WeakDocument {
        question: q.into(),
        passage: p.into(),
        program: GroundedProgram {
            french: false,
            nodes: vec![
                number(p, "3"),
                number(p, "4"),
                ProgramNode::Binary {
                    op: Op::Add,
                    left: 0,
                    right: 1,
                },
            ],
            root: 2,
        },
    };
    let memory = train(&[d]);
    assert_eq!(memory.receipt.retained, 1);
    let new = "Ivo had 8 tokens and found 9 tokens.";
    let r = memory.propose(q, new);
    assert!(!r.admissible);
    assert_eq!(r.proposals.len(), 1);
    let z = &r.proposals[0];
    assert_eq!(z.certificate.values[z.program.root].value, "17");
    z.program.verify(q, new, &z.certificate).unwrap();
    assert!(z.program.verify(q, p, &z.certificate).is_err());
}
#[test]
fn analogy_is_a_pipeline_proposal_not_an_answer() {
    use sml_tutor::episodic::operations::extended::ir::characterization::pipeline::{
        audit_with_memory, Status,
    };
    let p = "Mara had 3 tokens and found 4 tokens.";
    let q = "How many tokens in total?";
    let d = WeakDocument {
        question: q.into(),
        passage: p.into(),
        program: GroundedProgram {
            french: false,
            nodes: vec![
                number(p, "3"),
                number(p, "4"),
                ProgramNode::Binary {
                    op: Op::Add,
                    left: 0,
                    right: 1,
                },
            ],
            root: 2,
        },
    };
    let memory = train(&[d]);
    let r = audit_with_memory(
        q,
        "Ivo had 8 tokens and found 9 tokens.",
        &[],
        &[],
        false,
        &memory,
    );
    assert_eq!(r.stages[8].status, Status::Candidate);
    assert_eq!(r.analogical.unwrap().proposals.len(), 1);
    assert!(!r.admissible);
}

#[test]
fn reordered_binding_retains_operators_and_occurrences() {
    use sml_tutor::episodic::operations::extended::ir::characterization::analogy::train_role_aware;
    let p = "Ada had 10 apples and ate 3 apples.";
    let q = "How many apples are left?";
    let d = WeakDocument {
        question: q.into(),
        passage: p.into(),
        program: GroundedProgram {
            french: false,
            nodes: vec![
                number(p, "10"),
                number(p, "3"),
                ProgramNode::Binary {
                    op: Op::Sub,
                    left: 0,
                    right: 1,
                },
            ],
            root: 2,
        },
    };
    let old = train(std::slice::from_ref(&d));
    let new = train_role_aware(&[d]);
    let passage = "Mara ate 4 of the 15 apples she had.";
    let a = old.propose(q, passage);
    let b = new.propose(q, passage);
    assert!(a
        .proposals
        .iter()
        .all(|z| z.certificate.values[z.program.root].value != "11"));
    assert!(b
        .proposals
        .iter()
        .any(|z| z.certificate.values[z.program.root].value == "11"));
    assert!(!b.admissible);
}

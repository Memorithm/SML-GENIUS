use sml_tutor::episodic::operations::extended::ir::characterization::{
    grounded_problem::{GroundedScalar, ScalarSource},
    grounded_program::{GroundedProgram, Op, ProgramNode},
    problem::Evidence,
    semantic_transfer::verify_goal,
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
fn program(p: &str, a: &str, b: &str, op: Op) -> GroundedProgram {
    GroundedProgram {
        french: false,
        nodes: vec![
            number(p, a),
            number(p, b),
            ProgramNode::Binary {
                op,
                left: 0,
                right: 1,
            },
        ],
        root: 2,
    }
}
#[test]
fn transfer_direction_and_goal_are_independent_of_value() {
    let p = "Mara had 10 tokens. Ivo had 4 tokens. Mara gave 2 tokens to Ivo.";
    let q = "How many tokens does Mara have now?";
    let right = program(p, "10", "2", Op::Sub);
    let wrong = program(p, "10", "2", Op::Add);
    assert!(verify_goal(q, p, &right).unwrap().verified_goal);
    assert!(verify_goal(q, p, &wrong).is_err());
    assert!(verify_goal("How many tokens does Ivo have now?", p, &right).is_err());
    let total = program(p, "10", "4", Op::Add);
    let joint = "How many tokens do Mara and Ivo have now?";
    let receipt = verify_goal(joint, p, &total).unwrap();
    assert_eq!(receipt.reference_value, "14");
    assert!(!receipt.internal_relations_certified);
    let reverse = "Mara had 10 tokens. Ivo had 4 tokens. Ivo gave 2 tokens to Mara.";
    assert!(verify_goal(joint, reverse, &program(reverse, "10", "4", Op::Add)).is_ok());
    assert!(verify_goal(q, reverse, &program(reverse, "10", "2", Op::Sub)).is_err());
}
#[test]
fn identical_value_different_source_is_rejected() {
    let p = "Mara had 10 tokens. Ivo had 10 tokens. Mara gave 2 tokens to Ivo.";
    let q = "How many tokens does Mara have now?";
    let mut wrong = program(p, "10", "2", Op::Sub);
    if let ProgramNode::Source { scalar } = &mut wrong.nodes[0] {
        let start = p.rfind("10").unwrap();
        scalar.source = ScalarSource::Number {
            number: Evidence {
                question: false,
                start,
                end: start + 2,
            },
        }
    }
    assert_eq!(wrong.solve(q, p).unwrap().values[2].value, "8");
    assert!(verify_goal(q, p, &wrong).is_err());
}

#[test]
fn unresolved_singular_plural_must_not_certify_wrong_stock() {
    let q = "How many rings does Ada have now?";
    let p = "Ada had 5 rings. Ada gave 1 ring to Bea.";
    let wrong = GroundedProgram {
        french: false,
        nodes: vec![number(p, "5")],
        root: 0,
    };
    assert!(verify_goal(q, p, &wrong).is_err());
}
#[test]
fn possible_duplicate_transfer_must_not_certify_double_count() {
    let q = "How many rings does Ada have now?";
    let p = "Ada had 8 rings. Ada gave 3 rings to Bea. Bea received 3 rings from Ada.";
    let mut second = number(p, "3");
    if let ProgramNode::Source { scalar } = &mut second {
        let start = p.rfind('3').unwrap();
        scalar.source = ScalarSource::Number {
            number: Evidence {
                question: false,
                start,
                end: start + 1,
            },
        };
    }
    let wrong = GroundedProgram {
        french: false,
        nodes: vec![
            number(p, "8"),
            number(p, "3"),
            second,
            ProgramNode::Binary {
                op: Op::Sub,
                left: 0,
                right: 1,
            },
            ProgramNode::Binary {
                op: Op::Sub,
                left: 3,
                right: 2,
            },
        ],
        root: 4,
    };
    assert!(verify_goal(q, p, &wrong).is_err());
}

#[test]
fn mixed_script_owner_is_not_certified_as_distinct_account() {
    let q = "How many rings does Ada have now?";
    let p = "Ada had 5 rings. Bea gave 3 rings to Ad\u{0430}. Ada gave 2 rings to Bea.";
    assert!(verify_goal(q, p, &program(p, "5", "2", Op::Sub)).is_err());
}

#[test]
fn transfer_ordinal_with_competing_item_scope_is_ambiguous() {
    let q = "How many rings did Ada have after transfer 1?";
    let p = "Ada had 5 rings. Bea gave 2 marbles to Ada. Bea gave 3 rings to Ada.";
    let global = GroundedProgram {
        french: false,
        nodes: vec![number(p, "5")],
        root: 0,
    };
    assert!(verify_goal(q, p, &global).is_err());
    assert!(verify_goal(q, p, &program(p, "5", "3", Op::Add)).is_err());
    let q = "How many rings does Ada have now?";
    assert_eq!(
        verify_goal(q, p, &program(p, "5", "3", Op::Add))
            .unwrap()
            .reference_value,
        "8"
    );
}

#[test]
fn contrast_refutes_same_value_wrong_owner_and_preserves_unknown() {
    use sml_tutor::episodic::operations::extended::ir::characterization::contrast::{
        goal, Side, Verdict,
    };
    let p = "Ada had 10 rings. Bea had 4 rings. Ada gave 3 rings to Bea.";
    let q = "How many rings does Ada have now?";
    let a = program(p, "10", "3", Op::Sub);
    let b = program(p, "4", "3", Op::Add);
    assert_eq!(a.solve(q, p).unwrap().values[2].value, "7");
    assert_eq!(b.solve(q, p).unwrap().values[2].value, "7");
    let yes = goal(q, p, &a);
    let no = goal(q, p, &b);
    assert_eq!(
        (yes.positive, yes.negative, yes.verdict),
        (Side::Possible, Side::Impossible, Verdict::Entailed)
    );
    assert_eq!(
        (no.positive, no.negative, no.verdict),
        (Side::Impossible, Side::Possible, Verdict::Refuted)
    );
    let unknown = goal("How many flowers were sold?", p, &a);
    assert_eq!(
        (unknown.positive, unknown.negative, unknown.verdict),
        (Side::Unknown, Side::Unknown, Verdict::Incomplete)
    );
    assert!(!yes.admissible && !no.admissible && !unknown.admissible);
}

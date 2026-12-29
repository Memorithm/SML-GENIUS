use sml_tutor::episodic::operations::extended::ir::characterization::{
    grounded_problem::{GroundedScalar, ScalarSource},
    grounded_program::{GroundedProgram, Op, ProgramNode},
    problem::{Evidence, ProblemError},
};
fn e(p: &str, x: &str) -> Evidence {
    let start = p.find(x).unwrap();
    Evidence {
        question: false,
        start,
        end: start + x.len(),
    }
}
fn node(s: ScalarSource) -> ProgramNode {
    ProgramNode::Source {
        scalar: GroundedScalar {
            source: s,
            negate: false,
        },
    }
}
#[test]
fn exact_typed_expression_and_mutation() {
    let q = "What is the area?";
    let p = "The sides are 3 meters and 4 meters.";
    let mut pr = GroundedProgram {
        french: false,
        nodes: vec![
            node(ScalarSource::Measure {
                number: e(p, "3"),
                unit: e(p, "meters"),
            }),
            node(ScalarSource::Measure {
                number: e(p, "4"),
                unit: Evidence {
                    question: false,
                    start: p.rfind("meters").unwrap(),
                    end: p.rfind("meters").unwrap() + 6,
                },
            }),
            ProgramNode::Binary {
                op: Op::Mul,
                left: 0,
                right: 1,
            },
        ],
        root: 2,
    };
    let cert = pr.solve(q, p).unwrap();
    assert_eq!(cert.values[2].value, "12");
    assert_eq!(cert.values[2].dimension, vec![("length".into(), 2)]);
    pr.verify(q, p, &cert).unwrap();
    let mut bad = cert.clone();
    bad.values[2].value = "13".into();
    assert_eq!(pr.verify(q, p, &bad), Err(ProblemError::Certificate));
    pr.nodes[2] = ProgramNode::Binary {
        op: Op::Add,
        left: 0,
        right: 1,
    };
    assert_eq!(pr.verify(q, p, &cert), Err(ProblemError::Certificate));
}
#[test]
fn typed_dimension_mismatch_and_division_zero() {
    let q = "What is the result?";
    let p = "3 meters and 4 hours.";
    let h = GroundedProgram {
        french: false,
        nodes: vec![
            node(ScalarSource::Measure {
                number: e(p, "3"),
                unit: e(p, "meters"),
            }),
            node(ScalarSource::Measure {
                number: e(p, "4"),
                unit: e(p, "hours"),
            }),
            ProgramNode::Binary {
                op: Op::Add,
                left: 0,
                right: 1,
            },
        ],
        root: 2,
    };
    assert_eq!(h.solve(q, p), Err(ProblemError::Dimension));
    let z = GroundedProgram {
        french: false,
        nodes: vec![
            node(ScalarSource::One {}),
            node(ScalarSource::Zero {}),
            ProgramNode::Binary {
                op: Op::Div,
                left: 0,
                right: 1,
            },
        ],
        root: 2,
    };
    assert_eq!(z.solve(q, p), Err(ProblemError::Arithmetic));
}
#[test]
fn exact_fraction_wire_and_unused_source_refusal() {
    let q = "How much?";
    let p = "The values are 1 and 3.";
    let a = GroundedProgram {
        french: false,
        nodes: vec![
            node(ScalarSource::Number { number: e(p, "1") }),
            node(ScalarSource::Number { number: e(p, "3") }),
            ProgramNode::Binary {
                op: Op::Div,
                left: 0,
                right: 1,
            },
        ],
        root: 2,
    };
    let c = a.solve(q, p).unwrap();
    assert_eq!(c.values[2].value, "1/3");
    a.verify(q, p, &c).unwrap();
    let mut b = a;
    b.nodes.push(node(ScalarSource::Zero {}));
    assert_eq!(b.solve(q, p), Err(ProblemError::Shape));
}
#[test]
fn explicit_rate_cancels_the_matching_denominator_unit() {
    let q = "How much does it cost?";
    let p = "The price is 5 dollars per hour. The work takes 2 hours.";
    let rate = ScalarSource::Rate {
        number: e(p, "5"),
        unit: e(p, "dollars"),
        marker: e(p, "per"),
        denominator: e(p, "hour"),
    };
    let hours = ScalarSource::Measure {
        number: e(p, "2"),
        unit: e(p, "hours"),
    };
    let h = GroundedProgram {
        french: false,
        nodes: vec![
            node(rate),
            node(hours),
            ProgramNode::Binary {
                op: Op::Mul,
                left: 0,
                right: 1,
            },
        ],
        root: 2,
    };
    let c = h.solve(q, p).unwrap();
    assert_eq!(c.values[2].value, "10");
    assert_eq!(c.values[2].dimension, vec![("usd".into(), 1)]);
    h.verify(q, p, &c).unwrap();
}
#[test]
fn explicit_rate_per_item_keeps_the_count_dimension() {
    let q = "What is the price?";
    let p = "Tickets cost 5 dollars per ticket. There are 3 ticket.";
    let rate = ScalarSource::Rate {
        number: e(p, "5"),
        unit: e(p, "dollars"),
        marker: e(p, "per"),
        denominator: Evidence {
            question: false,
            start: p.find("per ticket").unwrap() + 4,
            end: p.find("per ticket").unwrap() + 10,
        },
    };
    let count = ScalarSource::Count {
        number: e(p, "3"),
        object: Evidence {
            question: false,
            start: p.rfind("ticket").unwrap(),
            end: p.rfind("ticket").unwrap() + 6,
        },
    };
    let h = GroundedProgram {
        french: false,
        nodes: vec![
            node(rate),
            node(count),
            ProgramNode::Binary {
                op: Op::Mul,
                left: 0,
                right: 1,
            },
        ],
        root: 2,
    };
    let c = h.solve(q, p).unwrap();
    assert_eq!(c.values[2].value, "15");
    assert_eq!(c.values[2].dimension, vec![("usd".into(), 1)]);
}
#[test]
fn exact_output_unit_contract_does_not_infer_incidental_units() {
    use sml_tutor::episodic::operations::extended::ir::characterization::output_unit::{
        target, verify,
    };
    let q = "How many centimeters is the rope?";
    let p = "The rope is 3 meters.";
    let h = GroundedProgram {
        french: false,
        nodes: vec![node(ScalarSource::Measure {
            number: e(p, "3"),
            unit: e(p, "meters"),
        })],
        root: 0,
    };
    let c = h.solve(q, p).unwrap();
    let r = verify(q, p, &h, &c).unwrap();
    assert_eq!(r.normalized_value, "300");
    assert!(!r.semantic_verified);
    assert!(target("How much money after 3 hours?").is_none());
    assert!(target("How many days and how many hours?").is_none());
    let wrong = "How many hours is the rope?";
    let c = h.solve(wrong, p).unwrap();
    assert_eq!(
        verify(wrong, p, &h, &c).unwrap_err(),
        ProblemError::Dimension
    );
}

#[test]
fn compound_fraction_source_exact_and_partial_rejected() {
    let q = "How much remains?";
    let p = "Four-fifths of the amount was spent; one fourth of another amount remains.";
    for (cue, expected) in [("Four-fifths", "4/5"), ("one fourth", "1/4")] {
        let g = GroundedProgram {
            french: false,
            nodes: vec![node(ScalarSource::RatioWord { word: e(p, cue) })],
            root: 0,
        };
        let c = g.solve(q, p).unwrap();
        assert_eq!(c.values[0].value, expected);
        g.verify(q, p, &c).unwrap();
    }
    let g = GroundedProgram {
        french: false,
        nodes: vec![node(ScalarSource::RatioWord {
            word: e(p, "fifths"),
        })],
        root: 0,
    };
    assert_eq!(g.solve(q, p), Err(ProblemError::Source));
    let p = "She spent one-half.";
    let g = GroundedProgram {
        french: false,
        nodes: vec![node(ScalarSource::RatioWord { word: e(p, "half") })],
        root: 0,
    };
    assert_eq!(g.solve(q, p), Err(ProblemError::Source));
}

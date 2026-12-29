use sml_tutor::episodic::operations::extended::ir::characterization::{
    grounded_problem::{
        GroundedProblem, GroundedRelation, GroundedScalar, GroundedTerm, ScalarSource,
    },
    grounded_program::ProgramNode,
    problem::{Domain, Evidence, Variable},
    symbolic_affine::emit,
};
fn e(p: &str, s: &str) -> Evidence {
    let start = p.find(s).unwrap();
    Evidence {
        question: false,
        start,
        end: start + s.len(),
    }
}
fn constant(source: ScalarSource, negate: bool) -> GroundedScalar {
    GroundedScalar { source, negate }
}
fn number(p: &str, s: &str, negate: bool) -> GroundedScalar {
    constant(ScalarSource::Number { number: e(p, s) }, negate)
}
fn term(variable: usize, coefficient: GroundedScalar) -> GroundedTerm {
    GroundedTerm {
        variable,
        coefficient,
    }
}
fn one(variable: usize, neg: bool) -> GroundedTerm {
    term(variable, constant(ScalarSource::One {}, neg))
}
fn row(terms: Vec<GroundedTerm>, constant: GroundedScalar, p: &str) -> GroundedRelation {
    GroundedRelation {
        terms,
        constant,
        evidence: vec![e(p, p)],
    }
}
fn problem(q: &str, r: Vec<GroundedRelation>, target: usize, n: usize) -> GroundedProblem {
    GroundedProblem {
        french: false,
        variables: (0..n)
            .map(|i| Variable {
                identity: format!("v{i}"),
                dimension: "scalar".into(),
                domain: Domain::Rational,
            })
            .collect(),
        relations: r,
        target,
        target_evidence: Evidence {
            question: true,
            start: 0,
            end: q.len(),
        },
    }
}
#[test]
fn source_dependent_coupled_total_without_a_handwritten_formula() {
    let q = "What is x?";
    let p = "The total is 340. x is 4 times y plus 10.";
    let h = problem(
        q,
        vec![
            row(
                vec![one(0, false), one(1, false)],
                number(p, "340", false),
                p,
            ),
            row(
                vec![
                    one(0, false),
                    term(
                        1,
                        constant(
                            ScalarSource::Number {
                                number: Evidence {
                                    question: false,
                                    start: p.find("4 times").unwrap(),
                                    end: p.find("4 times").unwrap() + 1,
                                },
                            },
                            true,
                        ),
                    ),
                ],
                number(p, "10", false),
                p,
            ),
        ],
        0,
        2,
    );
    // The first substring "4" in 340 is not a valid whole numeric occurrence.
    // Anchor the second quantity using its exact standalone span.

    let proof = h.solve(q, p).unwrap();
    let emitted = emit(&h, q, p, &proof).unwrap();
    assert_eq!(
        emitted.certificate.values[emitted.program.root].value,
        "274"
    );
    assert!(emitted.program.nodes.iter().any(|node| matches!(node,ProgramNode::Source{scalar} if scalar.source==h.relations[1].terms[1].coefficient.source)));
    assert!(!emitted.admissible);
    let mut y = h.clone();
    y.target = 1;
    let result = emit(&y, q, p, &y.solve(q, p).unwrap()).unwrap();
    assert_eq!(result.certificate.values[result.program.root].value, "66");
    let changed = p.replace("4 times", "3 times");
    assert!(emit(&h, q, &changed, &proof).is_err());
}
#[test]
fn three_coupled_relations_and_singular_refusal() {
    let q = "What is x?";
    let p = "Total 37. x is 2 times y plus 5. z is x minus 3.";
    let h = problem(
        q,
        vec![
            row(
                vec![one(0, false), one(1, false), one(2, false)],
                number(p, "37", false),
                p,
            ),
            row(
                vec![one(0, false), term(1, number(p, "2", true))],
                number(p, "5", false),
                p,
            ),
            row(vec![one(2, false), one(0, true)], number(p, "3", true), p),
        ],
        0,
        3,
    );
    let mut h = h;
    let start = p.find("3.").unwrap();
    h.relations[2].constant = constant(
        ScalarSource::Number {
            number: Evidence {
                question: false,
                start,
                end: start + 1,
            },
        },
        true,
    );
    let proof = h.solve(q, p).unwrap();
    let result = emit(&h, q, p, &proof).unwrap();
    assert_eq!(result.certificate.values[result.program.root].value, "17");
    let mut singular = h.clone();
    singular.relations[2] = singular.relations[1].clone();
    assert!(singular.solve(q, p).is_err());
    let mut shifted = h.clone();
    shifted.relations.swap(0, 2);
    let proof = shifted.solve(q, p).unwrap();
    let r = emit(&shifted, q, p, &proof).unwrap();
    assert_eq!(r.certificate.values[r.program.root].value, "17");
}

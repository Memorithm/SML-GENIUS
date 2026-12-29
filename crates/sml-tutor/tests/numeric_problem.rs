use sml_tutor::episodic::operations::extended::ir::characterization::problem::{
    Domain, Evidence, Problem, ProblemError, Relation, Term, Variable,
};

const Q: &str = "Find the target.";
const P: &str = "The supplied relations are independent of their solving order.";

fn problem(n: usize, target: usize, rows: &[(&[(usize, &str)], &str)]) -> Problem {
    Problem {
        variables: (0..n)
            .map(|i| Variable {
                identity: format!("quantity-{i}"),
                dimension: "count:object".into(),
                domain: Domain::Rational,
            })
            .collect(),
        target,
        target_evidence: Evidence {
            question: true,
            start: 0,
            end: Q.len(),
        },
        relations: rows
            .iter()
            .map(|(terms, rhs)| Relation {
                terms: terms
                    .iter()
                    .map(|(variable, coefficient)| Term {
                        variable: *variable,
                        coefficient: (*coefficient).into(),
                    })
                    .collect(),
                constant: (*rhs).into(),
                evidence: vec![Evidence {
                    question: false,
                    start: 0,
                    end: P.len(),
                }],
            })
            .collect(),
    }
}

#[test]
fn coupled_inverse_system_and_order_independence() {
    // x+y=41, y=3x+1; the target is y, not the first solved quantity.
    let mut p = problem(
        2,
        1,
        &[(&[(0, "1"), (1, "1")], "41"), (&[(0, "-3"), (1, "1")], "1")],
    );
    let c = p.solve(Q, P).unwrap();
    assert_eq!(c.value, "31");
    assert_eq!(c.assignment, ["10", "31"]);
    p.verify(Q, P, &c).unwrap();
    p.relations.reverse();
    let reversed = p.solve(Q, P).unwrap();
    assert_eq!(reversed.value, "31");
    assert_eq!(p.verify(Q, P, &c), Err(ProblemError::Certificate));
}

#[test]
fn goal_unique_even_when_unrelated_variables_free() {
    let p = problem(3, 0, &[(&[(0, "1")], "6"), (&[(1, "1"), (2, "1")], "10")]);
    let c = p.solve(Q, P).unwrap();
    assert_eq!(c.value, "6");
    p.verify(Q, P, &c).unwrap();
    let mut free = p;
    free.target = 1;
    assert_eq!(free.solve(Q, P), Err(ProblemError::Underdetermined));
}

#[test]
fn contradictions_even_on_unrelated_branch_are_not_answers() {
    let p = problem(
        2,
        0,
        &[(&[(0, "1")], "6"), (&[(1, "1")], "7"), (&[(1, "1")], "8")],
    );
    assert_eq!(p.solve(Q, P), Err(ProblemError::Inconsistent));
}

#[test]
fn rational_inverse_and_domain_refusal() {
    let mut p = problem(1, 0, &[(&[(0, "3")], "2")]);
    assert_eq!(p.solve(Q, P).unwrap().value, "2/3");
    p.variables[0].domain = Domain::NonnegativeInteger;
    assert_eq!(p.solve(Q, P), Err(ProblemError::Domain));
}

#[test]
fn certificate_mutations_and_span_errors_fail_closed() {
    let p = problem(2, 0, &[(&[(0, "1"), (1, "1")], "6"), (&[(1, "1")], "2")]);
    let c = p.solve(Q, P).unwrap();
    assert_eq!(c.value, "4");
    let mut invalid = c.clone();
    invalid.value = "5".into();
    assert_eq!(p.verify(Q, P, &invalid), Err(ProblemError::Certificate));
    let mut invalid = c.clone();
    invalid.assignment[1] = "3".into();
    assert_eq!(p.verify(Q, P, &invalid), Err(ProblemError::Certificate));
    let mut invalid = c;
    invalid.multipliers[0] = "0".into();
    assert_eq!(p.verify(Q, P, &invalid), Err(ProblemError::Certificate));
    let mut invalid = p;
    invalid.relations[0].evidence[0].end = P.len() + 1;
    assert_eq!(invalid.solve(Q, P), Err(ProblemError::Source));
}

#[test]
fn rejects_mismatched_dimension_and_duplicate_terms() {
    let mut p = problem(2, 0, &[(&[(0, "1"), (1, "1")], "6")]);
    p.variables[1].dimension = "duration".into();
    assert_eq!(p.solve(Q, P), Err(ProblemError::Dimension));
    p.variables[1].dimension = p.variables[0].dimension.clone();
    p.relations[0].terms[1].variable = 0;
    assert_eq!(p.solve(Q, P), Err(ProblemError::Shape));
}

#[test]
fn exhaustively_check_integer_linear_pairs() {
    // 49 integer choices and 8 coefficient choices; independent oracle
    // enumerates the bounded integer box and compares the unique target.
    for a in -3..=3 {
        for b in -3..=3 {
            for factor in -4..=4 {
                if factor == 1 {
                    continue;
                }
                let s = (a + b).to_string();
                let t = (factor * a + b).to_string();
                let f = factor.to_string();
                let rows = [
                    (&[(0, "1"), (1, "1")][..], s.as_str()),
                    (&[(0, f.as_str()), (1, "1")][..], t.as_str()),
                ];
                // coefficient zero is represented by the one-term equation.
                let one = [(1, "1")];
                let rows = if factor == 0 {
                    [rows[0], (&one[..], t.as_str())]
                } else {
                    rows
                };
                let p = problem(2, 0, &rows);
                let mut oracle = Vec::new();
                for x in -3..=3 {
                    for y in -3..=3 {
                        if x + y == a + b && factor * x + y == factor * a + b {
                            oracle.push(x);
                        }
                    }
                }
                assert_eq!(oracle, [a]);
                let c = p.solve(Q, P).unwrap();
                assert_eq!(c.value, a.to_string());
                p.verify(Q, P, &c).unwrap();
            }
        }
    }
}

#[test]
fn certificate_binds_exact_problem_and_source_bytes() {
    let mut p = problem(1, 0, &[(&[(0, "1")], "6")]);
    let c = p.solve(Q, P).unwrap();
    assert_eq!(
        p.verify("Find the number.", P, &c),
        Err(ProblemError::Certificate)
    );
    let changed = P.replace("relations", "equations");
    assert_eq!(p.verify(Q, &changed, &c), Err(ProblemError::Certificate));
    p.relations[0].constant = "7".into();
    assert_eq!(p.verify(Q, P, &c), Err(ProblemError::Certificate));
    assert_eq!(p.solve(Q, P).unwrap().value, "7");
}

#[test]
fn certificate_cannot_mix_independent_dimensions() {
    let mut p = problem(
        2,
        0,
        &[(&[(0, "1")], "6"), (&[(1, "1")], "7"), (&[(1, "1")], "7")],
    );
    p.variables[1].dimension = "duration".into();
    let mut c = p.solve(Q, P).unwrap();
    c.multipliers[1] = "1".into();
    c.multipliers[2] = "-1".into();
    assert_eq!(p.verify(Q, P, &c), Err(ProblemError::Dimension));
}

#[test]
fn partial_model_study_distinguishes_ambiguity_budget_and_inconsistency() {
    use sml_tutor::episodic::operations::extended::ir::characterization::problem::ModelStudy;
    let p = problem(2, 0, &[(&[(0, "1"), (1, "1")], "10")]);
    assert!(matches!(
        p.study_models(Q, P, 1),
        Ok(ModelStudy::Incomplete { checked_models: 1 })
    ));
    let ModelStudy::DistinctModels { first, second } = p.study_models(Q, P, 10).unwrap() else {
        panic!("expected two assignments")
    };
    assert_ne!(first.target_value, second.target_value);
    p.verify_model(Q, P, &first).unwrap();
    p.verify_model(Q, P, &second).unwrap();
    let mut forged = second;
    forged.target_value = "123".into();
    assert_eq!(
        p.verify_model(Q, P, &forged),
        Err(ProblemError::Certificate)
    );
    let p = problem(1, 0, &[(&[(0, "1")], "6"), (&[(0, "1")], "7")]);
    let ModelStudy::InconsistentSystem { proof } = p.study_models(Q, P, 0).unwrap() else {
        panic!("expected contradiction proof")
    };
    p.verify_contradiction(Q, P, &proof).unwrap();
    let mut forged = proof;
    forged.multipliers[0] = "0".into();
    assert_eq!(
        p.verify_contradiction(Q, P, &forged),
        Err(ProblemError::Certificate)
    );
    let p = problem(1, 0, &[(&[(0, "1")], "6")]);
    let ModelStudy::UniqueWithinSystem { proof } = p.study_models(Q, P, 0).unwrap() else {
        panic!("expected algebraic proof")
    };
    p.verify(Q, P, &proof).unwrap();
}
#[test]
fn nonnegative_domain_failure_is_not_a_proof_of_impossibility() {
    use sml_tutor::episodic::operations::extended::ir::characterization::problem::ModelStudy;
    let mut p = problem(2, 0, &[(&[(0, "1"), (1, "1")], "-7")]);
    for v in &mut p.variables {
        v.domain = Domain::NonnegativeInteger;
    }
    assert!(matches!(
        p.study_models(Q, P, 10),
        Ok(ModelStudy::Incomplete { .. })
    ));
    let mut p = problem(1, 0, &[(&[(0, "1")], "-7")]);
    p.variables[0].domain = Domain::NonnegativeInteger;
    let ModelStudy::InconsistentDomain { proof } = p.study_models(Q, P, 0).unwrap() else {
        panic!("forced negative quantity")
    };
    p.verify_domain_contradiction(Q, P, &proof).unwrap();
    let mut bad = proof;
    bad.value = "-8".into();
    assert_eq!(
        p.verify_domain_contradiction(Q, P, &bad),
        Err(ProblemError::Certificate)
    );
}

#[test]
fn find_feasible_model_when_zero_free_assignment_fails() {
    use sml_tutor::episodic::operations::extended::ir::characterization::problem::ModelStudy;
    let mut p = problem(3, 0, &[(&[(0, "1")], "6"), (&[(1, "1"), (2, "-1")], "-2")]);
    for v in &mut p.variables {
        v.domain = Domain::NonnegativeInteger;
    }
    assert_eq!(p.solve(Q, P), Err(ProblemError::Domain));
    let ModelStudy::UniqueWithinSystem { proof } = p.study_models(Q, P, 10).unwrap() else {
        panic!("expected feasible alternative")
    };
    assert_eq!(proof.value, "6");
    p.verify(Q, P, &proof).unwrap();
}

#[test]
fn long_exact_decimal_certificate_roundtrips_as_fraction() {
    let q = "What is x?";
    let p = "524288 times x is 1.";
    let g = Problem {
        variables: vec![Variable {
            identity: "x".into(),
            dimension: "scalar".into(),
            domain: Domain::Rational,
        }],
        relations: vec![Relation {
            terms: vec![Term {
                variable: 0,
                coefficient: "524288".into(),
            }],
            constant: "1".into(),
            evidence: vec![Evidence {
                question: false,
                start: 0,
                end: p.len(),
            }],
        }],
        target: 0,
        target_evidence: Evidence {
            question: true,
            start: 0,
            end: q.len(),
        },
    };
    let cert = g.solve(q, p).unwrap();
    assert_eq!(cert.value, "1/524288");
    g.verify(q, p, &cert).unwrap();
}

#[test]
fn coupled_free_variables_find_two_valid_models() {
    use sml_tutor::episodic::operations::extended::ir::characterization::problem::ModelStudy;
    let mut g = problem(
        4,
        2,
        &[
            (&[(0, "1"), (2, "-1"), (3, "1")], "0"),
            (&[(1, "1"), (2, "1"), (3, "-1")], "0"),
        ],
    );
    for v in &mut g.variables {
        v.domain = Domain::NonnegativeInteger;
    }
    assert!(matches!(
        g.study_models(Q, P, 13),
        Ok(ModelStudy::Incomplete { checked_models: 13 })
    ));
    let ModelStudy::DistinctModels { first, second } = g.study_models(Q, P, 14).unwrap() else {
        panic!("paired nullspace direction not found")
    };
    assert_ne!(first.target_value, second.target_value);
    g.verify_model(Q, P, &first).unwrap();
    g.verify_model(Q, P, &second).unwrap();
}

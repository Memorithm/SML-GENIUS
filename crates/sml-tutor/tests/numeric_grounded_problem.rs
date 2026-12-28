use sml_tutor::episodic::operations::extended::ir::characterization::{
    grounded_problem::{
        GroundedProblem, GroundedRelation, GroundedScalar, GroundedTerm, ScalarSource,
    },
    problem::{Domain, Evidence, ProblemError, Variable},
};

fn e(s: &str, needle: &str, q: bool) -> Evidence {
    let start = s.find(needle).unwrap();
    Evidence {
        question: q,
        start,
        end: start + needle.len(),
    }
}
fn c(source: ScalarSource) -> GroundedScalar {
    GroundedScalar {
        source,
        negate: false,
    }
}
fn neg(source: ScalarSource) -> GroundedScalar {
    GroundedScalar {
        source,
        negate: true,
    }
}
fn term(variable: usize, coefficient: GroundedScalar) -> GroundedTerm {
    GroundedTerm {
        variable,
        coefficient,
    }
}
fn row(terms: Vec<GroundedTerm>, constant: GroundedScalar, evidence: Evidence) -> GroundedRelation {
    GroundedRelation {
        terms,
        constant,
        evidence: vec![evidence],
    }
}
fn p(q: &str, dimension: &str, relations: Vec<GroundedRelation>) -> GroundedProblem {
    GroundedProblem {
        french: false,
        variables: ["anchor", "target"]
            .iter()
            .map(|name| Variable {
                identity: (*name).into(),
                dimension: dimension.into(),
                domain: Domain::Rational,
            })
            .collect(),
        target: 1,
        target_evidence: e(q, q, true),
        relations,
    }
}
#[test]
fn count_ratio_and_exact_provenance_identity() {
    let q = "How many tokens does Ivo have?";
    let s = "Mara has 12 tokens. Ivo has twice as many. Orla has 12 tokens.";
    let count = ScalarSource::Count {
        number: e(s, "12", false),
        object: e(s, "tokens", false),
    };
    let r0 = row(
        vec![term(0, c(ScalarSource::One {}))],
        c(count),
        e(s, "Mara has 12 tokens", false),
    );
    let r1 = row(
        vec![
            term(1, c(ScalarSource::One {})),
            term(
                0,
                neg(ScalarSource::RatioWord {
                    word: e(s, "twice", false),
                }),
            ),
        ],
        c(ScalarSource::Zero {}),
        e(s, "Ivo has twice as many", false),
    );
    let g = p(q, "count:tokens", vec![r0, r1]);
    let certificate = g.solve(q, s).unwrap();
    assert_eq!(certificate.arithmetic.value, "24");
    g.verify(q, s, &certificate).unwrap();
    // Same magnitude at another entity is not the same source identity.
    let mut other = g;
    let n = s.rfind("12").unwrap();
    let o = s.rfind("tokens").unwrap();
    other.relations[0].constant = c(ScalarSource::Count {
        number: Evidence {
            question: false,
            start: n,
            end: n + 2,
        },
        object: Evidence {
            question: false,
            start: o,
            end: o + 6,
        },
    });
    assert_eq!(other.solve(q, s).unwrap().arithmetic.value, "24");
    assert_eq!(
        other.verify(q, s, &certificate),
        Err(ProblemError::Certificate)
    );
}
#[test]
fn cropped_digits_and_forged_unit_refused() {
    let q = "How many tokens?";
    let s = "There are 12 tokens.";
    let n = e(s, "12", false);
    let mut g = p(
        q,
        "count:tokens",
        vec![
            row(
                vec![term(0, c(ScalarSource::One {}))],
                c(ScalarSource::Count {
                    number: Evidence {
                        start: n.start + 1,
                        ..n
                    },
                    object: e(s, "tokens", false),
                }),
                e(s, s, false),
            ),
            row(
                vec![
                    term(1, c(ScalarSource::One {})),
                    term(0, c(ScalarSource::MinusOne {})),
                ],
                c(ScalarSource::Zero {}),
                e(s, s, false),
            ),
        ],
    );
    assert_eq!(g.solve(q, s), Err(ProblemError::Source));
    g.relations[0].constant = c(ScalarSource::Measure {
        number: n,
        unit: e(s, "tokens", false),
    });
    assert_eq!(g.solve(q, s), Err(ProblemError::Dimension));
}
#[test]
fn exact_percent_from_attached_marker() {
    let q = "What is the discount?";
    let s = "The price is 100 dollars and the discount is 25%.";
    let g = p(
        q,
        "usd",
        vec![
            row(
                vec![term(0, c(ScalarSource::One {}))],
                c(ScalarSource::Measure {
                    number: e(s, "100", false),
                    unit: e(s, "dollars", false),
                }),
                e(s, "100 dollars", false),
            ),
            row(
                vec![
                    term(1, c(ScalarSource::One {})),
                    term(
                        0,
                        neg(ScalarSource::Percent {
                            number: e(s, "25", false),
                            marker: e(s, "%", false),
                        }),
                    ),
                ],
                c(ScalarSource::Zero {}),
                e(s, "discount is 25%", false),
            ),
        ],
    );
    let cert = g.solve(q, s).unwrap();
    assert_eq!(cert.arithmetic.value, "25");
    g.verify(q, s, &cert).unwrap();
}
#[test]
fn unit_ratio_comes_from_closed_table() {
    let q = "How many pages in a week?";
    let s = "Read 20 pages per day.";
    let g = p(
        q,
        "count:pages",
        vec![
            row(
                vec![term(0, c(ScalarSource::One {}))],
                c(ScalarSource::Count {
                    number: e(s, "20", false),
                    object: e(s, "pages", false),
                }),
                e(s, s, false),
            ),
            row(
                vec![
                    term(1, c(ScalarSource::One {})),
                    term(
                        0,
                        neg(ScalarSource::UnitRatio {
                            from: e(q, "week", true),
                            to: e(s, "day", false),
                        }),
                    ),
                ],
                c(ScalarSource::Zero {}),
                e(q, q, true),
            ),
        ],
    );
    assert_eq!(g.solve(q, s).unwrap().arithmetic.value, "140");
    let mut reversed = g;
    reversed.relations[1].terms[1].coefficient = neg(ScalarSource::UnitRatio {
        from: e(s, "day", false),
        to: e(q, "week", true),
    });
    assert_eq!(reversed.solve(q, s).unwrap().arithmetic.value, "20/7");
    // Algebraic provenance cannot judge direction of the question.
}
#[test]
fn spelled_count_and_cross_currency_refusal() {
    let q = "How many pins?";
    let s = "Faye has eight pins.";
    let g = p(
        q,
        "count:pins",
        vec![
            row(
                vec![term(0, c(ScalarSource::One {}))],
                c(ScalarSource::Count {
                    number: e(s, "eight", false),
                    object: e(s, "pins", false),
                }),
                e(s, s, false),
            ),
            row(
                vec![
                    term(1, c(ScalarSource::One {})),
                    term(0, c(ScalarSource::MinusOne {})),
                ],
                c(ScalarSource::Zero {}),
                e(s, s, false),
            ),
        ],
    );
    assert_eq!(g.solve(q, s).unwrap().arithmetic.value, "8");
    let q = "How many dollars?";
    let s = "It costs 8 euros.";
    let bad = p(
        q,
        "usd",
        vec![
            row(
                vec![term(0, c(ScalarSource::One {}))],
                c(ScalarSource::Measure {
                    number: e(s, "8", false),
                    unit: e(s, "euros", false),
                }),
                e(s, s, false),
            ),
            row(
                vec![
                    term(1, c(ScalarSource::One {})),
                    term(0, c(ScalarSource::MinusOne {})),
                ],
                c(ScalarSource::Zero {}),
                e(s, s, false),
            ),
        ],
    );
    assert_eq!(bad.solve(q, s), Err(ProblemError::Dimension));
}

#[test]
fn raw_numeric_payload_cannot_replace_a_grounded_source() {
    // The source is not an envelope that can carry an arbitrary target value.
    let forged = r#"{"source":{"kind":"one","value":"999"},"negate":false}"#;
    assert!(serde_json::from_str::<GroundedScalar>(forged).is_err());
    let forged = r#"{"source":{"kind":"number","number":{"question":false,"start":0,"end":2},"value":"999"},"negate":false}"#;
    assert!(serde_json::from_str::<GroundedScalar>(forged).is_err());
}

#[test]
fn affine_projection_keeps_equal_values_and_rejects_rebinding() {
    use sml_tutor::episodic::operations::extended::ir::characterization::affine_projection::{
        derive, emit, verify,
    };
    let q = "How many beads does Mia have now?";
    let s = "Mia had 8 beads. Mia gave Leo 3 beads. Sol had 3 beads.";
    let initial = ScalarSource::Number {
        number: e(s, "8", false),
    };
    let transfer = ScalarSource::Number {
        number: e(s, "3", false),
    };
    let g = p(
        q,
        "scalar",
        vec![
            row(
                vec![term(0, c(ScalarSource::One {}))],
                c(initial),
                e(s, "Mia had 8 beads", false),
            ),
            row(
                vec![
                    term(1, c(ScalarSource::One {})),
                    term(0, c(ScalarSource::MinusOne {})),
                ],
                neg(transfer),
                e(s, "Mia gave Leo 3 beads", false),
            ),
        ],
    );
    let cert = g.solve(q, s).unwrap();
    let projection = derive(&g, q, s, &cert).unwrap();
    assert_eq!(projection.value, "5");
    assert_eq!(projection.weights.len(), 2);
    assert!(!projection.admissible);
    assert!(projection
        .weights
        .iter()
        .any(|w| w.source == transfer && w.coefficient == "-1"));
    verify(&g, q, s, &cert, &projection).unwrap();
    let exe = emit(&g, q, s, &cert, &projection).unwrap();
    assert_eq!(exe.certificate.values[exe.program.root].value, "5");
    assert!(!exe.admissible);
    let mut fake = projection.clone();
    let last = s.rfind('3').unwrap();
    fake.weights
        .iter_mut()
        .find(|w| w.source == transfer)
        .unwrap()
        .source = ScalarSource::Number {
        number: Evidence {
            question: false,
            start: last,
            end: last + 1,
        },
    };
    assert_eq!(
        verify(&g, q, s, &cert, &fake),
        Err(ProblemError::Certificate)
    );
}
#[test]
fn affine_projection_rejects_data_dependent_coefficients() {
    use sml_tutor::episodic::operations::extended::ir::characterization::affine_projection::derive;
    let q = "How many?";
    let s = "A has 12. B has twice as many.";
    let g = p(
        q,
        "scalar",
        vec![
            row(
                vec![term(0, c(ScalarSource::One {}))],
                c(ScalarSource::Number {
                    number: e(s, "12", false),
                }),
                e(s, "12", false),
            ),
            row(
                vec![
                    term(1, c(ScalarSource::One {})),
                    term(
                        0,
                        neg(ScalarSource::RatioWord {
                            word: e(s, "twice", false),
                        }),
                    ),
                ],
                c(ScalarSource::Zero {}),
                e(s, "twice", false),
            ),
        ],
    );
    let cert = g.solve(q, s).unwrap();
    assert_eq!(cert.arithmetic.value, "24");
    assert_eq!(derive(&g, q, s, &cert), Err(ProblemError::Shape));
}

#[test]
fn projection_keeps_redundant_source_in_feasibility_guard() {
    use sml_tutor::episodic::operations::extended::ir::characterization::affine_projection::{
        derive, verify,
    };
    let q = "How many?";
    let s = "First count 5. Second count 5.";
    let a = ScalarSource::Number {
        number: e(s, "5", false),
    };
    let last = s.rfind('5').unwrap();
    let b = ScalarSource::Number {
        number: Evidence {
            question: false,
            start: last,
            end: last + 1,
        },
    };
    let mut g = p(
        q,
        "scalar",
        vec![
            row(
                vec![term(1, c(ScalarSource::One {}))],
                c(a),
                e(s, "First count 5", false),
            ),
            row(
                vec![term(1, c(ScalarSource::One {}))],
                c(b),
                e(s, "Second count 5", false),
            ),
        ],
    );
    let cert = g.solve(q, s).unwrap();
    let projection = derive(&g, q, s, &cert).unwrap();
    assert_eq!(projection.weights.len(), 1);
    assert_eq!(projection.guard_sources.len(), 2);
    verify(&g, q, s, &cert, &projection).unwrap();
    let mut fake = projection.clone();
    fake.guard_sources.pop();
    assert_eq!(
        verify(&g, q, s, &cert, &fake),
        Err(ProblemError::Certificate)
    );
    let changed = "First count 5. Second count 6.";
    assert_eq!(g.solve(q, changed), Err(ProblemError::Inconsistent));
    g.relations.reverse();
    let cert = g.solve(q, s).unwrap();
    let again = derive(&g, q, s, &cert).unwrap();
    assert_eq!(again.guard_sources, projection.guard_sources);
    assert_eq!(again.value, projection.value);
}

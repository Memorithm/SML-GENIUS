use sml_tutor::episodic::operations::extended::ir::characterization::{
    grounded_problem::{
        GroundedProblem, GroundedRelation, GroundedScalar, GroundedTerm, ScalarSource,
    },
    pipeline::{audit, Stage, Status},
    problem::{Domain, Evidence, ProblemError, Variable},
};
fn e(text: &str, needle: &str, q: bool) -> Evidence {
    let start = text.find(needle).unwrap();
    Evidence {
        question: q,
        start,
        end: start + needle.len(),
    }
}
fn scalar(source: ScalarSource) -> GroundedScalar {
    GroundedScalar {
        source,
        negate: false,
    }
}
fn var(identity: &str) -> Variable {
    Variable {
        identity: identity.into(),
        dimension: "scalar".into(),
        domain: Domain::Rational,
    }
}
fn row(i: usize, k: GroundedScalar, spans: Vec<Evidence>) -> GroundedRelation {
    GroundedRelation {
        terms: vec![GroundedTerm {
            variable: i,
            coefficient: scalar(ScalarSource::One {}),
        }],
        constant: k,
        evidence: spans,
    }
}
fn fixture() -> (&'static str, &'static str, GroundedProblem) {
    let q = "What is the first quantity?";
    let p = "The first quantity is 12. The second quantity is 7.";
    let a = e(p, "12", false);
    let b = e(p, "7", false);
    (
        q,
        p,
        GroundedProblem {
            french: false,
            variables: vec![var("first"), var("second")],
            relations: vec![
                row(0, scalar(ScalarSource::Number { number: a }), vec![a]),
                row(1, scalar(ScalarSource::Number { number: b }), vec![b]),
            ],
            target: 0,
            target_evidence: e(q, q, true),
        },
    )
}
#[test]
fn thirteen_stages_do_not_admit_hypotheses() {
    let (q, p, h) = fixture();
    let r = audit(q, p, &[h]);
    assert_eq!(r.stages.len(), 13);
    assert!(!r.admissible);
    assert_eq!(r.stages[0].stage, Stage::Comprehension);
    assert_eq!(r.stages[10].stage, Stage::Execution);
    assert_eq!(r.stages[10].status, Status::Checked);
    assert_eq!(r.stages[11].status, Status::Candidate);
    assert_eq!(r.stages[12].status, Status::Blocked);
    let c = &r.hypotheses[0];
    assert_eq!(c.arithmetic.as_ref().unwrap().arithmetic.value, "12");
    assert_eq!(c.components.len(), 2);
    assert_eq!(c.components.iter().filter(|x| x.contains_target).count(), 1);
    assert!(c.source_scope_checked);
    assert!(matches!(c.model_study,Some(sml_tutor::episodic::operations::extended::ir::characterization::problem::ModelStudy::UniqueWithinSystem{..})));
}
#[test]
fn exact_arithmetic_does_not_authorize_wrong_source_scope() {
    let (q, p, mut h) = fixture();
    h.relations[0].evidence = vec![e(p, "7", false)];
    assert!(h.solve(q, p).is_ok());
    let r = audit(q, p, &[h]);
    assert!(!r.admissible);
    assert_eq!(r.hypotheses[0].error, Some(ProblemError::Source));
    assert!(r.hypotheses[0].arithmetic.is_none())
}
#[test]
fn disconnected_conflict_is_never_hidden() {
    let (q, p, mut h) = fixture();
    let a = e(p, "12", false);
    h.relations
        .push(row(1, scalar(ScalarSource::Number { number: a }), vec![a]));
    let r = audit(q, p, &[h]);
    assert_eq!(r.hypotheses[0].components.len(), 2);
    assert_eq!(r.hypotheses[0].error, Some(ProblemError::Inconsistent));
    assert!(!r.admissible)
}
#[test]
fn source_only_and_budget_are_fail_closed() {
    let (q, p, h) = fixture();
    let r = audit(q, p, &[]);
    assert_eq!(r.stages.len(), 13);
    assert!(r.source.is_some());
    assert!(r.hypotheses.is_empty());
    assert_eq!(r.stages[8].status, Status::Blocked);
    let b = audit(q, p, &vec![h; 9]);
    assert!(b.hypotheses.is_empty());
    assert_eq!(b.stages[8].reason, "hypothesis budget exceeded");
    assert!(!b.admissible);
    let malformed = audit("", p, &[]);
    assert!(malformed.source.is_none());
    assert!(!malformed.admissible)
}
#[test]
fn implicit_conversion_candidates_are_exact_but_not_selected() {
    let p="A person works 3 days, spends 5 dollars and owns 2 months of supplies. Another person spends 7 euros.";
    let q = "How many hours and weeks are involved?";
    let r = audit(q, p, &[]);
    let c = r.implicit_conversions.unwrap();
    assert!(c
        .candidates
        .iter()
        .any(|x| x.dimension == "time" && x.factor == "24"));
    assert!(c
        .candidates
        .iter()
        .any(|x| x.dimension == "time" && x.factor == "1/24"));
    assert!(c.candidates.iter().all(|x| x.dimension == "time"));
    assert!(!r.admissible);
}
#[test]
fn equal_values_never_merge_distinct_occurrences() {
    use sml_tutor::episodic::operations::extended::ir::characterization::ambiguity::AmbiguityKind;
    let r = audit(
        "How many tokens?",
        "Mara has 12 tokens. Ivo has 12 tokens.",
        &[],
    );
    let a = r.ambiguity.unwrap();
    assert!(a
        .links
        .iter()
        .any(|l| l.kind == AmbiguityKind::SameValueDistinctSource));
    assert_eq!(r.source.unwrap().candidates.len(), 2);
    assert!(!r.admissible);
}
#[test]
fn multiple_formalisms_share_the_trace_but_not_admission() {
    use sml_tutor::episodic::operations::extended::ir::characterization::{
        grounded_program::{GroundedProgram, ProgramNode},
        pipeline::audit_multi,
    };
    let (q, p, h) = fixture();
    let a = e(p, "12", false);
    let expression = GroundedProgram {
        french: false,
        nodes: vec![ProgramNode::Source {
            scalar: scalar(ScalarSource::Number { number: a }),
        }],
        root: 0,
    };
    let r = audit_multi(q, p, &[h], &[expression]);
    assert_eq!(r.hypotheses.len(), 1);
    assert_eq!(r.programs.len(), 1);
    assert!(r.programs[0].arithmetic.is_some());
    assert_eq!(r.stages[10].observations, 2);
    assert!(!r.admissible);
}
#[test]
fn native_synthesis_is_bounded_and_never_admits() {
    use sml_tutor::episodic::operations::extended::ir::characterization::pipeline::audit_research;
    let q = "How much altogether?";
    let p = "There are 3 tokens here and 4 tokens there.";
    let r = audit_research(q, p, &[], &[], true);
    let s = r.synthesis.unwrap();
    assert!(s.examined <= 2048);
    assert!(!s.admissible);
    assert!(!r.admissible);
    assert!(!s.proposals.is_empty());
    assert_eq!(r.stages[8].status, Status::Candidate);
    for z in &s.proposals {
        z.program.verify(q, p, &z.certificate).unwrap();
    }
    assert!(s
        .proposals
        .iter()
        .any(|x| x.certificate.values[x.program.root].value == "7"));
}
#[test]
fn explicit_rate_inventory_never_duplicates_source_quantity() {
    let p = "A worker earns 5 dollars per hour and works 2 hours.";
    let q = "How much does the worker earn?";
    let r = audit(q, p, &[]);
    assert_eq!(r.rate_hypotheses.len(), 1);
    assert_eq!(r.rate_hypotheses[0].dimension, "rate:usd/time");
    assert!(!r.admissible);
    assert_eq!(r.source.unwrap().candidates.len(), 2);
}
#[test]
fn question_target_retains_alternatives_and_explicit_units() {
    use sml_tutor::episodic::operations::extended::ir::characterization::goal_inventory::GoalRole;
    let r = audit(
        "How many tokens do Mara and Ivo have?",
        "Mara has 12 tokens. Ivo has 7 tokens.",
        &[],
    );
    let g = r.goal_inventory.unwrap();
    let owners = g
        .mentions
        .iter()
        .filter(|x| x.role == GoalRole::Owner)
        .count();
    assert!(owners >= 2);
    assert!(g.mentions.iter().any(|x| x.role == GoalRole::Item));
    assert!(!r.admissible);
    let x = audit("How many hours?", "A person worked 2 days.", &[]);
    assert!(x
        .goal_inventory
        .unwrap()
        .mentions
        .iter()
        .any(|m| m.role == GoalRole::Unit && m.unit_kind == Some("time")));
}
#[test]
fn narrow_semantic_arbitration_is_not_production_admission() {
    use sml_tutor::episodic::operations::extended::ir::characterization::{
        arbitration::Decision,
        grounded_program::{GroundedProgram, Op, ProgramNode},
        pipeline::audit_multi,
    };
    let p = "Mara had 10 tokens. Ivo had 4 tokens. Mara gave 2 tokens to Ivo.";
    let q = "How many tokens does Mara have now?";
    let n = |x| ProgramNode::Source {
        scalar: scalar(ScalarSource::Number {
            number: e(p, x, false),
        }),
    };
    let good = GroundedProgram {
        french: false,
        nodes: vec![
            n("10"),
            n("2"),
            ProgramNode::Binary {
                op: Op::Sub,
                left: 0,
                right: 1,
            },
        ],
        root: 2,
    };
    let wrong = GroundedProgram {
        french: false,
        nodes: vec![
            n("10"),
            n("2"),
            ProgramNode::Binary {
                op: Op::Add,
                left: 0,
                right: 1,
            },
        ],
        root: 2,
    };
    let r = audit_multi(q, p, &[], &[good, wrong.clone()]);
    assert_eq!(r.arbitration.decision, Decision::ReferenceConsensus);
    assert_eq!(r.arbitration.proposed_value.as_deref(), Some("8"));
    assert_eq!(r.arbitration.supporting_programs.len(), 1);
    assert!(!r.arbitration.admissible && !r.arbitration.learning_allowed && !r.admissible);
    let rejected = audit_multi(q, p, &[], &[wrong]);
    assert_eq!(rejected.arbitration.decision, Decision::NoVerifiedGoal);
    assert!(rejected.arbitration.proposed_value.is_none());
}
#[test]
fn event_graph_keeps_occurrences_and_goal_roles_separate() {
    use sml_tutor::episodic::operations::extended::ir::characterization::relation_graph::{
        EdgeRole, VertexRole,
    };
    let r = audit(
        "How many tokens do Mara and Ivo have?",
        "Mara has 12 tokens. Ivo has 12 tokens.",
        &[],
    );
    let g = r.source_graph.unwrap();
    assert!(!g.semantic_verified && !g.budget_exhausted && !r.admissible);
    let quantities: Vec<_> = g
        .vertices
        .iter()
        .filter(|v| v.role == VertexRole::Quantity)
        .collect();
    assert_eq!(quantities.len(), 2);
    assert_ne!(quantities[0].span, quantities[1].span);
    assert!(g
        .edges
        .iter()
        .any(|e| e.role == EdgeRole::GoalSourceCandidate));
    assert!(g.edges.iter().any(|e| e.role == EdgeRole::ObservedQuantity));
    assert_eq!(r.stages[5].status, Status::Candidate);
}
#[test]
fn learned_goal_hypotheses_are_optional_and_never_admit() {
    use sml_tutor::episodic::operations::extended::ir::characterization::{
        goal_dimension::{train, SourceDocument},
        pipeline::audit_with_goal_model,
    };
    let model = train(&[
        SourceDocument {
            question: "How many hours until she arrives?".into(),
            passage: "The trip takes 3 hours.".into(),
        },
        SourceDocument {
            question: "How many meters of rope are left?".into(),
            passage: "The rope measures 8 meters.".into(),
        },
    ]);
    let q = "How many hours?";
    let p = "The trip lasts 4 hours.";
    let default = audit(q, p, &[]);
    let guided = audit_with_goal_model(q, p, &model);
    assert!(default.goal_dimension.is_none());
    assert!(!guided.admissible);
    assert_eq!(guided.stages.len(), 13);
    let predicted = guided.goal_dimension.unwrap();
    assert!(!predicted.semantic_verified);
    assert_eq!(predicted.ranked.len(), 2);
    assert_eq!(guided.target_unit.unwrap().kind, "time");
    assert_eq!(guided.stages[4].status, Status::Candidate);
    assert_eq!(guided.stages[9].status, Status::Blocked);
    let empty = train(&[]);
    assert!(audit_with_goal_model(q, p, &empty).goal_dimension.is_none());
}

#[test]
fn hypothesized_transfer_never_eliminates_inverse_without_semantic_proof() {
    use sml_tutor::episodic::operations::extended::ir::characterization::relation_frames::{
        Direction, Kind,
    };
    let a = audit(
        "How many apples does Paul have now?",
        "Paul had 12 apples. Paul gave 5 apples to Lea.",
        &[],
    );
    let f = a.relation_frames.unwrap();
    let transfers: Vec<_> = f
        .frames
        .iter()
        .filter(|f| f.kind == Kind::Transfer)
        .collect();
    assert!(transfers
        .iter()
        .any(|f| f.direction == Direction::ActorToPeer && f.lexical_preference));
    assert!(transfers
        .iter()
        .any(|f| f.direction == Direction::PeerToActor && !f.lexical_preference));
    assert!(transfers.iter().all(|f| !f.semantic_verified));
    assert!(!a.admissible);
}
#[test]
fn external_budget_exhaustion_is_reported_without_claiming_no_relation() {
    let (q, p, h) = fixture();
    let r = audit(q, p, &vec![h; 9]);
    assert_eq!(r.supplied_hypotheses, 9);
    assert!(r.hypothesis_budget_exceeded);
    assert!(r.hypotheses.is_empty());
    assert!(!r.admissible);
}

#[test]
fn diverse_search_keeps_short_goal_linked_program_with_distractor() {
    use sml_tutor::episodic::operations::extended::ir::characterization::{
        grounded_problem::inventory,
        synthesis::{propose, propose_diverse},
    };
    let q = "How many apples does Ada have now?";
    let p = "Ada had 10 apples. Ada gave 3 apples to Bob. Carl has 5 apples.";
    let s = inventory(q, p).unwrap();
    let baseline = propose(q, p, &s);
    let diverse = propose_diverse(q, p, &s);
    let hit=|z:&sml_tutor::episodic::operations::extended::ir::characterization::synthesis::ProgramProposal|z.source_indices==[0,1]&&z.certificate.values[z.program.root].value=="7";
    assert!(!baseline.proposals.iter().any(hit));
    assert!(diverse.proposals.iter().any(hit));
    assert!(diverse.examined <= 2048);
    assert!(!diverse.admissible);
}
#[test]
fn event_ledger_compiles_opposing_transfer_models_without_admission() {
    use sml_tutor::episodic::operations::extended::ir::characterization::{
        event_ledger::LedgerStatus, problem::ModelStudy,
    };
    let q = "How many apples does Ada have now?";
    let p = "Ada had 10 apples. Ada gave 3 apples to Bob. Carl has 5 apples.";
    let r = audit(q, p, &[]);
    let l = r.event_ledger.unwrap();
    assert_eq!(l.status, LedgerStatus::CompiledCandidates);
    assert_eq!(l.events.len(), 2);
    assert_eq!(l.branches.len(), 2);
    let mut values = vec![];
    for b in l.branches {
        let projection = b.projection.as_ref().expect("structural affine projection");
        assert_eq!(projection.guard_sources.len(), 2);
        assert!(!projection.admissible);
        let Some(ModelStudy::UniqueWithinSystem { proof }) = b.study else {
            panic!("expected model")
        };
        values.push(proof.value.clone());
        b.problem
            .compile(q, p)
            .unwrap()
            .verify(q, p, &proof)
            .unwrap();
    }
    assert_eq!(values, ["7", "13"]);
    assert!(l.unused_observations.contains(&2));
    assert!(!l.admissible);
    assert!(!r.admissible);
}

#[test]
fn local_binding_distinguishes_clause_actor_and_direct_object() {
    let q = "How many apples does Lily have now?";
    let p="On Tuesday, Mike gave 10 apples to Lily. Corey gave Lily 3 apples. Lily received 2 apples from Mike.";
    let a = audit(q, p, &[]);
    let f = a.relation_frames.unwrap();
    let raw = |s: sml_tutor::episodic::operations::extended::ir::Span| &p[s.start..s.end];
    let pairs: Vec<_> = f
        .local_bindings
        .iter()
        .map(|b| (raw(b.actor), raw(b.predicate), raw(b.peer), raw(b.quantity)))
        .collect();
    assert_eq!(
        pairs,
        [
            ("Mike", "gave", "Lily", "10"),
            ("Corey", "gave", "Lily", "3"),
            ("Lily", "received", "Mike", "2")
        ]
    );
    assert!(f
        .local_bindings
        .iter()
        .all(|b| b.named_roles && !b.semantic_verified));
    assert!(!a.admissible);
}
#[test]
fn local_binding_does_not_resolve_pronoun_or_cross_punctuation() {
    let a = audit(
        "How many apples?",
        "She gave him 5 apples. Mike gave. 4 apples to Lily. Mike received 3 apples to Lily.",
        &[],
    );
    let f = a.relation_frames.unwrap();
    assert_eq!(f.local_bindings.len(), 1);
    assert!(!f.local_bindings[0].named_roles);
    assert!(!f.local_bindings[0].semantic_verified);
}

#[test]
fn goal_referents_do_not_depend_on_quantity_subject_extractor() {
    use sml_tutor::episodic::operations::extended::ir::characterization::goal_inventory::ReferentKind;
    let q = "How many apples does Lily have now?";
    let p = "On Tuesday, Mike gave Lily 3 apples.";
    let a = audit(q, p, &[]);
    let g = a.goal_inventory.unwrap();
    assert!(g
        .referents
        .iter()
        .any(|r| matches!(r.kind, ReferentKind::ExactCapitalizedMention)
            && r.source.is_some_and(|s| &p[s.start..s.end] == "Lily")));
    assert!(g.referents.iter().all(|r| !r.semantic_verified));
    assert!(!a.admissible);
}
#[test]
fn goal_pronoun_retains_two_antecedents_and_unknown() {
    use sml_tutor::episodic::operations::extended::ir::characterization::goal_inventory::ReferentKind;
    let p = "Mia had 8 apples. Bea gave Mia 2 apples.";
    let a = audit("How many apples does she have now?", p, &[]);
    let g = a.goal_inventory.unwrap();
    assert!(g
        .referents
        .iter()
        .any(|r| r.kind == ReferentKind::UnresolvedPronoun && r.source.is_none()));
    for name in ["Mia", "Bea"] {
        assert!(g
            .referents
            .iter()
            .any(|r| r.kind == ReferentKind::AntecedentCandidate
                && r.source.is_some_and(|s| &p[s.start..s.end] == name)));
    }
    assert!(g.referents.iter().all(|r| !r.semantic_verified));
    assert!(!a.admissible);
}

#[test]
fn predicate_first_ledger_retains_pronoun_and_ellipsis_as_hypotheses() {
    let q = "How many pebbles does Nara have now?";
    let p = "Nara had 15 pebbles. This week, she found 7 more and then lost 4.";
    let a = audit(q, p, &[]);
    let l = a.predicate_ledger.unwrap();
    assert_eq!(l.status, "compiled_candidates");
    assert_eq!(l.frames.len(), 3);
    assert_eq!(l.branches.len(), 4);
    assert!(l.assumptions.len() >= 3);
    assert_eq!(l.branches[0].projection.as_ref().unwrap().value, "18");
    let exe = l.branches[0]
        .executable
        .as_ref()
        .expect("signed projection produces native DAG");
    assert_eq!(exe.certificate.values[exe.program.root].value, "18");
    assert!(!exe.admissible);
    assert!(!l.admissible);
    assert!(!a.admissible);
}
#[test]
fn predicate_frame_exists_without_quantities_and_never_admits() {
    let a = audit(
        "How many apples does Ada have now?",
        "Ada had 5 apples. Ada lost apples.",
        &[],
    );
    let l = a.predicate_ledger.unwrap();
    assert_eq!(l.frames.len(), 2);
    assert!(l.frames[1].quantity_indices.is_empty());
    assert!(l.branches.is_empty());
    assert!(!l.admissible);
}

#[test]
fn goal_contract_separates_conditional_premise_and_final_ask() {
    use sml_tutor::episodic::operations::extended::ir::characterization::goal_contract::Kind;
    let q = "If Nara has 3 more stones than Theo, how many stones does Nara have now?";
    let a = audit(q, "Nara and Theo have 21 stones altogether.", &[]);
    let g = a.goal_contract.unwrap();
    let prefix = g.premise_prefix.unwrap();
    assert!(q[prefix.start..prefix.end].contains("3 more"));
    assert!(q[g.query.start..g.query.end].starts_with("how many"));
    let item = g.target_phrase.unwrap();
    assert_eq!(&q[item.start..item.end], "stones");
    assert!(g.kinds.contains(&Kind::Count));
    assert!(!g.semantic_verified);
    assert_eq!(
        a.predicate_ledger.unwrap().status,
        "question_premise_unresolved"
    );
    assert!(!a.admissible);
}

#[test]
fn coupled_total_program_keeps_source_multiplier() {
    let p = "Dana and Mira pick shells together and collect 26 shells total.";
    for (m, expect) in [(3, "20"), (5, "22")] {
        let q=format!("If Mira picked 2 more than {m} times the amount of shells that Dana picked, how many shells did Mira pick?");
        let a = audit(&q, p, &[]);
        let l = a
            .coupled_total
            .expect("two equations compiled from conditional and total");
        assert_eq!(l.proof.arithmetic.value, expect);
        assert_eq!(l.program_proof.values[l.program.root].value, expect);
        l.model.verify(&q, p, &l.proof).unwrap();
        l.program.verify(&q, p, &l.program_proof).unwrap();
        let generic = l.symbolic_program.as_ref().expect("generic affine program");
        generic.program.verify(&q, p, &generic.certificate).unwrap();
        assert_eq!(
            generic.certificate.values[generic.program.root].value,
            expect
        );
        assert!(!generic.admissible);
        let reference = l
            .closed_reference
            .as_ref()
            .expect("independent closed grammar agrees");
        assert_eq!(reference.reference_value, expect);
        assert!(reference.complete_within_fragment);
        assert!(!reference.admissible);
        assert!(!l.admissible);
        assert!(!a.admissible);
    }
}

#[test]
fn coupled_total_independent_witness_rejects_rebinding_and_changed_text() {
    use sml_tutor::episodic::operations::extended::ir::characterization::coupled_witness::verify;
    let q="If Mira picked 2 more than 3 times the amount of shells that Dana picked, how many shells did Mira pick?";
    let p = "Dana and Mira pick shells together and collect 26 shells total.";
    let mut l = audit(q, p, &[]).coupled_total.unwrap();
    assert!(verify(q, p, &l).is_some());
    assert!(verify(q, &p.replace("26", "28"), &l).is_none());
    std::mem::swap(&mut l.first, &mut l.second);
    assert!(verify(q, p, &l).is_none());
}

#[test]
fn feasible_nonzero_assignment_is_reused_by_pipeline() {
    let q = "What is the first quantity?";
    let p = "The first quantity is 6. The third exceeds the second by 2.";
    let six = e(p, "6", false);
    let two = e(p, "2", false);
    let h = GroundedProblem {
        french: false,
        variables: ["first", "second", "third"]
            .iter()
            .map(|name| Variable {
                identity: (*name).into(),
                dimension: "scalar".into(),
                domain: Domain::NonnegativeInteger,
            })
            .collect(),
        relations: vec![
            row(0, scalar(ScalarSource::Number { number: six }), vec![six]),
            GroundedRelation {
                terms: vec![
                    GroundedTerm {
                        variable: 1,
                        coefficient: scalar(ScalarSource::One {}),
                    },
                    GroundedTerm {
                        variable: 2,
                        coefficient: scalar(ScalarSource::MinusOne {}),
                    },
                ],
                constant: GroundedScalar {
                    source: ScalarSource::Number { number: two },
                    negate: true,
                },
                evidence: vec![two],
            },
        ],
        target: 0,
        target_evidence: e(q, q, true),
    };
    assert_eq!(h.solve(q, p), Err(ProblemError::Domain));
    let r = audit(q, p, std::slice::from_ref(&h));
    assert!(!r.admissible);
    let c = r.hypotheses[0].arithmetic.as_ref().unwrap();
    assert_eq!(c.arithmetic.value, "6");
    h.verify(q, p, c).unwrap();
}

#[test]
fn goal_dependencies_follow_participants_without_connecting_distractors() {
    let q = "How many rings does Ada have now?";
    let p = "Ada had 5 rings. Bea gave 3 rings to Ada. Bea had 8 rings. Cal had 12 rings.";
    let report = audit(q, p, &[]);
    let links = report.goal_dependencies.as_ref().unwrap();
    assert!(!links.semantic_verified);
    assert!(!report.admissible);
    let source = report.source.as_ref().unwrap();
    let value = |i: usize| {
        let s = source.candidates[i].observation.number;
        &p[s.start..s.end]
    };
    let mut seen = std::collections::BTreeSet::new();
    for c in &links.contexts {
        for path in &c.paths {
            seen.insert(value(path.observation));
        }
    }
    assert!(seen.contains("5"));
    assert!(seen.contains("3"));
    assert!(!seen.contains("12"));
}

#[test]
fn contrast_affine_proves_both_sides_without_guessing_on_unknown() {
    use sml_tutor::episodic::operations::extended::ir::characterization::contrast::{
        affine, Side, Verdict,
    };
    let (q, p, h) = fixture();
    let yes = affine(&h, q, p, "12", 32).unwrap();
    assert_eq!(
        (yes.positive, yes.negative, yes.verdict),
        (Side::Possible, Side::Impossible, Verdict::Entailed)
    );
    assert!(!yes.admissible);
    let no = affine(&h, q, p, "7", 32).unwrap();
    assert_eq!(
        (no.positive, no.negative, no.verdict),
        (Side::Impossible, Side::Possible, Verdict::Refuted)
    );
    let mut unconstrained = h.clone();
    unconstrained.relations.remove(0);
    let both = affine(&unconstrained, q, p, "0", 32).unwrap();
    assert_eq!(both.verdict, Verdict::Ambiguous);
    let third = affine(&unconstrained, q, p, "1000", 32).unwrap();
    assert_eq!(
        (third.positive, third.negative, third.verdict),
        (Side::Unknown, Side::Possible, Verdict::Incomplete)
    );
    let spent = affine(&unconstrained, q, p, "1000", 0).unwrap();
    assert_eq!(
        (spent.positive, spent.negative),
        (Side::Unknown, Side::Unknown)
    );
    let mut impossible = h;
    let seven = e(p, "7", false);
    impossible.relations.push(row(
        0,
        scalar(ScalarSource::Number { number: seven }),
        vec![seven],
    ));
    let neither = affine(&impossible, q, p, "12", 32).unwrap();
    assert_eq!(
        (neither.positive, neither.negative, neither.verdict),
        (Side::Impossible, Side::Impossible, Verdict::Inconsistent)
    );
}

#[test]
fn explicit_question_only_referent_is_preserved_instead_of_disappearing() {
    use sml_tutor::episodic::operations::extended::ir::characterization::goal_inventory::ReferentKind;
    let q = "Ada has twice as many apples as Bea. How many apples does Ada have?";
    let p = "Bea has 4 apples.";
    let report = audit(q, p, &[]);
    let inventory = report.goal_inventory.as_ref().unwrap();
    let goal = report.goal_contract.as_ref().unwrap();
    assert!(inventory.referents.iter().any(|r| r.kind
        == ReferentKind::QuestionAntecedentCandidate
        && r.source.is_some_and(|s| &q[s.start..s.end] == "Ada")
        && &q[r.question.start..r.question.end] == "Ada"
        && !r.semantic_verified));
    assert!(goal
        .unresolved_referents
        .iter()
        .any(|s| &q[s.start..s.end] == "Ada"));
    assert!(goal
        .query_referents
        .iter()
        .any(|s| &q[s.start..s.end] == "Ada"));
    assert!(goal.unresolved_referent);
    assert!(!report.admissible);
}

#[test]
fn multiowner_goal_retains_both_query_mentions() {
    let q = "How many rings do Ada and Bea have altogether?";
    let report = audit(q, "Ada had 5 rings. Bea had 4 rings.", &[]);
    let goal = report.goal_contract.as_ref().unwrap();
    for name in ["Ada", "Bea"] {
        assert!(goal
            .query_referents
            .iter()
            .any(|s| &q[s.start..s.end] == name));
    }
    assert!(!report.admissible);
}

#[test]
fn relational_features_retain_direction_without_changing_legacy_attributes() {
    use sml_tutor::episodic::operations::extended::ir::characterization::necessity::{
        diagnostic_features, diagnostic_relation_features,
    };
    let q = "How many rings does Ada have now?";
    let p1 = "Ada gave 3 rings to Bea.";
    let p2 = "Ada received 3 rings from Bea.";
    let a = diagnostic_relation_features(q, p1).unwrap();
    let b = diagnostic_relation_features(q, p2).unwrap();
    assert_eq!(
        a[0].attributes,
        diagnostic_features(q, p1).unwrap()[0].attributes
    );
    assert_eq!(
        b[0].attributes,
        diagnostic_features(q, p2).unwrap()[0].attributes
    );
    assert_eq!(a[0].role_attributes & 3, 3);
    assert_eq!(b[0].role_attributes & 3, 3);
    assert_eq!((a[0].role_attributes >> 12) & 3, 1);
    assert_eq!((b[0].role_attributes >> 12) & 3, 2);
}

#[test]
fn targeted_affine_claim_tests_positive_side_without_inventing_a_source_fact() {
    use sml_tutor::episodic::operations::extended::ir::characterization::contrast::{
        affine, affine_with_claim, Side, Verdict,
    };
    let q = "How many apples does Ada have?";
    for (p, total, expected) in [
        (
            "Ada and Bea have 5 apples altogether.",
            "5",
            Verdict::Ambiguous,
        ),
        (
            "Ada and Bea have 4 apples altogether.",
            "4",
            Verdict::Refuted,
        ),
    ] {
        let t = e(p, total, false);
        let mut a = var("Ada");
        a.domain = Domain::NonnegativeInteger;
        let mut b = var("Bea");
        b.domain = Domain::NonnegativeInteger;
        let h = GroundedProblem {
            french: false,
            variables: vec![a, b],
            relations: vec![GroundedRelation {
                terms: vec![
                    GroundedTerm {
                        variable: 0,
                        coefficient: scalar(ScalarSource::One {}),
                    },
                    GroundedTerm {
                        variable: 1,
                        coefficient: scalar(ScalarSource::One {}),
                    },
                ],
                constant: scalar(ScalarSource::Number { number: t }),
                evidence: vec![t],
            }],
            target: 0,
            target_evidence: e(q, q, true),
        };
        // The claim is not one of the first two witnessed target values;
        // use claim 3 or 5 only when the base study has not found it.
        let claim = if total == "5" { "3" } else { "5" };
        let legacy = affine(&h, q, p, claim, 32).unwrap();
        assert_eq!(legacy.verdict, Verdict::Incomplete);
        let claimed = affine_with_claim(&h, q, p, claim, 32).unwrap();
        assert_eq!(claimed.verdict, expected);
        assert!(claimed.claim_assumption.is_some());
        assert_eq!(claimed.negative, Side::Possible);
        assert_eq!(claimed.base_model_budget + claimed.claim_model_budget, 32);
        assert!(!claimed.admissible);
        if expected == Verdict::Ambiguous {
            h.compile(q, p)
                .unwrap()
                .verify_model(q, p, claimed.positive_witness_in_original.as_ref().unwrap())
                .unwrap();
        } else {
            assert!(claimed.positive_witness_in_original.is_none());
        }
        let no_budget = affine_with_claim(&h, q, p, claim, 0).unwrap();
        assert_eq!(no_budget.verdict, Verdict::Incomplete);
        assert!(no_budget.augmented_study.is_none());
        assert_eq!(h.relations.len(), 1);
    }
}

#[test]
fn comparative_clauses_compose_into_an_affine_program_without_oracle() {
    let p = "Ada and Bea have 16 rings combined. Ada has 4 more than twice as many rings as Bea.";
    for (q, expected) in [
        ("How many rings does Ada have?", "12"),
        ("How many rings does Bea have?", "4"),
    ] {
        let report = audit(q, p, &[]);
        let c = report.comparison_ledger.expect("two source-bound clauses");
        assert_eq!(c.proof.arithmetic.value, expected);
        c.model.verify(q, p, &c.proof).unwrap();
        assert!(!c.admissible && !c.semantic_verified);
        assert!(c.unresolved_clauses.is_empty());
    }
    let p = "Ada and Bea have 16 rings combined. Ada has 4 more than twice as many beads as Bea.";
    assert!(audit("How many rings does Ada have?", p, &[])
        .comparison_ledger
        .is_none());
}

#[test]
fn collective_pronoun_stays_a_hypothesis_even_when_arithmetic_is_unique() {
    let p="Ada and Bea sell shells at the market. Ada sold twice as many shells as Bea did. In total, they sold 18 shells.";
    let q = "How many shells did Ada sell?";
    let c = audit(q, p, &[])
        .comparison_ledger
        .expect("antecedent candidate");
    assert_eq!(c.proof.arithmetic.value, "12");
    assert!(c.collective_reference_hypothesis && !c.semantic_verified && !c.admissible);
    assert_eq!(c.unresolved_clauses.len(), 1);
}

#[test]
fn independent_comparison_reference_resolves_closed_group_and_rejects_mutations() {
    use sml_tutor::episodic::operations::extended::ir::characterization::{
        comparison_ledger::suggest, comparison_witness::verify,
    };
    let p = "Dora and Eva are selling shells at the market. Dora sold twice as many shells as Eva did. In total, they sold 21 shells.";
    let q = "How many shells did Dora sell?";
    let c = suggest(q, p).unwrap();
    let r = verify(q, p, &c).expect("closed antecedent, relation and goal");
    assert_eq!(r.reference_value, "14");
    assert!(r.group_reference_resolved && !r.admissible);
    assert!(audit(q, p, &[]).comparison_reference.is_some());
    let other_q = "How many shells did Eva sell?";
    assert_eq!(
        verify(other_q, p, &suggest(other_q, p).unwrap())
            .unwrap()
            .reference_value,
        "7"
    );
    assert!(verify(other_q, p, &c).is_none());
    for wrong in [
        p.replace("at the market", "but were not working together"),
        p.replace("Eva did", "Eva did yesterday"),
        p.replace("at the market", "at the market and bought 3 shells"),
        p.replace("Dora and Eva", "Dora and Fred"),
        p.replace("In total,", "Before that,"),
    ] {
        if let Some(h) = suggest(q, &wrong) {
            assert!(verify(q, &wrong, &h).is_none(), "{wrong}");
        }
        assert!(verify(q, &wrong, &c).is_none());
    }
}

#[test]
fn independent_comparison_reference_covers_direct_total_and_rejects_wrong_source() {
    use sml_tutor::episodic::operations::extended::ir::characterization::{
        comparison_ledger::suggest, comparison_witness::verify,
    };
    let p = "Dora and Eva have 16 rings combined. Dora has 4 more than twice as many rings as Eva.";
    let q = "How many rings does Dora have?";
    let c = suggest(q, p).unwrap();
    let r = verify(q, p, &c).unwrap();
    assert_eq!(r.reference_value, "12");
    assert!(!r.group_reference_resolved && !r.admissible);
    let mut changed = suggest(q, p).unwrap();
    changed.model.relations[1].terms.swap(0, 1);
    assert!(verify(q, p, &changed).is_none());
    let mut changed = suggest(q, p).unwrap();
    changed.program.program.root = 0;
    assert!(verify(q, p, &changed).is_none());
}

#[test]
fn reader_sbg_audit_preserves_competing_source_linked_roles() {
    let q = "How many apples does Paul have now?";
    let p = "Paul had 12 apples. Paul gave 5 apples to Lea.";
    let report = audit(q, p, &[]);
    let exact = report.relation_frames.as_ref().unwrap();
    let sketches = report.sbg_audit.as_ref().unwrap();
    assert_eq!(sketches.frame_candidates, exact.frames.len());
    assert_eq!(sketches.complete_transfers, 2);
    assert_eq!(
        sketches.complete_transfers + sketches.unsupported,
        exact.frames.len()
    );
    assert_eq!(sketches.distinct_exact_pairs, 1);
    assert_eq!(sketches.layouts.len(), 3);
    for layout in &sketches.layouts {
        assert_eq!(layout.projected, 2);
        assert_eq!(layout.rejected, 0);
        assert_eq!(layout.distinct_exact_pairs, 1);
    }
    assert_eq!(sketches.layouts[2].sketch_collisions, 0);
    assert_eq!(sketches.question_sha256, report.question_sha256);
    assert_eq!(sketches.passage_sha256, report.passage_sha256);
    assert!(!sketches.admissible && !report.admissible);
    assert!(exact.frames.iter().all(|f| !f.semantic_verified));
}

#[test]
fn local_role_audit_keeps_names_and_counter_readings_without_admission() {
    let q = "How many apples does Lily have now?";
    let p = "On Tuesday, Mike gave 10 apples to Lily. Corey gave Lily 3 apples. Lily received 2 apples from Mike.";
    let r = audit(q, p, &[]);
    let v = r.local_role_audit.unwrap();
    assert_eq!(v.local_bindings, 3);
    assert_eq!(v.named_bindings, 3);
    assert_eq!(v.local_projection.complete_transfers, 6);
    assert_eq!(v.local_projection.layouts[2].sketch_collisions, 0);
    for a in &v.receipts {
        let x = a.observed.unwrap();
        let y = a.opposite.unwrap();
        assert_eq!(x.from, y.to);
        assert_eq!(x.to, y.from);
        assert!(!a.semantic_verified);
    }
    let x = v.receipts[2].observed.unwrap();
    assert_eq!(&p[x.from.start..x.from.end], "Mike");
    assert_eq!(&p[x.to.start..x.to.end], "Lily");
    assert!(!v.admissible && !r.admissible);
}

#[test]
fn local_role_audit_does_not_invent_pronoun_identity() {
    let r = audit("How many apples?", "She gave him 5 apples.", &[]);
    let v = r.local_role_audit.unwrap();
    assert_eq!(v.local_bindings, 1);
    assert_eq!(v.named_bindings, 0);
    assert_eq!(v.local_projection.complete_transfers, 0);
    assert!(matches!(v.receipts[0].comparison,
        sml_tutor::episodic::operations::extended::ir::characterization::local_role_audit::Comparison::UnresolvedLocal));
    assert!(!v.admissible);
}

#[test]
fn local_role_audit_marks_relative_amount_and_preserves_possible_compound() {
    use sml_tutor::episodic::operations::extended::ir::characterization::local_role_audit::AmountScope;
    let p = "Nora gave Yves 4 more than Liam gave. Rosa gave Evan 3 toy trains.";
    let r = audit("How many trains does Evan have?", p, &[]);
    let v = r.local_role_audit.unwrap();
    let relative = v
        .receipts
        .iter()
        .find(|r| r.scope.amount == AmountScope::RelativeOrComparative)
        .unwrap();
    let marker = relative.scope.relative_marker.unwrap();
    assert_eq!(&p[marker.start..marker.end], "more");
    let compound = v
        .receipts
        .iter()
        .find_map(|r| r.scope.possible_item_extension)
        .unwrap();
    assert_eq!(&p[compound.start..compound.end], "toy trains");
    assert!(v.receipts.iter().all(|r| !r.semantic_verified));
    assert!(!v.admissible && !r.admissible);
}

#[test]
fn shadow_answer_has_independent_fragment_provenance_and_refuses_mutations() {
    use sml_tutor::episodic::operations::extended::ir::characterization::shadow_candidate::Status;
    for n in [2, 3, 7, 9, 13, 21, 30, 61, 97, 101, 128, 171] {
        let p = format!(
            "Dora and Eva have {} rings combined. Dora has twice as many rings as Eva.",
            3 * n
        );
        for (person, value) in [("Dora", 2 * n), ("Eva", n)] {
            let q = format!("How many rings does {person} have?");
            let r = audit(&q, &p, &[]);
            assert_eq!(r.shadow_answer.status, Status::CertifiedFragment);
            assert_eq!(r.shadow_answer.value, Some(value.to_string()));
            assert_eq!(r.shadow_answer.question_sha256, r.question_sha256);
            assert_eq!(r.shadow_answer.passage_sha256, r.passage_sha256);
            assert_eq!(r.shadow_answer.program_sha256.len(), 1);
            assert!(!r.shadow_answer.admissible && !r.admissible);
        }
        let wrong = p.replace("as Eva.", "as Eva did yesterday.");
        let r = audit("How many rings does Dora have?", &wrong, &[]);
        assert!(r.shadow_answer.value.is_none());
        let r = audit("How many coins does Dora have?", &p, &[]);
        assert!(r.shadow_answer.value.is_none());
    }
}

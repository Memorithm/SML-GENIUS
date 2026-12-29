use sml_tutor::episodic::operations::extended::ir::characterization::typed_flow;
#[test]
fn original_source_observations_and_unparsed_spans_survive() {
    let q = "How many pencils does Ada have now?";
    let p = "Ada has 5 boxes. Every box contains 3 pencils. On 3/4/2024 Bea bought 3 more pencils.";
    if let Some(report) = typed_flow::audit(q, p) {
        let j = serde_json::to_value(&report).unwrap();
        let slots = j["slots"].as_array().unwrap();
        let original = j["inventory"]["candidates"].as_array().unwrap();
        assert_eq!(slots.len(), original.len());
        assert!(!slots.is_empty());
        for (i, (s, o)) in slots.iter().zip(original).enumerate() {
            assert_eq!(s["id"], i);
            assert_eq!(s["number"], o["observation"]["number"]);
            assert_eq!(s["scalar"], o["candidate"]);
        }
        assert!(report
            .prior_dependencies
            .is_subset(&report.combined_dependencies));
        assert!(report
            .goal_dependencies
            .is_subset(&report.combined_dependencies));
        assert!(!report.admissible);
    } else {
        panic!("source inventory unexpectedly refused");
    }
}
#[test]
fn native_closed_obligations_and_partial_cases_are_distinct() {
    let q = "How much does Ada have left?";
    let good = typed_flow::audit(
        q,
        "Ada had $56. She bought two books at $7 each and four notebooks at $7 each. Bea spent $9.",
    )
    .unwrap();
    assert_eq!(good.closure.budget.answer.as_deref(), Some("14"));
    assert_eq!(good.closure.transmitted, 1);
    assert_eq!(good.closure.matched_arithmetic, 1);
    assert!(!good.admissible);
    let partial = typed_flow::audit(
        q,
        "Ada had $56. She bought two books at $7 each and notebooks at $7 each.",
    )
    .unwrap();
    assert!(partial.closure.budget.answer.is_none());
    assert_eq!(partial.closure.transmitted, 0);
    assert!(!partial.admissible);
}

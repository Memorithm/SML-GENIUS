use sml_tutor::episodic::operations::extended::ir::characterization::grounded_problem::{
    inventory, ScalarSource,
};

#[test]
fn exact_values_retain_original_occurrences_and_units() {
    let q = "How much remains?";
    let p = "Mara has $12. Ivo has 12 dollars. Then Mara walks 3 km and spends 25% of her savings. She finds twice as many tokens.";
    let report = inventory(q, p).unwrap();
    let values: Vec<_> = report
        .candidates
        .iter()
        .map(|x| (x.canonical.as_deref(), x.dimension.as_deref()))
        .collect();
    assert_eq!(
        values,
        [
            (Some("12"), Some("usd")),
            (Some("12"), Some("usd")),
            (Some("3000"), Some("length")),
            (Some("0.25"), Some("scalar")),
            (Some("2"), Some("scalar"))
        ]
    );
    assert_ne!(
        report.candidates[0].candidate,
        report.candidates[1].candidate
    );
    assert!(matches!(
        report.candidates[0].candidate.unwrap().source,
        ScalarSource::Measure { .. }
    ));
    assert!(matches!(
        report.candidates[3].candidate.unwrap().source,
        ScalarSource::Percent { .. }
    ));
}

#[test]
fn unresolved_values_never_become_guesses() {
    let q = "How much remains?";
    let p =
        "There were twenty five tokens. Now there are -3 tokens. Some 12-15 tokens were counted.";
    let report = inventory(q, p).unwrap();
    assert!(!report.unparsed.is_empty());
    assert!(report.candidates.iter().any(|x| x.canonical.is_none()));
    for value in report.candidates.iter().filter(|x| x.candidate.is_none()) {
        assert!(
            value.canonical.is_none() && value.dimension.is_none() && value.unresolved.is_some()
        );
    }
    assert!(!report
        .candidates
        .iter()
        .any(|x| x.canonical.as_deref() == Some("3")));
}

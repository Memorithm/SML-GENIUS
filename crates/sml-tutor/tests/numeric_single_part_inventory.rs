use sml_tutor::episodic::operations::extended::ir::{
    characterization::grounded_problem::{inventory, inventory_research},
    Source,
};
#[test]
fn single_part_source_is_preserved_without_fabricating_passage() {
    let q = "How many rings are there if Ada has 5 rings and Bea has 3 rings?";
    assert!(inventory(q, "").is_err());
    let r = inventory_research(q, "").unwrap();
    let numbers: Vec<_> = r.candidates.iter().map(|c| c.observation.number).collect();
    assert!(numbers.iter().all(|n| n.source == Source::Question));
    assert!(numbers.iter().any(|n| q.get(n.start..n.end) == Some("5")));
    assert!(numbers.iter().any(|n| q.get(n.start..n.end) == Some("3")));
    assert!(inventory_research("", "").is_err());
}
#[test]
fn two_part_research_inventory_matches_original() {
    let q = "How many rings does Ada have?";
    let p = "Ada has 5 rings.";
    let a = serde_json::to_value(inventory(q, p).unwrap()).unwrap();
    let b = serde_json::to_value(inventory_research(q, p).unwrap()).unwrap();
    assert_eq!(a, b);
}

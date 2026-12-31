use sml_tutor::episodic::operations::extended::ir::characterization::transfer::document::{
    compare_documents, read_document, Relation,
};

const BOTH: &str = "How many rings do Ada and Bea have now?";
const ADA: &str = "How many rings does Ada have now?";
const SOURCE: &str =
    "Ada had 2 rings. Bea had 1 rings. Ada gave 2 rings to Bea. Bea gave 2 rings to Ada. File number 2.";

#[test]
fn cancelled_and_outside_rows_survive_the_reduced_goal() {
    let d = read_document(BOTH, SOURCE).unwrap();
    assert_eq!(d.reference_value, 3);
    assert_eq!(d.goal_certificate.support, [0, 1]);
    assert_eq!(d.goal_certificate.cancelled, [2, 3]);
    assert_eq!(d.goal_certificate.outside, [4]);
    assert_eq!(d.occurrences.len(), 5);
    assert_eq!(d.passage, SOURCE);
    for o in &d.occurrences {
        assert_eq!(&SOURCE[o.source.start..o.source.end], o.literal);
    }
    assert_eq!(d.histories[0].opening, Some(2));
    assert_eq!(d.histories[0].steps[0].balance_after, Some(0));
    assert_eq!(d.histories[1].steps[0].balance_after, Some(3));
    assert_eq!(d.histories[0].steps[1].balance_after, Some(2));
    assert_eq!(d.histories[1].steps[1].balance_after, Some(1));
    assert!(d.all_account_anchors_observed);
    assert!(!d.admissible);
    let r = compare_documents(
        BOTH,
        SOURCE,
        BOTH,
        "Ada had 2 rings. Bea had 1 rings. File number 2.",
    )
    .unwrap();
    assert!(r.same_numeric_answer && r.same_goal_projection);
    assert_eq!(r.first_inventory_difference, Some(2));
    assert_eq!(r.relation, Relation::DifferentInventory);
}

#[test]
fn equal_total_does_not_certify_reversed_transfer() {
    let a = "Ada had 10 rings. Bea had 4 rings. Ada gave 2 rings to Bea.";
    let b = "Ada had 10 rings. Bea had 4 rings. Bea gave 2 rings to Ada.";
    let c = compare_documents(BOTH, a, BOTH, b).unwrap();
    assert!(c.same_numeric_answer);
    assert_eq!(c.relation, Relation::DifferentInventory);
    assert_eq!(c.first_inventory_difference, Some(2));
    assert_eq!(read_document(ADA, a).unwrap().reference_value, 8);
    assert_eq!(read_document(ADA, b).unwrap().reference_value, 12);
}

#[test]
fn commercial_intent_is_not_erased_by_inventory_similarity() {
    let a = "Ada had 2 rings. Bea had 1 rings. Ada gave 1 rings to Bea.";
    let b = "Ada had 2 rings. Bea had 1 rings. Ada sold 1 rings to Bea.";
    let c = compare_documents(ADA, a, ADA, b).unwrap();
    assert_eq!(c.relation, Relation::InventoryEquivalentOnly);
    assert!(c.same_numeric_answer);
    assert!(!c.same_goal_projection);
    assert!(!c.semantic_equivalence_certified && !c.admissible);
    let received = "Ada had 2 rings. Bea had 1 rings. Bea received 1 rings from Ada.";
    assert_eq!(
        compare_documents(ADA, a, ADA, received).unwrap().relation,
        Relation::InventoryEquivalentOnly
    );
}

#[test]
fn unknown_accounts_are_not_zero_and_closing_reconstructs_opening() {
    let d = read_document(
        ADA,
        "Ada had 2 rings. Ada gave 1 rings to Bea. Bea gave 2 rings to Cara.",
    )
    .unwrap();
    assert!(!d.all_account_anchors_observed);
    let bea = d.histories.iter().find(|h| h.owner == "Bea").unwrap();
    assert_eq!(bea.opening, None);
    assert_eq!(bea.minimum_possible_opening, 1);
    assert!(bea.steps.iter().all(|s| s.balance_after.is_none()));
    let d = read_document(
        ADA,
        "Ada gave 1 rings to Bea. Ada has 3 rings now. Bea has 2 rings now.",
    )
    .unwrap();
    assert_eq!(d.histories[0].opening, Some(4));
    assert_eq!(d.histories[1].opening, Some(1));
    assert!(d.all_account_anchors_observed);
}

#[test]
fn chronology_and_metadata_cannot_be_removed_silently() {
    assert!(read_document(
        BOTH,
        "Ada had 2 rings. Bea had 1 rings. Bea gave 2 rings to Ada. Ada gave 2 rings to Bea."
    )
    .is_err());
    let a = read_document("How many rings did Ada have after transfer 1?", SOURCE).unwrap();
    assert_eq!(a.reference_value, 0);
    let b = SOURCE.replace("File number 2.", "File number 5.");
    let c = compare_documents(BOTH, SOURCE, BOTH, &b).unwrap();
    assert_eq!(c.first_inventory_difference, Some(4));
    assert!(c.same_goal_projection);
    // Initial anchor facts are not a license to accept repetitions as independent movements.
    assert!(read_document(
        ADA,
        "Ada had 2 rings. Bea had 1 rings. Ada gave 1 rings to Bea. Ada gave 1 rings to Bea."
    )
    .is_err());
}

#[test]
fn whitespace_preserves_closed_facts_not_source_bytes() {
    let c = compare_documents(BOTH, SOURCE, BOTH, &SOURCE.replace("Ada had", "Ada  had")).unwrap();
    assert_eq!(c.relation, Relation::SameClosedFacts);
    assert!(!c.source_bytes_equal);
    assert!(c.same_goal_projection);
    assert!(!c.semantic_equivalence_certified);
}

#[test]
fn actual_a5_entry_retains_refusals_and_rejects_bad_pin() {
    use serde_json::json;
    use sml_core::tutor::hash::Digest;
    use std::{fs, process::Command};
    let root = std::env::temp_dir().join(format!("sml-document-closure-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let path = root.join("dev.jsonl");
    let pair = |after: &str| {
        json!({
            "before_question": BOTH, "before_passage": SOURCE,
            "after_question": BOTH, "after_passage": after
        })
    };
    let text = format!(
        "{}\n{}\n{}\n",
        pair(SOURCE),
        pair("Ada had 2 rings. Bea had 1 rings. File number 2."),
        pair("Ada maybe gave 2 rings to Bea.")
    );
    fs::write(&path, &text).unwrap();
    let pin = Digest::of(text.as_bytes()).to_hex();
    let run = |sha: &str, rows: &str| {
        Command::new(env!("CARGO_BIN_EXE_sml-tutor-a5"))
            .arg("--numeric-document-closure")
            .arg(&path)
            .arg(sha)
            .args(["10000", rows])
            .output()
            .unwrap()
    };
    let out = run(&pin, "3");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let records: Vec<serde_json::Value> = std::str::from_utf8(&out.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(records.len(), 4);
    let summary = &records[3];
    assert_eq!(summary["raw_rows"], 3);
    assert_eq!(summary["refused"], 1);
    assert_eq!(summary["same_closed_facts"], 1);
    assert_eq!(summary["same_answer_different_inventory"], 1);
    assert_eq!(summary["admissible"], false);
    assert!(!run("bad", "3").status.success());
    assert!(!run(&pin, "2").status.success());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn bilingual_exact_spans_and_time_cuts_replay_the_same_value() {
    let source = "Élodie avait 4 billes. Béatrice avait 2 billes. Élodie donne 2 billes à Béatrice. Dossier 2.";
    let q = "Combien de billes avait Élodie après le transfert 1?";
    let d = read_document(q, source).unwrap();
    assert_eq!(d.reference_value, 2);
    assert_eq!(d.replayed_goal_value, 2);
    assert_eq!(d.goal_certificate.support, [0, 2]);
    assert_eq!(d.goal_certificate.outside, [1, 3]);
    let row = &d.plan.rows[2];
    let actor = row.actor.unwrap();
    let peer = row.peer.unwrap();
    assert_eq!(&source[actor.start..actor.end], "Élodie");
    assert_eq!(&source[peer.start..peer.end], "Béatrice");
    assert_ne!(d.plan.rows[1].number, d.plan.rows[2].number);
    assert_ne!(d.plan.rows[2].number, d.plan.rows[3].number);
    let inverse = read_document(
        "How many rings did Ada have initially?",
        "Ada gave 1 rings to Bea. Ada has 3 rings now. Bea has 2 rings now.",
    )
    .unwrap();
    assert_eq!(inverse.replayed_goal_value, 4);
    assert_eq!(inverse.reference_value, 4);
    assert!(read_document(
        "How many rings did Ada have initially?",
        "Ada gave 5 rings to Bea. Ada has 3 rings now. Bea has 2 rings now.",
    )
    .is_err());
}

use sml_tutor::episodic::operations::extended::ir::{
    characterization::source_custody::{audit, replay, LinkKind},
    Source,
};

#[test]
fn actual_broad_pipeline_keeps_every_byte_and_unresolved_span() {
    let q = "How many rings does Ada have now?";
    let p = " Ada had 4 rings.\nBea gave Ada 2 rings. The box is blue. ";
    let r = audit(q, p, q.len() + p.len()).unwrap();
    assert!(r.custody.base_pipeline_available);
    assert!(r.custody.goal_contract_present);
    assert_eq!(
        replay(
            &r.custody.question,
            Source::Question,
            &r.custody.question_sha256
        )
        .unwrap(),
        q
    );
    assert_eq!(
        replay(
            &r.custody.passage,
            Source::Passage,
            &r.custody.passage_sha256
        )
        .unwrap(),
        p
    );
    assert_eq!(
        r.custody.observation_count,
        r.pipeline.source.as_ref().unwrap().candidates.len()
    );
    assert!(r.custody.lexical_candidate_bytes > 0);
    assert!(r.custody.unresolved_nonspace_bytes > 0);
    assert_eq!(
        r.custody.lexical_candidate_bytes + r.custody.unresolved_nonspace_bytes,
        r.custody.nonspace_bytes
    );
    assert!(!r.custody.semantic_verified && !r.custody.admissible);
    assert!(!r.pipeline.admissible);
    assert!(r
        .custody
        .passage
        .iter()
        .any(|a| a.exact.contains("blue") && a.unresolved));
    assert!(audit(q, p, q.len() + p.len() - 1).is_err());
}

#[test]
fn unsupported_source_never_disappears_or_becomes_a_fact() {
    let q = "An intact question with no separated passage?";
    let r = audit(q, "", q.len()).unwrap();
    assert!(!r.custody.base_pipeline_available);
    assert!(r.custody.exact_replay_verified);
    assert_eq!(r.custody.lexical_candidate_bytes, 0);
    assert_eq!(
        r.custody.unresolved_nonspace_bytes,
        r.custody.nonspace_bytes
    );
    assert_eq!(
        replay(
            &r.custody.question,
            Source::Question,
            &r.custody.question_sha256
        )
        .unwrap(),
        q
    );
}

#[test]
fn question_premise_and_question_only_entity_are_not_lost() {
    let q = "If Elodie has 5 rings, how many rings does Bea have?";
    let p = "Ada had 5 rings.";
    let r = audit(q, p, 1000).unwrap();
    assert!(r.custody.exact_replay_verified);
    assert!(r
        .custody
        .links
        .iter()
        .any(|l| l.kind == LinkKind::QuestionPremiseScope
            && &q[l.span.start..l.span.end] == "If Elodie has 5 rings, "));
    let unresolved = r.custody.links.iter().any(|l| {
        l.kind == LinkKind::UnresolvedReferent
            && l.span.source == Source::Question
            && &q[l.span.start..l.span.end] == "Bea"
    });
    // A name not grounded in passage can remain unresolved or only lexical,
    // but no report may certify it. The exact question bytes must survive.
    assert!(unresolved || r.custody.question.iter().any(|a| a.exact == "Bea"));
    assert!(!r.custody.semantic_verified);
}

#[test]
fn exact_utf8_and_tampered_replay_are_checked() {
    let q = "Combien de billes a Élodie ?";
    let p = "Élodie avait 2 billes. Béatrice avait 2 billes.";
    let mut r = audit(q, p, 1000).unwrap();
    assert_eq!(
        replay(
            &r.custody.passage,
            Source::Passage,
            &r.custody.passage_sha256
        )
        .unwrap(),
        p
    );
    assert!(replay(
        &r.custody.passage,
        Source::Question,
        &r.custody.passage_sha256
    )
    .is_err());
    r.custody.passage[0].span.start += 1;
    assert!(replay(
        &r.custody.passage,
        Source::Passage,
        &r.custody.passage_sha256
    )
    .is_err());
}

#[test]
fn actual_a5_entry_retains_refused_sources_and_denies_labels() {
    use serde_json::{json, Value};
    use sml_core::tutor::hash::Digest;
    use std::{fs, process::Command};
    let root = std::env::temp_dir().join(format!("sml-source-custody-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let path = root.join("source.jsonl");
    let q = "How many rings does Ada have?";
    let p = "Ada had 3 rings.";
    let long = "A".repeat(200);
    let text = format!(
        "{}\n{}\n{}\n",
        json!({"question":q,"passage":p}),
        json!({"question":"Unsegmented?","passage":""}),
        json!({"question":q,"passage":long}),
    );
    fs::write(&path, &text).unwrap();
    let sha = Digest::of(text.as_bytes()).to_hex();
    let run = |pin: &str, count: &str| {
        Command::new(env!("CARGO_BIN_EXE_sml-tutor-a5"))
            .arg("--numeric-source-custody")
            .arg(&path)
            .arg(pin)
            .args(["10000", count, "100"])
            .output()
            .unwrap()
    };
    let out = run(&sha, "3");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let raw = std::str::from_utf8(&out.stdout).unwrap();
    assert!(!raw.contains(q) && !raw.contains(p) && !raw.contains(&long));
    let rows: Vec<Value> = raw
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0]["exact_replay_verified"], true);
    assert_eq!(rows[1]["exact_replay_verified"], true);
    assert_eq!(rows[1]["pipeline_available"], false);
    assert_eq!(rows[2]["exact_replay_verified"], false);
    assert_eq!(
        rows[2]["passage_sha256"],
        Digest::of(long.as_bytes()).to_hex()
    );
    assert_eq!(rows[2]["candidate_bytes"], 0);
    assert_eq!(
        rows[2]["unresolved_nonspace_bytes"],
        rows[2]["nonspace_bytes"]
    );
    assert_eq!(rows[3]["raw_rows"], 3);
    assert_eq!(rows[3]["exact_replay"], 2);
    assert_eq!(rows[3]["refused"], 1);
    let n = rows[3]["nonspace_bytes"].as_u64().unwrap();
    assert_eq!(
        n,
        rows[3]["candidate_bytes"].as_u64().unwrap()
            + rows[3]["unresolved_nonspace_bytes"].as_u64().unwrap()
    );
    assert!(rows
        .iter()
        .all(|r| r["admissible"] == false && r["semantic_verified"] == false));
    assert!(!run("bad", "3").status.success());
    assert!(!run(&sha, "2").status.success());
    let with_label = format!("{}\n", json!({"question":q,"passage":p,"answer":"3"}));
    fs::write(&path, &with_label).unwrap();
    let bad = run(&Digest::of(with_label.as_bytes()).to_hex(), "1");
    assert!(!bad.status.success() && bad.stdout.is_empty());
    fs::remove_dir_all(root).unwrap();
}

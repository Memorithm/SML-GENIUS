use sml_tutor::episodic::operations::extended::ir::characterization::{
    relation_algebra_exact::{audit, Limits},
    relation_closure_examiner::{verify, Refusal},
    relation_graph::{Edge, EdgeRole, SourceGraph, Vertex, VertexRole},
};
fn limits() -> Limits {
    Limits {
        products: 1000,
        terms_per_relation: 1000,
        evidence_ids_per_relation: 10000,
        output_contexts: 100,
        output_supports: 1000,
        output_evidence_ids: 10000,
    }
}
fn graph() -> SourceGraph {
    let vertex = |role, observation| Vertex {
        role,
        span: None,
        observation,
    };
    SourceGraph {
        vertices: vec![
            vertex(VertexRole::GoalOwner, None),
            vertex(VertexRole::Actor, None),
            vertex(VertexRole::Event, Some(0)),
            vertex(VertexRole::Quantity, None),
            vertex(VertexRole::Event, Some(1)),
        ],
        edges: vec![
            Edge {
                from: 0,
                to: 1,
                role: EdgeRole::GoalSourceCandidate,
            },
            Edge {
                from: 2,
                to: 1,
                role: EdgeRole::ProposedActor,
            },
            Edge {
                from: 2,
                to: 3,
                role: EdgeRole::ObservedQuantity,
            },
            Edge {
                from: 2,
                to: 4,
                role: EdgeRole::SourceOrder,
            },
        ],
        budget_exhausted: false,
        semantic_verified: false,
    }
}
#[test]
fn independent_examiner_rejects_missing_or_nonminimal_supports() {
    let g = graph();
    let mut a = audit(&g, limits());
    let r = verify(&g, &a, 10000);
    assert!(r.reachability_and_minimality_verified && !r.admissible && !r.semantic_verified);
    assert_eq!((r.verified_pairs, r.verified_supports), (1, 1));
    assert_eq!(verify(&g, &a, 0).refusal, Some(Refusal::ResourceExhausted));
    a.contexts[0].dependencies[0].evidence_alternatives[0].push(3);
    assert_eq!(
        verify(&g, &a, 10000).refusal,
        Some(Refusal::InvalidEvidence)
    );
    let mut b = audit(&g, limits());
    b.contexts[0].dependencies.clear();
    assert_eq!(
        verify(&g, &b, 10000).refusal,
        Some(Refusal::InvalidEvidence)
    );
    let mut bad = graph();
    bad.edges[3].to = 99;
    assert_eq!(
        verify(&bad, &audit(&g, limits()), 10000).refusal,
        Some(Refusal::InvalidGraph)
    );
}

#[test]
fn actual_a5_closure_is_bound_and_refusal_is_not_success() {
    use serde_json::{json, Value};
    use sml_core::tutor::hash::Digest;
    use std::{fs, process::Command};
    let root =
        std::env::temp_dir().join(format!("sml-exact-relation-closure-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let path = root.join("roster.jsonl");
    let q = "How many rings does Ada have?";
    let p = "Ada had 3 rings. Bea gave Ada 2 rings.";
    let text = format!(
        "{}\n{}\n",
        json!({"question":q,"passage":p}),
        json!({"question":"Unsegmented?","passage":""})
    );
    fs::write(&path, &text).unwrap();
    let pin = Digest::of(text.as_bytes()).to_hex();
    let run = |sha: &str, steps: &str| {
        Command::new(env!("CARGO_BIN_EXE_sml-tutor-a5"))
            .arg("--numeric-relation-closure")
            .arg(&path)
            .arg(sha)
            .args([
                "10000", "2", "1000", "65536", "1000000", "20000", "300000", "1000", "20000",
                "300000", steps,
            ])
            .output()
            .unwrap()
    };
    let out = run(&pin, "100000000");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let raw = std::str::from_utf8(&out.stdout).unwrap();
    assert!(!raw.contains(q) && !raw.contains(p));
    let rows: Vec<Value> = raw
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["new_fixed"], true);
    assert_eq!(
        rows[0]["examiner"]["reachability_and_minimality_verified"],
        true
    );
    assert_eq!(rows[1]["graph_available"], false);
    assert_eq!(rows[2]["rows"], 2);
    assert_eq!(rows[2]["counts"]["verified"], 1);
    assert!(rows
        .iter()
        .all(|r| r["semantic_verified"] == false && r["admissible"] == false));
    let o = run(&pin, "0");
    assert!(o.status.success());
    let x: Value = serde_json::from_str(
        std::str::from_utf8(&o.stdout)
            .unwrap()
            .lines()
            .next()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(x["examiner"]["reachability_and_minimality_verified"], false);
    assert!(x["new_pairs"].is_null() && x["new_digest"].is_null());
    assert!(!run("bad", "100000000").status.success());
    fs::remove_dir_all(root).unwrap();
}

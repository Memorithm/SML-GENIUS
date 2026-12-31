use serde_json::{json, Value};
use sml_core::tutor::hash::Digest;
use sml_tutor::episodic::operations::extended::ir::characterization::source_custody;
use std::{
    collections::BTreeSet,
    fs,
    path::PathBuf,
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};
struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn fixture() -> (Fixture, Vec<String>) {
    let p = std::env::temp_dir().join(format!(
        "referent-proposal-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&p).unwrap();
    let zero = [0; 18];
    let length = vec![zero; 64];
    let model = json!({"start":{"priors":zero,"weights":{}}, "end":{"priors":zero,"weights":{}},"train_rows":1,"train_points":2,"typed_mentions":1,"fold":5,"type_prior":zero,"length":length});
    let rerank:Vec<_>=(0..18).map(|t|json!({"training_total":1,"training_positive":usize::from(t==0),"prior":0,"weights":{"BOUND:true:true":256}})).collect();
    let row = json!({"question":"Ada? Élodie","passage":"Ada had 5 rings.","question_results":4,"passage_results":4});
    let entries = [
        ("input", format!("{row}\n").into_bytes()),
        ("base", serde_json::to_vec(&model).unwrap()),
        ("rerank", serde_json::to_vec(&rerank).unwrap()),
    ];
    let mut args = vec!["--numeric-referent-proposals".to_string()];
    for (n, b) in entries {
        let f = p.join(n);
        fs::write(&f, &b).unwrap();
        args.push(f.to_string_lossy().to_string());
        args.push(Digest::of(&b).to_hex());
    }
    args.extend(
        [
            "1024", "1", "65536", "1024", "1024", "4096", "4096", "8", "200000", "3600000",
        ]
        .map(str::to_owned),
    );
    (Fixture(p), args)
}
fn run(args: &[String]) -> Vec<Value> {
    let out = Command::new(env!("CARGO_BIN_EXE_sml-tutor-a5"))
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}
#[test]
fn actual_a5_source_custody_and_referent_sidecar() {
    let (_f, args) = fixture();
    let rows = run(&args);
    assert_eq!(rows.len(), 2);
    let custody = source_custody::audit("Ada? Élodie", "Ada had 5 rings.", 1024)
        .unwrap()
        .custody;
    let r = &rows[0];
    assert_eq!(r["exact_replay_verified"], true);
    assert_eq!(r["question_sha256"], custody.question_sha256);
    assert_eq!(r["passage_sha256"], custody.passage_sha256);
    assert_eq!(
        r["base_pipeline_available"],
        custody.base_pipeline_available
    );
    assert_eq!(
        r["goal_referent_unresolved"],
        custody.goal_referent_unresolved
    );
    assert_eq!(
        r["unresolved_nonspace_bytes"],
        custody.unresolved_nonspace_bytes
    );
    for (part, source) in [("question", "Ada? Élodie"), ("passage", "Ada had 5 rings.")] {
        let keys = |a: &Value| {
            a.as_array()
                .unwrap()
                .iter()
                .map(|v| {
                    let a = v["start"].as_u64().unwrap() as usize;
                    let b = v["end"].as_u64().unwrap() as usize;
                    assert!(source.get(a..b).is_some());
                    (v["t"].as_u64().unwrap(), a, b)
                })
                .collect::<BTreeSet<_>>()
        };
        let q = &r[part];
        assert_eq!(q["admissible"], false);
        assert_eq!(q["omitted"], true);
        assert_eq!(keys(&q["baseline"]), keys(&q["reranked"]));
        assert_eq!(keys(&q["baseline"]).len(), 4);
    }
    assert_eq!(r["semantic_verified"], false);
    assert_eq!(rows[1]["completed"], 1);
    assert_eq!(rows[1]["refused"], 0);
}
#[test]
fn bounded_refusal_never_returns_partial_candidates() {
    let (_f, mut args) = fixture();
    *args.last_mut().unwrap() = "1".to_string();
    let r = run(&args);
    assert!(r[0].get("refusal").is_some());
    assert!(r[0].get("question").is_none());
    assert_eq!(r[1]["refused"], 1);
    assert_eq!(r[1]["completed"], 0);
}

#[test]
fn widened_integer_json_refusal_preserves_remaining_roster() {
    let (_f, mut args) = fixture();
    let mut model: Value = serde_json::from_slice(&fs::read(&args[3]).unwrap()).unwrap();
    model["start"]["priors"] = json!(vec![i64::MAX; 18]);
    model["end"]["priors"] = json!(vec![i64::MAX; 18]);
    model["length"] = json!(vec![vec![i64::MAX; 18]; 64]);
    let b = serde_json::to_vec(&model).unwrap();
    fs::write(&args[3], &b).unwrap();
    args[4] = Digest::of(&b).to_hex();
    // An empty second row has no widened score; it must still be processed.
    let mut rows = fs::read(&args[1]).unwrap();
    rows.extend_from_slice(
        format!(
            "{}\n",
            json!({"question":"","passage":"","question_results":0,"passage_results":0})
        )
        .as_bytes(),
    );
    fs::write(&args[1], &rows).unwrap();
    args[2] = Digest::of(&rows).to_hex();
    args[8] = "2".to_string();
    let result = run(&args);
    assert_eq!(result.len(), 3);
    assert_eq!(result[0]["refusal"], "proposal JSON integer range");
    assert!(result[0].get("question").is_none());
    assert_eq!(result[1]["exact_replay_verified"], true);
    assert_eq!(result[2]["rows"], 2);
    assert_eq!(result[2]["completed"], 1);
    assert_eq!(result[2]["refused"], 1);
}

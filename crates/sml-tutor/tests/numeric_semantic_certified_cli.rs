use sml_core::tutor::hash::Digest;
use sml_tutor::episodic::operations::extended::ir::characterization::semantic_transform::{
    Pair, Tutor,
};
use std::{fs, process::Command};

#[test]
fn actual_a5_entry_compares_frozen_inputs_and_rejects_bad_pin() {
    let dir = std::env::temp_dir().join(format!("sml-certified-cli-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let train = concat!(
        "{\"family\":1,\"before\":\"Ada gave 3 rings to Bea.\",\"after\":\"Bea received 3 rings from Ada.\"}\n",
        "{\"family\":1,\"before\":\"Ada gave 3 rings to Bea.\",\"after\":\"Bea gave 3 rings to Ada.\"}\n"
    );
    let dev = concat!(
        "{\"family\":2,\"before\":\"Dora gave 7 apples to Eva.\",\"after\":\"Eva received 7 apples from Dora.\"}\n",
        "{\"family\":2,\"before\":\"Dora gave 7 apples to Eva.\",\"after\":\"Eva gave 7 apples to Dora.\"}\n"
    );
    let train_p = dir.join("train.jsonl");
    let dev_p = dir.join("dev.jsonl");
    fs::write(&train_p, train).unwrap();
    fs::write(&dev_p, dev).unwrap();
    let train_sha = Digest::of(train.as_bytes()).to_hex();
    let dev_sha = Digest::of(dev.as_bytes()).to_hex();
    let run = |mode: &str, digest: &str| {
        Command::new(env!("CARGO_BIN_EXE_sml-tutor-a5"))
            .arg(mode)
            .arg(&train_p)
            .arg(digest)
            .arg(&dev_p)
            .arg(&dev_sha)
            .args(["10000", "100", "1000000", "1000000", "4096"])
            .output()
            .unwrap()
    };
    let output = run("--numeric-semantic-transform-certified", &train_sha);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let legacy_train: Vec<Pair> = train
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let legacy = Tutor::fit(&legacy_train).unwrap();
    let records: Vec<serde_json::Value> = std::str::from_utf8(&output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    for (record, line) in records[..2].iter().zip(dev.lines()) {
        let expected = legacy
            .examine(&serde_json::from_str(line).unwrap())
            .unwrap();
        assert_eq!(
            record["receipt"]["learned_equivalence"],
            expected.learned_equivalence.unwrap()
        );
        assert_eq!(record["receipt"]["admissible"], false);
    }
    assert_eq!(records[2]["dev_rows"], 2);
    assert_eq!(records[2]["correct"], 2);
    assert_eq!(records[2]["reversible"], 1);
    assert!(!run("--numeric-semantic-transform-certified", "bad")
        .status
        .success());
    let chain = run("--numeric-semantic-transform-certified-chain", &train_sha);
    assert!(chain.status.success());
    let r: serde_json::Value = serde_json::from_slice(&chain.stdout).unwrap();
    assert_eq!(r["chain_receipt"]["closed"], false);
    assert_eq!(r["chain_receipt"]["first_unresolved_step"], 2);
    fs::remove_dir_all(dir).unwrap();
}

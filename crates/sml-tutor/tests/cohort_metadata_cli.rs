#![forbid(unsafe_code)]
use sml_tutor::hash::Digest;
use std::{
    fs,
    path::PathBuf,
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};
struct Case(PathBuf);
impl Drop for Case {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[test]
fn cli_accepts_only_independently_pinned_and_group_disjoint_metadata() {
    let dir = std::env::temp_dir().join(format!(
        "sml-cohort-cli-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    let dir = Case(dir);
    let policy = Digest::of(b"synthetic-grouping-policy").to_hex();
    let mut args = vec![policy.clone()];
    for label in ["TRAIN", "DEV", "TEST", "SEEN"] {
        let sample = Digest::of(label.as_bytes()).to_hex();
        let data = format!(
            "SML_COHORT_METADATA_V1\t{label}\t{policy}\ndocument\tsource_family\tauthor_group\tcontent_sha256\tnormalized_sha256\tnear_duplicate_group\trights_review\tbytes\n{label}\t{label}\t{label}\t{sample}\t{sample}\t{label}\tOWNED_REVIEWED\t128\n"
        );
        let file = dir.0.join(format!("{label}.tsv"));
        fs::write(&file, &data).unwrap();
        args.push(file.into_os_string().into_string().unwrap());
        args.push(Digest::of(data.as_bytes()).to_hex());
    }
    let run = |args: &[String]| {
        Command::new(env!("CARGO_BIN_EXE_sml-tutor-check-cohort-metadata"))
            .args(args)
            .output()
            .unwrap()
    };
    let ok = run(&args);
    assert!(ok.status.success());
    assert_eq!(ok.stdout, b"SML_COHORT_METADATA_CONSISTENT corpus_opened=false weights_opened=false training_started=false\n");
    assert!(ok.stderr.is_empty());
    let native = dir.0.join("native.tsv");
    let make = |train_hash: &str| {
        let dev_hash = Digest::of(b"DEV").to_hex();
        format!("role\tpath\tbytes\tsha256\trights_review\nTRAIN\tdoes-not-exist-train\t128\t{train_hash}\tOWNED_REVIEWED\nDEV\tdoes-not-exist-dev\t128\t{dev_hash}\tOWNED_REVIEWED\n")
    };
    let bind = |data: String| {
        fs::write(&native, &data).unwrap();
        let mut command = vec![
            "--bind-native".to_owned(),
            native.to_str().unwrap().to_owned(),
            Digest::of(data.as_bytes()).to_hex(),
        ];
        command.extend_from_slice(&args);
        run(&command)
    };
    let bound = bind(make(&Digest::of(b"TRAIN").to_hex()));
    assert!(bound.status.success());
    assert_eq!(bound.stdout, b"SML_COHORT_NATIVE_MANIFEST_MATCH corpus_opened=false weights_opened=false training_started=false\n");
    assert!(bound.stderr.is_empty());
    let fake = bind(make(&Digest::of(b"TEST").to_hex()));
    assert!(!fake.status.success() && fake.stdout.is_empty());
    assert_eq!(fake.stderr, b"SML_COHORT_METADATA_REFUSED\n");
    let file = dir.0.join("TEST.tsv");
    let clean = fs::read_to_string(&file).unwrap();
    let collision = clean.replace("\nTEST\tTEST\tTEST\t", "\nTEST\tSEEN\tTEST\t");
    assert_ne!(collision, clean);
    fs::write(file, &collision).unwrap();
    let wrong_pin = run(&args);
    assert!(!wrong_pin.status.success());
    assert!(wrong_pin.stdout.is_empty());
    assert_eq!(wrong_pin.stderr, b"SML_COHORT_METADATA_REFUSED\n");
    args[6] = Digest::of(collision.as_bytes()).to_hex();
    let wrong_group = run(&args);
    assert!(!wrong_group.status.success());
    assert!(wrong_group.stdout.is_empty());
    assert_eq!(wrong_group.stderr, b"SML_COHORT_METADATA_REFUSED\n");
}

//! Matched actual CLI replay: same new synthetic journal and the same frozen
//! selector image, exercising native ANF only on the already selected op.
use sml_core::tutor::hash::Digest;
use sml_tutor::episodic::operations::{fit, fit_linked};
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
};
struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn rows(o: &Output) -> Vec<String> {
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8(o.stdout.clone())
        .unwrap()
        .lines()
        .map(|l| l.split_once('\t').unwrap().1.to_owned())
        .collect()
}
#[test]
fn actual_numeric_cli_matches_frozen_v1_v2_and_reports_routing() {
    let path = std::env::temp_dir().join(format!("sml-numeric-anf-cli-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let temp = Temp(path);
    let data="How many cats?\tI own 8 cats.\t8\nHow many altogether?\tI own 9 cats. She owns 4 dogs.\t13\nHow many more?\tI own 9 cats. She owns 4 dogs.\t5\n";
    let journal="M\t11\tI own 12 cats. She owns 5 dogs.\nQ\t-\tHow many altogether?\nM\t12\tI own 5 cats. She owns 12 dogs.\nQ\t-\tHow many more?\nM\t13\tI own 19 cats.\nQ\t-\tHow many cats?\nM\t14\tI own some cats.\nQ\t-\tHow many cats?\nM\t15\tI own 999999 cats. She owns 999998 dogs.\nQ\t-\tHow many altogether?\n";
    let input = temp.0.join("journal");
    fs::write(&input, journal).unwrap();
    let journal_pin = Digest::of(journal.as_bytes()).to_hex();
    for (name, selector) in [
        ("v1", fit(data).unwrap().0),
        ("v2", fit_linked(data).unwrap().0),
    ] {
        let weight = temp.0.join(name);
        let bytes = selector.encode();
        fs::write(&weight, &bytes).unwrap();
        let pin = Digest::of(&bytes).to_hex();
        let run = |mode: &str, pin: &str| {
            Command::new(env!("CARGO_BIN_EXE_sml-tutor-a5"))
                .arg(mode)
                .arg(&weight)
                .arg(pin)
                .arg(&input)
                .arg(&journal_pin)
                .output()
                .unwrap()
        };
        let off = run("--numeric-read-pinned", &pin);
        let on = run("--numeric-read-anf", &pin);
        assert_eq!(rows(&off), rows(&on));
        let actual = rows(&on);
        assert_eq!(actual.len(), 5);
        assert!(actual[0].ends_with("17 [#0] [#1]"));
        assert!(actual[1].ends_with("7 [#0] [#1]"));
        assert!(actual[2].ends_with("19 [#0]"));
        assert!(actual[3].ends_with("I don't know."));
        assert!(actual[4].ends_with("1999997 [#0] [#1]"));
        assert!(!String::from_utf8_lossy(&off.stderr).contains("SML_NUMERIC_ANF_REQUEST"));
        let r = String::from_utf8(on.stderr).unwrap();
        let expected = [
            "session=11 op=sum executed=true truth2_nodes=40 wide_nodes=20",
            "session=12 op=absolute_gap executed=true truth2_nodes=140 wide_nodes=40",
            "session=13 op=integer executed=false truth2_nodes=0 wide_nodes=0",
            "session=14 op=abstain executed=false truth2_nodes=0 wide_nodes=0",
            "session=15 op=sum executed=true truth2_nodes=40 wide_nodes=20",
        ];
        assert_eq!(r.lines().count(), expected.len());
        for (marker, line) in expected.iter().zip(r.lines()) {
            assert_eq!(
                line,
                format!("SML_NUMERIC_ANF_REQUEST {marker} no_fallback=true")
            );
        }
        let wrong = run("--numeric-read-anf", &"0".repeat(64));
        assert!(!wrong.status.success() && wrong.stdout.is_empty());
        let wrong_journal = Command::new(env!("CARGO_BIN_EXE_sml-tutor-a5"))
            .arg("--numeric-read-anf")
            .arg(&weight)
            .arg(&pin)
            .arg(&input)
            .arg("0".repeat(64))
            .output()
            .unwrap();
        assert!(!wrong_journal.status.success() && wrong_journal.stdout.is_empty());
        assert_eq!(fs::read(&weight).unwrap(), bytes);
    }
}

#[test]
fn checked_numbers_are_an_explicit_reversible_read_policy() {
    let path = std::env::temp_dir().join(format!("sml-checked-numbers-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let temp = Temp(path);
    let data = "count?\t5 books.\t5\nsum?\t5 books. 2 books.\t7\ngap?\t5 books. 2 books.\t3\n";
    let bytes = fit_linked(data).unwrap().0.encode();
    let weight = temp.0.join("weights");
    fs::write(&weight, &bytes).unwrap();
    let pin = Digest::of(&bytes).to_hex();
    let input = temp.0.join("journal");
    let journal = concat!(
        "M\t20\tNina has 1 080 bolts. Ben has 7 bolts.\nQ\t-\tHow many bolts in total?\n",
        "M\t21\tNina has 1/2 box.\nQ\t-\tHow many boxes?\n",
    );
    fs::write(&input, journal).unwrap();
    let digest = Digest::of(journal.as_bytes()).to_hex();
    let run = |op: &str, checked: bool| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_sml-tutor-a5"));
        cmd.arg(op).arg(&weight).arg(&pin).arg(&input).arg(&digest);
        if checked {
            cmd.arg("--checked-numbers");
        }
        cmd.output().unwrap()
    };
    let legacy = rows(&run("--numeric-read-pinned", false));
    let native = run("--numeric-read-anf", true);
    let checked = rows(&native);
    assert_eq!(checked, rows(&run("--numeric-read-pinned", true)));
    assert_ne!(checked, legacy);
    assert_eq!(checked.len(), 2);
    assert!(checked[0].ends_with("0:20:0,1:20:1\t1087 [#0] [#1]"));
    assert!(checked[1].ends_with("abstain\t0\t\tI don't know."));
    let receipts = String::from_utf8(native.stderr).unwrap();
    assert!(receipts.contains("session=20 op=sum executed=true"));
    assert!(receipts.contains("session=21 op=abstain executed=false"));
    assert_eq!(legacy, rows(&run("--numeric-read-anf", false)));
    assert_eq!(fs::read(&weight).unwrap(), bytes);
}

//! `sml-tutor-a5 --episodic-read` end to end, on an image whose votes are all
//! zero: what is left is the memory of dated statements and the operations.
//! The learned lessons are private, see `scripts/episodic/check.sh`.
use sml_core::tutor::hash::Digest;
use sml_tutor::episodic::{
    engine::Engine,
    inference::{Judge, BITS, CLASSES},
    kinds::Kinds,
    reader::Reader,
    signature::Signatures,
    syntax::{Syntax, Votes, ARC_BITS, ARC_ROW, TAG_BITS, TAG_ROW},
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

struct Bench(PathBuf);
impl Drop for Bench {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl Bench {
    /// A private directory with the image, and the pin of the image.
    fn new(name: &str) -> (Self, String) {
        let dir = std::env::temp_dir().join(format!("sml-episodic-{name}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let votes = || Votes {
            tag: vec![0; TAG_ROW << TAG_BITS],
            arc: vec![0; ARC_ROW << ARC_BITS],
        };
        let image = Engine {
            reader: Reader::new(Signatures::new(vec![]), Kinds::default(), vec![0], 1.).unwrap(),
            syntax: Syntax::new([votes(), votes()], Default::default()).unwrap(),
            judge: Judge::new(vec![0; CLASSES << BITS]).unwrap(),
        }
        .encode();
        fs::write(dir.join("image"), &image).unwrap();
        (Self(dir), Digest::of(&image).to_hex())
    }
    fn read(&self, pin: &str, journal: &str) -> Output {
        fs::write(self.0.join("journal"), journal).unwrap();
        Command::new(env!("CARGO_BIN_EXE_sml-tutor-a5"))
            .args(["--episodic-read", "-", "-"])
            .arg(self.0.join("image") as PathBuf)
            .args([pin, "ccos"])
            .arg(Path::new(&self.0).join("journal"))
            .output()
            .unwrap()
    }
}
/// Operator, cited sessions and text of each output row.
fn rows(o: &Output) -> Vec<(String, Vec<String>, String)> {
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let text = String::from_utf8(o.stdout.clone()).unwrap();
    text.lines()
        .map(|l| {
            let c: Vec<_> = l.split('\t').collect();
            let cited = c[6].split(',').filter_map(|r| r.split(':').nth(1));
            let mut cited: Vec<_> = cited.map(String::from).collect();
            cited.sort();
            cited.dedup();
            (c[4].into(), cited, c[7].into())
        })
        .collect()
}

#[test]
fn a_question_joins_two_sessions_and_follows_a_correction() {
    let (bench, pin) = Bench::new("sessions");
    let facts = "\
M\t11\t2026-04-02 I ordered the gearbox on March 28, 2026.
M\t12\t2026-04-03 The seal arrived on April 2, 2026.
M\t13\t2026-04-09 I received the gearbox on April 7, 2026.
";
    let fixed = "M\t14\t2026-04-10 Correction: I ordered the gearbox on March 30, 2026 and not on March 28.\n";
    let ask = "R\t-\tHow many days passed between ordering and receiving the gearbox?\n";
    let got = rows(&bench.read(&pin, &format!("{facts}{ask}{fixed}{ask}")));
    assert_eq!(got.len(), 2);
    assert!(got[0].2.starts_with("10 days"));
    assert!(got[1].2.starts_with("8 days"));
    assert_eq!(got[0].1, ["11", "13"]);
    assert_eq!(got[1].1, ["11", "13", "14"]);
}

#[test]
fn an_unknown_object_is_refused_in_the_language_of_the_question() {
    let (bench, pin) = Bench::new("refusal");
    let journal = "\
M\t11\t2026-04-02 J’ai commandé le palan le 28/03/2026.
M\t12\t2026-04-09 J’ai reçu le palan le 07/04/2026.
R\t-\tCombien de jours se sont écoulés entre la commande et la réception de la turbine ?
R\t-\tQuel jour ai-je commandé la turbine ?
R\t-\tHow many days passed between ordering and receiving the turbine?
";
    let got = rows(&bench.read(&pin, journal));
    assert_eq!(got[0].2, "Je ne sais pas.");
    assert_eq!(got[1].2, "Je ne sais pas.");
    assert_eq!(got[2].2, "I don't know.");
    assert!(got.iter().all(|r| r.0 == "abstain" && r.1.is_empty()));
}

#[test]
fn a_wrong_pin_stops_before_the_first_answer() {
    let (bench, _) = Bench::new("pin");
    let o = bench.read(
        &"0".repeat(64),
        "M\t1\tThe valve is open.\nQ\t-\tIs it open?\n",
    );
    assert!(!o.status.success() && o.stdout.is_empty());
}

#[test]
fn a27_requires_both_pinned_artifacts_before_output() {
    let (bench, pin) = Bench::new("a27-required");
    let journal = bench.0.join("journal");
    fs::write(&journal, "M\t1\tThe valve is open.\nQ\t-\tIs it open?\n").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_sml-tutor-a5"))
        .args(["--a27-read", "-", "-"])
        .arg(bench.0.join("image"))
        .arg(pin)
        .arg(journal)
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("--a27-read requires both pinned images")
    );
}

#[test]
fn a26_default_selects_checked_epa_and_never_silently_drops_the_lessons() {
    let (bench, pin) = Bench::new("a26-default");
    let journal = bench.0.join("journal");
    fs::write(&journal, "M\t1\tThe valve is open.\nQ\t-\tIs it open?\n").unwrap();
    let command = || Command::new(env!("CARGO_BIN_EXE_sml-tutor-a5"));
    let no_lessons = command()
        .args(["--a26-read", "missing-model", &pin])
        .arg(&journal)
        .output()
        .unwrap();
    assert!(!no_lessons.status.success() && no_lessons.stdout.is_empty());
    assert!(String::from_utf8_lossy(&no_lessons.stderr)
        .contains("--a26-read IMAGE PIN EPISODIC PIN JOURNAL"));
    let wrong_model = command()
        .args(["--a26-read", "missing-model", &pin])
        .arg(bench.0.join("image"))
        .arg(&pin)
        .arg(&journal)
        .output()
        .unwrap();
    assert!(!wrong_model.status.success() && wrong_model.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&wrong_model.stderr);
    assert!(stderr.contains("a26_profile=checked_episodic_epa"));
    assert!(stderr.contains("episodic_load_us="));
    let baseline = command()
        .args([
            "--a26-baseline-read",
            "missing-model",
            &pin,
            "epa",
            "2",
            "1024",
        ])
        .arg(&journal)
        .output()
        .unwrap();
    let historical = command()
        .args(["--a26-read", "missing-model", &pin, "epa", "2", "1024"])
        .arg(&journal)
        .output()
        .unwrap();
    assert!(!baseline.status.success() && baseline.stdout.is_empty());
    assert!(!historical.status.success() && historical.stdout.is_empty());
    assert!(!String::from_utf8_lossy(&baseline.stderr).contains("episodic_load_us="));
    assert!(String::from_utf8_lossy(&historical.stderr).contains("a26_profile=baseline_explicit"));
}

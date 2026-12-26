//! `--nir-schedule WORKERS` end to end, on the public image whose votes are
//! all zero: the scheduled reader must print what the serial reader prints.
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
    fmt::Write as _,
    fs,
    path::PathBuf,
    process::{Command, Output},
};

struct Bench(PathBuf, String);
impl Drop for Bench {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl Bench {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("sml-schedule-{name}-{}", std::process::id()));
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
        Self(dir, Digest::of(&image).to_hex())
    }
    fn read(&self, journal: &str, workers: Option<&str>) -> Output {
        let path = self.0.join("journal");
        fs::write(&path, journal).unwrap();
        let mut c = Command::new(env!("CARGO_BIN_EXE_sml-tutor-a5"));
        c.args(["--supervised-read", "-", "-"])
            .arg(self.0.join("image"))
            .args([self.1.as_str(), "epa"])
            .arg(&path);
        if let Some(n) = workers {
            c.args(["--nir-schedule", n]);
        }
        c.output().unwrap()
    }
}
/// Everything but the elapsed time.
fn rows(o: &Output) -> Vec<String> {
    let text = String::from_utf8(o.stdout.clone()).unwrap();
    text.lines()
        .map(|l| l.split_once('\t').unwrap().1.to_owned())
        .collect()
}
fn receipt(o: &Output) -> String {
    let log = String::from_utf8_lossy(&o.stderr);
    let line = log.lines().find(|l| l.starts_with("NIR_SCHEDULE "));
    line.unwrap_or_else(|| panic!("{log}")).to_owned()
}
/// `n` conversations with their own dates, a question kept open, a
/// correction, a refusal and a hypothesis.
fn conversations(n: usize) -> String {
    let mut s = String::new();
    for i in 0..n {
        let day = 1 + i % 20;
        write!(
            s,
            "\
M\t{i}\t2026-04-02 I ordered the gearbox on March {day}, 2026.
M\t{b}\t2026-04-29 I received the gearbox on March {last}, 2026.
R\t-\tHow many days passed between ordering and receiving the gearbox?
M\t{b}\t2026-04-30 Correction: I ordered the gearbox on March {next}, 2026 and not on March {day}.
Q\t-\tHow many days passed between ordering and receiving the gearbox?
D\t{i},7,0,-,0,-\tThe valve is open.
Q\t-\tWhich day did I order the turbine?
M\t{i}\tThe valve {i} is open.
N\t-\tThe valve is open.
",
            b = i + 1000,
            last = day + 3 + i % 7,
            next = day + 1,
        )
        .unwrap();
    }
    s
}

#[test]
fn every_worker_count_prints_the_serial_answers_in_order() {
    let b = Bench::new("order");
    let journal = conversations(60);
    let serial = b.read(&journal, None);
    assert!(serial.status.success());
    let expected = rows(&serial);
    assert_eq!(expected.len(), 240);
    assert!(expected[0].contains("3 days") && expected[1].contains("2 days"));
    for workers in ["1", "3", "64"] {
        let o = b.read(&journal, Some(workers));
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        assert_eq!(rows(&o), expected, "{workers} workers");
        let r = receipt(&o);
        assert!(
            r.contains(&format!(
                "workers={workers} conversations=180 scheduled=180 direct=0"
            )),
            "{r}"
        );
    }
    assert!(!String::from_utf8_lossy(&serial.stderr).contains("NIR_SCHEDULE"));
}

#[test]
fn an_error_comes_after_the_same_answers() {
    let b = Bench::new("error");
    for bad in [
        "X\t-\tunknown\n",
        "M\t1\tIs it open?\n",
        "M\tsession\tThe valve is open.\n",
        "Q\t-\t \n",
        "Q\t-\tWithout an end of line?",
        "one column\n",
    ] {
        let journal = format!("{}{bad}{}", conversations(5), conversations(1));
        let (serial, planned) = (b.read(&journal, None), b.read(&journal, Some("4")));
        assert!(!serial.status.success() && !planned.status.success());
        assert_eq!(rows(&serial).len(), 20, "{bad:?}");
        assert_eq!(rows(&planned), rows(&serial), "{bad:?}");
        let last = |o: &Output| {
            let log = String::from_utf8_lossy(&o.stderr).into_owned();
            log.lines().last().unwrap().to_owned()
        };
        assert_eq!(last(&planned), last(&serial), "{bad:?}");
    }
}

#[test]
fn a_conversation_beyond_the_declared_memory_runs_directly() {
    let b = Bench::new("large");
    let mut journal = conversations(1);
    let text = "The valve of the northern pumping station is open today. ".repeat(40);
    for i in 0..60 {
        writeln!(journal, "M\t{i}\t2026-04-02 {}", text.trim_end()).unwrap();
    }
    for _ in 0..240 {
        journal.push_str("R\t-\tWhich day did I order the turbine?\n");
    }
    journal.push_str("Q\t-\tWhich day did I order the turbine?\n");
    journal.push_str(&conversations(1));
    let (serial, planned) = (b.read(&journal, None), b.read(&journal, Some("2")));
    assert!(planned.status.success());
    assert_eq!(rows(&planned), rows(&serial));
    let r = receipt(&planned);
    assert!(r.contains("conversations=7 scheduled=6 direct=1"), "{r}");
}

/// One fact and very many open questions: nothing may be held until the end.
#[test]
fn a_very_long_conversation_is_answered_row_by_row() {
    use std::io::{BufRead, BufReader, Read};
    let b = Bench::new("long");
    let mut journal = String::from("M\t1\t2026-04-02 I ordered the gearbox on March 28, 2026.\n");
    for _ in 0..5_000 {
        journal.push_str("R\t-\tWhen did I order the gearbox?\n");
    }
    let (serial, planned) = (b.read(&journal, None), b.read(&journal, Some("2")));
    assert_eq!(rows(&planned).len(), 5_000);
    assert_eq!(rows(&planned), rows(&serial));
    assert!(receipt(&planned).contains("conversations=1 scheduled=0 direct=1"));
    // The first answer comes while the reader is blocked on a full pipe, long
    // before the last question is answered.
    let path = b.0.join("journal");
    let mut child = Command::new(env!("CARGO_BIN_EXE_sml-tutor-a5"))
        .args(["--supervised-read", "-", "-"])
        .arg(b.0.join("image"))
        .args([b.1.as_str(), "epa"])
        .arg(&path)
        .args(["--nir-schedule", "2"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut first = String::new();
    out.read_line(&mut first).unwrap();
    assert!(first.contains("2026-03-28"));
    let running = child.try_wait().unwrap().is_none();
    let mut rest = String::new();
    out.read_to_string(&mut rest).unwrap();
    assert!(child.wait().unwrap().success());
    assert!(running);
    assert_eq!(rest.lines().count(), 4_999);
}

#[test]
fn an_unfinished_conversation_is_answered_too() {
    let b = Bench::new("open");
    let journal = "\
M\t1\t2026-04-02 I ordered the gearbox on March 28, 2026.
R\t-\tWhen did I order the gearbox?
M\t1\t2026-04-03 I ordered the belt on March 30, 2026.
";
    let (serial, planned) = (b.read(journal, None), b.read(journal, Some("2")));
    assert!(rows(&serial)[0].contains("2026-03-28"));
    assert_eq!(rows(&planned), rows(&serial));
    // An empty journal has nothing to schedule.
    let empty = b.read("", Some("2"));
    assert!(empty.status.success() && empty.stdout.is_empty());
}

#[test]
fn worker_counts_out_of_bounds_are_refused_before_any_answer() {
    let b = Bench::new("bounds");
    for n in ["0", "65", "-1", "two", ""] {
        let o = b.read(&conversations(1), Some(n));
        assert!(!o.status.success() && o.stdout.is_empty(), "{n:?}");
    }
}

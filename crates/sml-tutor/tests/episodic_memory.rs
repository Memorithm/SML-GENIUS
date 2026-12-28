//! `--memory FILE` end to end, on the public image whose votes are all zero:
//! facts must survive a question, a restart and an interrupted write, and a
//! changed file must never be read as a memory.
use sml_core::tutor::hash::Digest;
use sml_tutor::episodic::{
    engine::{Conversation, Engine, NliOutcome, Outcome},
    inference::{Judge, BITS, CLASSES},
    kinds::Kinds,
    reader::Reader,
    signature::Signatures,
    syntax::{Syntax, Votes, ARC_BITS, ARC_ROW, TAG_BITS, TAG_ROW},
};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Child, Command, Output, Stdio},
};

fn engine() -> Engine {
    let votes = || Votes {
        tag: vec![0; TAG_ROW << TAG_BITS],
        arc: vec![0; ARC_ROW << ARC_BITS],
    };
    Engine {
        reader: Reader::new(Signatures::new(vec![]), Kinds::default(), vec![0], 1.).unwrap(),
        syntax: Syntax::new([votes(), votes()], Default::default()).unwrap(),
        judge: Judge::new(vec![0; CLASSES << BITS]).unwrap(),
    }
}
#[test]
fn inventory_requires_a_complete_premise_and_an_explicit_policy() {
    use sml_tutor::episodic::operations::extended::ir::characterization::{Mode, Model, Refusal};
    let m = Model::fit(include_str!(
        "../../../scripts/episodic/astra/inventory.jsonl"
    ))
    .unwrap();
    let e = engine();
    let mut talk = Conversation::new(&e);
    talk.observe(0, "Uma had 35 pins.");
    talk.observe(1, "Uma gave 4 pins to Ada.");
    let q = "How many pins does Uma have now?";
    assert_eq!(
        talk.ask_inventory(&m, q, 4000, Mode::Off).unwrap().refusal,
        Some(Refusal::Untrained)
    );
    assert_eq!(
        talk.ask_inventory(&m, q, 4000, Mode::Learned)
            .unwrap()
            .answer
            .as_deref(),
        Some("31")
    );
    talk.observe(2, &"X".repeat(2048));
    assert_eq!(
        talk.ask_inventory(&m, q, 4000, Mode::Learned).unwrap_err(),
        Refusal::Source
    );
    assert_eq!(
        Conversation::lasting(&e)
            .ask_inventory(&m, q, 4000, Mode::Learned)
            .unwrap_err(),
        Refusal::Source
    );
}
struct Bench(PathBuf, String);
impl Drop for Bench {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl Bench {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("sml-memory-{name}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let image = engine().encode();
        fs::write(dir.join("image"), &image).unwrap();
        Self(dir, Digest::of(&image).to_hex())
    }
    fn memory(&self) -> PathBuf {
        self.0.join("memory")
    }
    fn command(&self, journal: &str) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_sml-tutor-a5"));
        c.args(["--supervised-read", "-", "-"])
            .arg(self.0.join("image"))
            .args([self.1.as_str(), "epa", journal]);
        c
    }
    /// Without a memory: the historical command.
    fn plain(&self, journal: &str) -> Output {
        let path = self.0.join("journal");
        fs::write(&path, journal).unwrap();
        self.command(path.to_str().unwrap()).output().unwrap()
    }
    /// One new process with the memory.
    fn read(&self, journal: &str) -> Output {
        let path = self.0.join("journal");
        fs::write(&path, journal).unwrap();
        self.command(path.to_str().unwrap())
            .arg("--memory")
            .arg(self.memory())
            .output()
            .unwrap()
    }
    fn live(&self) -> Child {
        self.command("-")
            .arg("--memory")
            .arg(self.memory())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap()
    }
}
/// Everything but the elapsed time.
fn rows(o: &Output) -> Vec<String> {
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let text = String::from_utf8(o.stdout.clone()).unwrap();
    text.lines()
        .map(|l| l.split_once('\t').unwrap().1.to_owned())
        .collect()
}
fn error(o: &Output) -> String {
    assert!(!o.status.success() && o.stdout.is_empty());
    String::from_utf8_lossy(&o.stderr).into_owned()
}
const ORDERED: &str = "M\t11\t2026-04-02 I ordered the gearbox on March 28, 2026.\n";
const RECEIVED: &str = "M\t13\t2026-04-09 I received the gearbox on April 7, 2026.\n";
const FIXED: &str =
    "M\t14\t2026-04-10 Correction: I ordered the gearbox on March 30, 2026 and not on March 28.\n";
const ASK: &str = "Q\t-\tHow many days passed between ordering and receiving the gearbox?\n";

#[test]
fn a_question_no_longer_erases_the_memory() {
    let b = Bench::new("question");
    let journal = format!("{ORDERED}{RECEIVED}{ASK}{ASK}");
    // The historical grammar is kept: `Q` ends its conversation.
    let old = rows(&b.plain(&journal));
    assert!(old[0].contains("10 days") && old[1].ends_with("I don't know."));
    let new = rows(&b.read(&journal));
    assert!(new[0].contains("10 days"));
    assert_eq!(new[0], new[1]);
    assert_eq!(new[0], old[0]);
}

#[test]
fn several_processes_answer_like_one_long_conversation() {
    let b = Bench::new("restart");
    let parts = [
        format!("{ORDERED}{RECEIVED}{ASK}"),
        format!("{ASK}{FIXED}"),
        ASK.to_owned(),
    ];
    let got: Vec<_> = parts.iter().flat_map(|p| rows(&b.read(p))).collect();
    assert!(got[2].contains("8 days") && got[2].contains("14"));
    let one = parts.concat().replace("Q\t", "R\t");
    assert_eq!(got, rows(&b.plain(&one)));
}

#[test]
fn replaying_a_journal_adds_no_second_fact() {
    let b = Bench::new("replay");
    let journal = "\
M\t1\t2026-04-02 I spent 3 hours on the boiler.
M\t2\t2026-04-03 I spent 2 hours on the boiler.
Q\t-\tHow many hours did I spend on the boiler in total?
";
    let first = rows(&b.read(journal));
    assert!(first[0].contains("5 hours"), "{first:?}");
    let size = fs::metadata(b.memory()).unwrap().len();
    assert_eq!(rows(&b.read(journal)), first);
    assert_eq!(fs::metadata(b.memory()).unwrap().len(), size);
    // The same words in another session are another observation.
    b.read("M\t3\t2026-04-03 I spent 2 hours on the boiler.\n");
    assert!(fs::metadata(b.memory()).unwrap().len() > size);
}

#[test]
fn a_live_session_answers_at_once_and_survives_a_kill() {
    let b = Bench::new("live");
    let mut child = b.live();
    let mut say = child.stdin.take().unwrap();
    let mut hear = BufReader::new(child.stdout.take().unwrap()).lines();
    write!(say, "{ORDERED}{RECEIVED}{ASK}").unwrap();
    say.flush().unwrap();
    assert!(hear.next().unwrap().unwrap().contains("10 days"));
    // A second writer would interleave two chains.
    assert!(error(&b.read(ASK)).contains("used by another process"));
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(rows(&b.read(ASK))[0].contains("10 days"));
}

#[test]
fn an_interrupted_write_is_dropped_and_reported() {
    let b = Bench::new("interrupted");
    b.read(&format!("{ORDERED}{RECEIVED}"));
    let whole = fs::read(b.memory()).unwrap();
    // Every possible length of the second observation.
    let line = whole[..whole.len() - 1]
        .iter()
        .rposition(|c| *c == b'\n')
        .unwrap()
        + 1;
    for cut in [line + 1, line + 70, whole.len() - 1] {
        fs::write(b.memory(), &whole[..cut]).unwrap();
        let o = b.read(&format!("{RECEIVED}{ASK}"));
        assert!(rows(&o)[0].contains("10 days"));
        assert!(String::from_utf8_lossy(&o.stderr)
            .contains(&format!("episodic_memory_interrupted_bytes={}", cut - line)));
        assert_eq!(fs::read(b.memory()).unwrap(), whole);
    }
    // Interrupted while the file was created.
    fs::write(b.memory(), &whole[..9]).unwrap();
    assert!(rows(&b.read(&format!("{ORDERED}{RECEIVED}{ASK}")))[0].contains("10 days"));
    assert_eq!(fs::read(b.memory()).unwrap(), whole);
}

#[test]
fn a_changed_memory_is_refused_and_left_as_it_is() {
    let b = Bench::new("changed");
    b.read(&format!("{ORDERED}{RECEIVED}{FIXED}"));
    let whole = String::from_utf8(fs::read(b.memory()).unwrap()).unwrap();
    let lines: Vec<_> = whole.split_inclusive('\n').collect();
    let changed = [
        whole.replacen("March 28", "March 27", 1),
        whole.replacen("\t11\t", "\t12\t", 1),
        [lines[0], lines[2], lines[3]].concat(),
        [lines[0], lines[2], lines[1], lines[3]].concat(),
    ];
    for text in changed {
        assert_ne!(text, whole);
        fs::write(b.memory(), &text).unwrap();
        assert!(error(&b.read(ASK)).contains("damaged episodic memory at observation 1"));
        assert_eq!(fs::read_to_string(b.memory()).unwrap(), text);
    }
    // Any other file is never taken for a memory, nor written to.
    fs::write(b.memory(), "notes of somebody\n").unwrap();
    assert!(error(&b.read(ORDERED)).contains("not an episodic memory"));
    assert_eq!(
        fs::read_to_string(b.memory()).unwrap(),
        "notes of somebody\n"
    );
}

#[test]
fn a_refused_row_is_not_remembered() {
    let b = Bench::new("refused");
    b.read(ORDERED);
    let before = fs::read(b.memory()).unwrap();
    for row in [
        "M\t2\tIs it open?\n",
        "M\tx\tThe valve is open.\n",
        "D\t1,7,0,-,0,-\tThe valve is open.\n",
        "T\t1\t1\n",
        "E\tsupport\t1,2,1\n",
    ] {
        assert!(!b.read(row).status.success(), "{row}");
        assert_eq!(fs::read(b.memory()).unwrap(), before, "{row}");
    }
}

#[cfg(unix)]
#[test]
fn a_new_memory_is_private_to_its_owner() {
    use std::os::unix::fs::PermissionsExt;
    let b = Bench::new("private");
    b.read(ORDERED);
    let mode = fs::metadata(b.memory()).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[test]
fn a_hypothesis_is_compared_with_the_statements_about_it() {
    let engine = engine();
    let facts = [
        "The entrance fee is 12 euros.",
        "The cable does not vibrate.",
        "Marta painted the chapel.",
    ];
    let seen = |mut talk: Conversation| {
        for (i, f) in facts.iter().enumerate() {
            talk.observe(i as u64, f);
        }
        match talk.judge_outcome("The cable vibrates.") {
            NliOutcome::Answer(j) => j.evidence,
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(seen(Conversation::new(&engine)), [(0, 0), (1, 1), (2, 2)]);
    assert_eq!(seen(Conversation::lasting(&engine)), [(1, 1)]);
}

/// Answer text without citations, from a journal conversation and from a
/// lasting memory.
fn both(engine: &Engine, facts: &[&str], question: &str) -> [Option<String>; 2] {
    [Conversation::new(engine), Conversation::lasting(engine)].map(|mut talk| {
        for (i, f) in facts.iter().enumerate() {
            talk.observe(i as u64, f);
        }
        match talk.ask_checked(question) {
            Outcome::Answer(a) => Some(a.text.split(" [#").next().unwrap().to_owned()),
            _ => None,
        }
    })
}

#[test]
fn a_lasting_memory_does_not_guess_among_equal_readings() {
    let engine = engine();
    let facts = [
        "2026-04-02 Marta and Omar carried the heavy oak table to the chapel.",
        "2026-04-03 Lina and Hugo washed the red car behind the barn.",
    ];
    // No vote tells the readings apart, and the statement covers only a part
    // of the question.
    let [plain, lasting] = both(&engine, &facts, "Who designed the oak table?");
    assert!(plain.is_some());
    assert_eq!(lasting, None);
    // Nor when the statement covers the whole question: asked again, no
    // reading holds.
    let [plain, lasting] = both(&engine, &facts, "Who washed the red car?");
    assert!(plain.is_some());
    assert_eq!(lasting, None);
    // A note with few readings keeps its answer.
    let [plain, lasting] = both(&engine, &["Lina washed"], "Who washed the car?");
    assert!(plain.is_some());
    assert_eq!(lasting.as_deref(), Some("Lina washed"));
}

#[test]
fn a_value_told_about_another_object_is_no_answer() {
    let engine = engine();
    let facts = [
        "2026-04-02 The barn cost 500 euros.",
        "2026-04-03 The canoe is red.",
    ];
    let [_, lasting] = both(&engine, &facts, "How much did the canoe cost?");
    assert_eq!(lasting, None);
    let [_, lasting] = both(&engine, &facts, "How much did the barn cost?");
    assert_eq!(lasting.as_deref(), Some("500 €"));
}

#[test]
fn the_day_of_a_note_dates_only_what_the_note_tells() {
    let engine = engine();
    let ask = |fact: &str, q: &str| both(&engine, &[fact], q);
    let q = "When did I sell the tent?";
    for fact in [
        "2026-04-02 I might sell the tent.",
        "2026-04-02 Omar sold me the tent.",
        "2026-04-02 If the car breaks, I will sell the tent.",
    ] {
        assert_eq!(ask(fact, q)[1], None, "{fact}");
    }
    let dated = "2026-04-02 I sold the tent on March 28, 2026.";
    assert_eq!(ask(dated, q)[1].as_deref(), Some("2026-03-28"));
    // This public parser has no votes and finds no action: the undated note
    // answers in a journal, and the lasting memory abstains. With the real
    // lessons it answers, see docs/SML-TUTOR-MEMOIRE-DURABLE.md.
    let told = ask("2026-04-02 I sold the tent.", q);
    assert_eq!(told, [Some("April 2nd".to_owned()), None]);
}

#[cfg(unix)]
#[test]
fn existing_memory_must_be_private_and_unaliased_before_any_write() {
    use std::os::unix::fs::{symlink, PermissionsExt};

    let b = Bench::new("memory-identity");
    assert!(b.read(ORDERED).status.success());
    let saved = fs::read(b.memory()).unwrap();

    fs::set_permissions(b.memory(), fs::Permissions::from_mode(0o644)).unwrap();
    assert!(error(&b.read(RECEIVED)).contains("private"));
    assert_eq!(fs::read(b.memory()).unwrap(), saved);
    fs::set_permissions(b.memory(), fs::Permissions::from_mode(0o600)).unwrap();

    let alias = b.0.join("alias");
    fs::hard_link(b.memory(), &alias).unwrap();
    assert!(error(&b.read(RECEIVED)).contains("unaliased"));
    assert_eq!(fs::read(&alias).unwrap(), saved);
    fs::remove_file(&alias).unwrap();

    let kept = b.0.join("kept");
    fs::rename(b.memory(), &kept).unwrap();
    symlink(&kept, b.memory()).unwrap();
    assert!(error(&b.read(RECEIVED)).contains("unaliased"));
    assert_eq!(fs::read(&kept).unwrap(), saved);
    fs::remove_file(b.memory()).unwrap();
    fs::rename(&kept, b.memory()).unwrap();
    assert!(b.read(RECEIVED).status.success());
}

#[test]
fn needed_inventory_consumes_a_complete_premise_only() {
    use sml_tutor::episodic::operations::extended::ir::characterization::{
        necessity::{Policy, Selector},
        Model, Refusal,
    };
    let reader = Model::fit(include_str!(
        "../../../scripts/episodic/astra/inventory.jsonl"
    ))
    .unwrap();
    let f = Selector::fit(
        include_str!("../../../scripts/episodic/astra/necessity.jsonl"),
        Policy::Joint,
    )
    .unwrap();
    let e = engine();
    let mut talk = Conversation::new(&e);
    talk.observe(0, "Léa avait 35 graines.");
    talk.observe(1, "Léa donne 4 graines à Guy.");
    let q = "Combien de graines possède Léa maintenant ?";
    let d = talk.ask_needed_inventory(&f, &reader, q, 4000).unwrap();
    assert_eq!(d.inventory.answer.as_deref(), Some("31"));
    assert_eq!(talk.statements(), 2);
    talk.observe(2, &"X".repeat(2048));
    for t in [talk, Conversation::lasting(&e)] {
        assert_eq!(
            t.ask_needed_inventory(&f, &reader, q, 4000).unwrap_err(),
            Refusal::Source
        );
    }
}

#[test]
fn dependent_inventory_cannot_use_a_partial_conversation() {
    use sml_tutor::episodic::operations::extended::ir::characterization::{
        dependencies::{Model, Use},
        Refusal,
    };
    let m = Model::fit(include_str!(
        "../../../scripts/episodic/astra/dependencies.jsonl"
    ))
    .unwrap();
    let e = engine();
    let mut talk = Conversation::new(&e);
    talk.observe(0, "Nina avait 21 cartes.");
    talk.observe(1, "Nina en donne 6.");
    talk.observe(2, "Elle en reçoit 3.");
    let q = "Combien de cartes possède Nina maintenant ?";
    let off = talk
        .ask_dependent_inventory(&m, q, Use::Surface, 4000)
        .unwrap();
    assert!(off.answer.is_none() && off.proof.gates == 0);
    let on = talk
        .ask_dependent_inventory(&m, q, Use::Both, 4000)
        .unwrap();
    assert_eq!(on.answer.as_deref(), Some("18"));
    assert_eq!(talk.statements(), 3);
    talk.observe(3, &"X".repeat(2048));
    for t in [talk, Conversation::lasting(&e)] {
        assert_eq!(
            t.ask_dependent_inventory(&m, q, Use::Both, 4000)
                .unwrap_err(),
            Refusal::Source
        );
    }
}

#[test]
fn unit_flow_uses_both_sources_and_the_whole_conversation() {
    use sml_tutor::episodic::operations::extended::ir::characterization::{
        bridge::{Mode, Model},
        Refusal,
    };
    let m = Model::fit(include_str!(
        "../../../scripts/episodic/astra/bridges.jsonl"
    ))
    .unwrap();
    let e = engine();
    let mut talk = Conversation::new(&e);
    talk.observe(0, "Every tub holds 3 packets.");
    talk.observe(1, "Each packet contains 9 stamps.");
    let q = "If there are 5 tubs, how many stamps are there?";
    let off = talk.ask_unit_flow(&m, q, Mode::Local, 4000).unwrap();
    assert!(off.answer.is_none() && off.gates == 0);
    let on = talk.ask_unit_flow(&m, q, Mode::Both, 4000).unwrap();
    assert_eq!(on.answer.as_deref(), Some("135"));
    assert_eq!(on.plan.path, [2, 0, 1]);
    talk.observe(2, &"X".repeat(2048));
    for t in [talk, Conversation::lasting(&e)] {
        assert_eq!(
            t.ask_unit_flow(&m, q, Mode::Both, 4000).unwrap_err(),
            Refusal::Source
        );
    }
}

#[test]
fn necessity_audit_requires_the_same_complete_conversation() {
    use sml_tutor::episodic::operations::extended::ir::characterization::{
        bridge::{Mode, Model, Policy},
        Refusal,
    };
    let m = Model::fit(include_str!(
        "../../../scripts/episodic/astra/bridges.jsonl"
    ))
    .unwrap();
    let e = engine();
    let mut talk = Conversation::new(&e);
    talk.observe(0, "Every tub holds 3 packets.");
    talk.observe(1, "Each packet contains 9 stamps.");
    let q = "If there are 0 tubs, how many stamps are there?";
    let audit = talk
        .audit_unit_flow(&m, q, Mode::Both, Policy::Isolate)
        .unwrap();
    assert_eq!(audit.certificate.unwrap().indispensable, [2]);
    talk.observe(2, &"X".repeat(2048));
    for t in [talk, Conversation::lasting(&e)] {
        assert_eq!(
            t.audit_unit_flow(&m, q, Mode::Both, Policy::Isolate)
                .unwrap_err(),
            Refusal::Source
        );
    }
}

#[test]
fn transfer_questions_reuse_only_the_complete_conversation() {
    use sml_tutor::episodic::operations::extended::ir::characterization::{
        transfer::Mode, Model, Refusal,
    };
    let m = Model::fit(include_str!(
        "../../../scripts/episodic/astra/inventory.jsonl"
    ))
    .unwrap();
    let e = engine();
    let mut talk = Conversation::new(&e);
    talk.observe(0, "Uma had 35 pins.");
    talk.observe(1, "Ada had 5 pins.");
    talk.observe(2, "Uma gave 4 pins to Ada.");
    let q = "How many pins do Uma and Ada have now?";
    assert_eq!(
        talk.ask_transfers(&m, q, Mode::Both, 4000)
            .unwrap()
            .answer
            .as_deref(),
        Some("40")
    );
    assert_eq!(
        talk.ask_transfers(&m, "How many pins does Ada have now?", Mode::Both, 4000)
            .unwrap()
            .answer
            .as_deref(),
        Some("9")
    );
    talk.observe(3, &"X".repeat(2048));
    for t in [talk, Conversation::lasting(&e)] {
        assert_eq!(
            t.ask_transfers(&m, q, Mode::Both, 4000).unwrap_err(),
            Refusal::Source
        );
    }
}

#[test]
fn comparison_rejects_partial_or_persistent_memory() {
    use sml_tutor::episodic::operations::extended::ir::characterization::{
        comparison::{Mode, Model},
        Refusal,
    };
    let m = Model::fit(include_str!(
        "../../../scripts/episodic/astra/comparisons.jsonl"
    ))
    .unwrap();
    let e = engine();
    let mut talk = Conversation::new(&e);
    talk.observe(0, "Uma has twice as many pins as Sam.");
    talk.observe(1, "Sam has 5 pins.");
    let q = "How many pins do Uma and Sam have together?";
    assert_eq!(
        talk.ask_comparison(&m, q, Mode::Both, 4000)
            .unwrap()
            .answer
            .as_deref(),
        Some("15")
    );
    talk.observe(2, &"X".repeat(2048));
    for t in [talk, Conversation::lasting(&e)] {
        assert_eq!(
            t.ask_comparison(&m, q, Mode::Both, 4000).unwrap_err(),
            Refusal::Source
        );
    }
}

#[test]
fn binding_requires_complete_ephemeral_memory() {
    use sml_tutor::episodic::operations::extended::ir::characterization::{
        comparison::binding::{Model, Route},
        Refusal,
    };
    let m = Model::fit(
        include_str!("../../../scripts/episodic/astra/comparisons.jsonl"),
        include_str!("../../../scripts/episodic/astra/bindings.jsonl"),
    )
    .unwrap();
    let e = engine();
    let mut talk = Conversation::new(&e);
    talk.observe(0, "Elle makes 6 candles every 2 hours.");
    let q = "How many candles does Elle make in 10 hours?";
    assert_eq!(
        talk.ask_bound(&m, q, Route::All, 4000)
            .unwrap()
            .1
            .answer
            .as_deref(),
        Some("30")
    );
    talk.observe(1, &"X".repeat(2048));
    for t in [talk, Conversation::lasting(&e)] {
        assert_eq!(
            t.ask_bound(&m, q, Route::All, 4000).unwrap_err(),
            Refusal::Source
        );
    }
}

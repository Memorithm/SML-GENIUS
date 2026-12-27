//! No private images, no external services and no benchmark labels.
use sml_core::tutor::hash::Digest;
use sml_tutor::episodic::operations::{extended::plans::PlanBank, fit_linked};
use std::process::Command;

const LESSON:&str="How many cats?\tI own 8 cats.\t8\nHow many altogether?\tI own 9 cats. She owns 4 dogs.\t13\nHow many more?\tI own 9 cats. She owns 4 dogs.\t5\n";
const TRAIN:&str="How many stones are in the basket?\tThe basket has 13 gray stones and 5 white stones.\t18\nHow many stones are in the basket?\tThe basket has 21 gray stones and 8 white stones.\t29\nHow many stones remain in the basket?\tThe basket has 13 stones and the child removed 5 stones.\t8\nHow many stones remain in the basket?\tThe basket has 21 stones and the child removed 8 stones.\t13\n";
const CURRICULUM: &str = include_str!("data/numeric-skills.tsv");
const OWNERS:&str="How many apples does Hugo have?\tLea has 8 apples. Hugo has 3 more apples than Lea.\t11\nHow many pebbles does Tim have?\tEva has 10 pebbles. Tim has 4 fewer pebbles than Eva.\t6\n";
const QUESTION: &str = "How many books does Rosie have?";
const PASSAGE: &str = "Rosie has 7 more books than Lea. Together they have 31 books.";

#[test]
fn separate_task_memory_reloads_and_detects_partial_overlap() {
    let selector = fit_linked(LESSON).unwrap().0;
    for base in [
        PlanBank::fit(TRAIN).unwrap(),
        PlanBank::fit_relations(TRAIN).unwrap(),
    ] {
        let before = base.encode().unwrap();
        let initial = base.fit_skills(OWNERS).unwrap();
        let first = initial.predict(&selector, QUESTION, PASSAGE);
        let answer = first.0.as_ref().unwrap();
        assert_eq!(answer.text, "19");
        assert_eq!(answer.evidence, [0, 1]);
        let next = initial.fit_skills(CURRICULUM).unwrap();
        let raw = next.encode().unwrap();
        let new = PlanBank::decode(&raw, Digest::of(&raw)).unwrap();
        assert_eq!(new.predict(&selector, QUESTION, PASSAGE), first);
        assert_eq!(before, base.encode().unwrap());
        assert_eq!(
            raw,
            base.fit_skills(OWNERS)
                .unwrap()
                .fit_skills(CURRICULUM)
                .unwrap()
                .encode()
                .unwrap()
        );
        assert!(new.fit_skills(&OWNERS.replace("11", "25")).is_err());
        assert!(new
            .fit_skills(&format!("{CURRICULUM}{CURRICULUM}"))
            .is_err());
        let overlap = format!(
            "{QUESTION}\t{PASSAGE}\t19\n{}\n",
            OWNERS.lines().next().unwrap().replace("11", "42")
        );
        assert!(new.evaluate(&selector, &overlap).is_err());
        assert!(base.retention(&new, &selector, &overlap).is_err());
        assert!(PlanBank::decode(&raw, Digest::ZERO).is_none());
        for (field, val) in [
            ("parent", serde_json::json!("0".repeat(64))),
            ("seen", serde_json::json!([])),
            ("tasks", serde_json::json!({"Owners":{"seen":1,"exact":2}})),
        ] {
            let mut json: serde_json::Value = serde_json::from_slice(&raw).unwrap();
            json["skills"][field] = val;
            let bytes = serde_json::to_vec(&json).unwrap();
            assert!(PlanBank::decode(&bytes, Digest::of(&bytes)).is_none());
        }
    }
}

#[test]
fn a_single_vote_never_overrides_an_existing_bank() {
    let selector = fit_linked(LESSON).unwrap().0;
    let base = PlanBank::fit(TRAIN).unwrap();
    let partial = base.fit_skills(OWNERS.lines().next().unwrap()).unwrap();
    assert_eq!(
        base.predict(&selector, QUESTION, PASSAGE),
        partial.predict(&selector, QUESTION, PASSAGE)
    );
    let trained = partial.fit_skills(OWNERS.lines().nth(1).unwrap()).unwrap();
    assert_eq!(
        trained
            .predict(&selector, QUESTION, PASSAGE)
            .0
            .unwrap()
            .text,
        "19"
    );
    assert!(base.fit_skills("").is_err());
    assert!(base.fit_skills("q\tp\t3\textra").is_err());
    assert!(base.fit_skills("q\tp\t1000000").is_err());
}

#[test]
fn exact_destination_on_off_replay_and_create_new() {
    let dir = std::env::temp_dir().join(format!("numeric-skills-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let write = |name: &str, data: &[u8]| {
        std::fs::write(dir.join(name), data).unwrap();
        Digest::of(data).to_hex()
    };
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_sml-tutor-a5"))
            .args(args)
            .current_dir(&dir)
            .output()
            .unwrap()
    };
    let lesson = write("ops", &fit_linked(LESSON).unwrap().0.encode());
    let base = write("base", &PlanBank::fit(TRAIN).unwrap().encode().unwrap());
    let labels = write("labels", OWNERS.as_bytes());
    let journal = write(
        "journal",
        format!("M\t1\t{PASSAGE}\nQ\t-\t{QUESTION}\n").as_bytes(),
    );
    let fit = [
        "--numeric-skill-fit",
        "labels",
        &labels,
        "base",
        &base,
        "new",
    ];
    assert!(run(&fit).status.success());
    assert!(!run(&fit).status.success());
    let pin = Digest::of(&std::fs::read(dir.join("new")).unwrap()).to_hex();
    let read = |b: &str, d: &str| {
        let r = run(&[
            "--numeric-plan-read",
            "ops",
            &lesson,
            "journal",
            &journal,
            b,
            d,
        ]);
        assert!(r.status.success());
        String::from_utf8(r.stdout)
            .unwrap()
            .split_once('\t')
            .unwrap()
            .1
            .to_owned()
    };
    let baseline = read("base", &base);
    let next = read("new", &pin);
    assert_eq!(baseline, read("base", &base));
    assert_ne!(baseline, next);
    assert!(next.contains("owner_equations") && next.ends_with("19 [#0] [#1]\n"));
    let panel=write("guard",format!("{QUESTION}\t{PASSAGE}\t19\nHow many cats are there?\tThere are either 5 or 8 cats.\tI don't know.\n").as_bytes());
    let guard = |l: &str, ld: &str, r: &str, rd: &str| {
        run(&[
            "--numeric-plan-guard",
            "ops",
            &lesson,
            "guard",
            &panel,
            l,
            ld,
            r,
            rd,
        ])
    };
    let g = guard("base", &base, "new", &pin);
    assert!(g.status.success());
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&g.stdout).unwrap()["gains"],
        serde_json::json!([0])
    );
    assert!(!guard("new", &pin, "base", &base).status.success());
    std::fs::remove_dir_all(dir).unwrap();
}

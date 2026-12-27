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

#[test]
fn constraint_image_is_bound_to_the_exact_v3_parent() {
    let selector = fit_linked(LESSON).unwrap().0;
    for base in [
        PlanBank::fit(TRAIN).unwrap(),
        PlanBank::fit_relations(TRAIN).unwrap(),
    ] {
        let v3 = base.fit_skills(OWNERS).unwrap();
        assert!(base.with_constraints("all").is_err());
        let raw = v3.encode().unwrap();
        let parent = || PlanBank::decode(&raw, Digest::of(&raw)).unwrap();
        assert!(parent().with_constraints("other").is_err());
        for mode in ["time", "ledger", "measure", "rates", "all", "wording"] {
            let v4 = parent().with_constraints(mode).unwrap();
            let bytes = v4.encode().unwrap();
            let bank = PlanBank::decode(&bytes, Digest::of(&bytes)).unwrap();
            assert!(bank.fit_skills(CURRICULUM).is_err());
            for (q, p) in [
                (QUESTION, PASSAGE),
                (
                    "How much change does Mia get?",
                    "Mia bought 2 books at $5 each. She had one $50 bill.",
                ),
                (
                    "How old is Dev now?",
                    "Dev is 3 years older than Sol. Sol is 4 years younger than Dev.",
                ),
                ("How many books?", "There are either 5 or 8 books."),
            ] {
                assert_eq!(bank.predict(&selector, q, p), v3.predict(&selector, q, p));
            }
            assert!(bank.with_constraints(mode).is_err());
            let mut env: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(env["constraint"]["parent"], Digest::of(&raw).to_hex());
            env["constraint"]["parent"] = serde_json::json!("0".repeat(64));
            let bad = serde_json::to_vec(&env).unwrap();
            assert!(PlanBank::decode(&bad, Digest::of(&bad)).is_none());
        }
        assert_eq!(v3.encode().unwrap(), raw);
    }
}

#[test]
fn constraint_cli_uses_only_the_pinned_parent_and_journal() {
    let dir = std::env::temp_dir().join(format!("numeric-constraints-{}", std::process::id()));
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
    let base = write(
        "base",
        &PlanBank::fit(TRAIN)
            .unwrap()
            .fit_skills(OWNERS)
            .unwrap()
            .encode()
            .unwrap(),
    );
    let journal=write("journal",b"M\t1\tIn 4 years, Dev will be twice as old as Sol. Sol is 11 years old.\nQ\t-\tHow old is Dev now?\n");
    let build =
        |pin: &str, mode: &str| run(&["--numeric-constraint-bank", "base", pin, mode, "new"]);
    assert!(!build(&Digest::ZERO.to_hex(), "all").status.success());
    assert!(!build(&base, "unknown").status.success());
    assert!(!dir.join("new").exists());
    assert!(build(&base, "all").status.success());
    assert!(!build(&base, "time").status.success());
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
    let off = read("base", &base);
    let on = read("new", &pin);
    assert_eq!(off, read("base", &base));
    assert_ne!(off, on);
    assert!(
        on.contains("age_at_date") && on.ends_with("26 [#0] [#1]\n"),
        "{on}"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn paired_interventions_preserve_controls_and_identify_each_contribution() {
    // Change the question, price order or unit while holding other facts
    // fixed. Expected values are computed independently from the parameters.
    let mut cases =
        String::from("How many cats are there?\tThere are either 5 or 8 cats.\tI don't know.\n");
    for i in 1..=8 {
        let age = 10 + i;
        let years = i + 1;
        for (reference, expected) in [("", 2 * age + years), (" is now", 2 * age - years)] {
            cases.push_str(&format!("How old is Roy now?\tIn {years} years, Roy will be twice as old as Ivy{reference}. Ivy is {age} years old.\t{expected}\n"));
        }
        let supply = format!("The store has {i} liters of juice.");
        let capacity = "Each bottle holds 350 milliliters.";
        for body in [
            format!("{supply} {capacity}"),
            format!("{capacity} {supply}"),
        ] {
            cases.push_str(&format!(
                "How many full bottles can the store fill?\t{body}\t{}\n",
                i * 1000 / 350
            ));
        }
        for prices in [
            "Each pen costs $3. Each book costs $8.",
            "Each book costs $8. Each pen costs $3.",
        ] {
            cases.push_str(&format!("How much did Ivy spend in total?\tIvy bought {age} books and {years} pens. {prices}\t{}\n",8*age+3*years));
        }
        let work = format!(
            "Roy is required to fly {} hours. He has already completed 20 hours and 30 hours.",
            50 + age * years
        );
        cases.push_str(&format!("How many months does Roy need to meet his goal?\t{work} He will fly {age} hours every month.\t{years}\n"));
        cases.push_str(&format!("To meet his goal in {years} months, how many hours per month must Roy fly?\t{work}\t{age}\n"));
    }
    let sel = fit_linked(LESSON).unwrap().0;
    for base in [
        PlanBank::fit(TRAIN).unwrap(),
        PlanBank::fit_relations(TRAIN).unwrap(),
    ] {
        let old = base.fit_skills(OWNERS).unwrap();
        let mut union = std::collections::BTreeSet::new();
        for mode in ["time", "measure", "ledger", "rates", "all"] {
            let new = base
                .fit_skills(OWNERS)
                .unwrap()
                .with_constraints(mode)
                .unwrap();
            let report = old.retention(&new, &sel, &cases).unwrap();
            assert!(
                report.preserved() && !report.gains.is_empty(),
                "{mode} {report:?}"
            );
            if mode == "all" {
                assert_eq!(
                    report.rows,
                    report.retained + report.gains.len(),
                    "{report:?}"
                );
                assert_eq!(report.gains, union.iter().copied().collect::<Vec<_>>());
                assert!(!new.retention(&old, &sel, &cases).unwrap().preserved());
            } else {
                for i in report.gains {
                    assert!(union.insert(i));
                }
            }
        }
    }
}

#[test]
fn separate_coincident_programs_only_on_original_lessons() {
    let lesson = "How many stones are in the basket?\tÉva found 2 black stones and 2 red stones in the basket.\t4";
    let data = format!("{TRAIN}{lesson}\n");
    let corrected = format!("{TRAIN}{lesson}\t(n1+n2)\n");
    let annotated = PlanBank::fit_relations(&corrected).unwrap();
    assert!(annotated
        .lesson_probes(&corrected)
        .unwrap()
        .iter()
        .all(|p| p.index != 4));
    let dir = std::env::temp_dir().join(format!("numeric-probes-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    for base in [
        PlanBank::fit(&data).unwrap(),
        PlanBank::fit_relations(&data).unwrap(),
    ] {
        let v3 = base.fit_skills(OWNERS).unwrap();
        let probes = v3.lesson_probes(&data).unwrap();
        let p = probes.iter().find(|p| p.index == 4).unwrap();
        assert_eq!(p.source, "passage");
        let text = lesson.split('\t').nth(1).unwrap();
        assert_eq!(&text[p.start..p.end], "2");
        assert_eq!((p.operand, p.original, p.replacement), (1, 2, 3));
        assert!(p.alternatives[&5].iter().any(|a| a == "(n1+n2)"));
        assert!(p.alternatives[&6].iter().any(|a| a == "(n1*n2)"));
        let v4 = v3.with_constraints("all").unwrap();
        let frozen = v4.encode().unwrap();
        assert_eq!(v4.lesson_probes(&data).unwrap(), probes);
        assert!(v4.lesson_probes(TRAIN).is_err());
        assert_eq!(v4.encode().unwrap(), frozen);
        std::fs::write(dir.join("bank"), &frozen).unwrap();
        for src in [&*data, TRAIN] {
            std::fs::write(dir.join("lessons"), src).unwrap();
            let output = Command::new(env!("CARGO_BIN_EXE_sml-tutor-a5"))
                .current_dir(&dir)
                .args([
                    "--numeric-lesson-probes",
                    "lessons",
                    &Digest::of(src.as_bytes()).to_hex(),
                    "bank",
                    &Digest::of(&frozen).to_hex(),
                ])
                .output()
                .unwrap();
            assert_eq!(output.status.success(), src == data);
            if src == data {
                let read = String::from_utf8(output.stdout).unwrap();
                assert_eq!(
                    read.lines().collect::<Vec<_>>(),
                    probes
                        .iter()
                        .map(|p| serde_json::to_string(p).unwrap())
                        .collect::<Vec<_>>()
                );
            } else {
                assert!(output.stdout.is_empty());
            }
            assert_eq!(std::fs::read(dir.join("bank")).unwrap(), frozen);
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn witness_chain_binds_both_ancestors_and_preserves_every_original_image() {
    let selector = fit_linked(LESSON).unwrap().0;
    for core in [
        PlanBank::fit(TRAIN).unwrap(),
        PlanBank::fit_relations(TRAIN).unwrap(),
    ] {
        let v3 = core.fit_skills(OWNERS).unwrap();
        let v4 = v3.with_constraints("wording").unwrap();
        let raw = v4.encode().unwrap();
        let parent = || PlanBank::decode(&raw, Digest::of(&raw)).unwrap();
        assert!(core.with_witnesses("all").is_err());
        assert!(parent().with_witnesses("unknown").is_err());
        for mode in ["average", "portion", "motion", "schedule", "change", "all"] {
            let v5 = parent().with_witnesses(mode).unwrap();
            let bytes = v5.encode().unwrap();
            let bank = PlanBank::decode(&bytes, Digest::of(&bytes)).unwrap();
            assert!(bank.fit_skills(CURRICULUM).is_err());
            assert_eq!(
                bank.predict(&selector, QUESTION, PASSAGE),
                v4.predict(&selector, QUESTION, PASSAGE)
            );
            for (q, p) in [
                ("How many dogs are there?", "There are either 8 or 12 dogs."),
                (
                    "How old is Mara now?",
                    "In 3 years, Mara will be twice as old as Ian. Ian is 14 years old.",
                ),
                (
                    "How many kilometers in 800 meters?",
                    "The race is 800 meters.",
                ),
                ("Calculate 6 + 8.", "The other scores are 3 and 9."),
            ] {
                assert_eq!(bank.predict(&selector, q, p), v4.predict(&selector, q, p));
            }
            assert!(bank.with_witnesses(mode).is_err());
            let env: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(env["witness"]["parent"], Digest::of(&raw).to_hex());
            for key in ["constraint", "witness"] {
                for remove in [false, true] {
                    let mut modified = env.clone();
                    if remove {
                        modified.as_object_mut().unwrap().remove(key);
                    } else {
                        modified[key]["parent"] = serde_json::json!("0".repeat(64));
                    }
                    let bad = serde_json::to_vec(&modified).unwrap();
                    assert!(PlanBank::decode(&bad, Digest::of(&bad)).is_none());
                }
            }
        }
        assert_eq!(parent().encode().unwrap(), raw);
    }
}

#[test]
fn witness_cli_is_pinned_reversible_and_journal_only() {
    let dir = std::env::temp_dir().join(format!("numeric-witnesses-{}", std::process::id()));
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
    let ops = write("ops", &fit_linked(LESSON).unwrap().0.encode());
    let base = PlanBank::fit_relations(TRAIN)
        .unwrap()
        .fit_skills(OWNERS)
        .unwrap()
        .with_constraints("wording")
        .unwrap();
    let parent = write("parent", &base.encode().unwrap());
    let q = "What is the average weight in grams?";
    let p="3 samples have an average weight of 12 grams. 9 samples have an average weight of 20 grams.";
    let journal = write("journal", format!("M\t0\t{p}\nQ\t-\t{q}\n").as_bytes());
    let build =
        |pin: &str, mode: &str| run(&["--numeric-witness-bank", "parent", pin, mode, "new"]);
    assert!(!build(&Digest::ZERO.to_hex(), "all").status.success());
    assert!(!build(&parent, "other").status.success());
    assert!(!dir.join("new").exists());
    assert!(build(&parent, "all").status.success());
    assert!(!build(&parent, "average").status.success());
    let image = std::fs::read(dir.join("new")).unwrap();
    let pin = Digest::of(&image).to_hex();
    let read = |name: &str, d: &str| {
        let r = run(&[
            "--numeric-plan-read",
            "ops",
            &ops,
            "journal",
            &journal,
            name,
            d,
        ]);
        assert!(r.status.success());
        let out = String::from_utf8(r.stdout)
            .unwrap()
            .split_once('\t')
            .unwrap()
            .1
            .to_owned();
        (out, r.stderr)
    };
    let before = read("parent", &parent);
    let after = read("new", &pin);
    assert_eq!(before, read("parent", &parent));
    assert_ne!(before, after);
    assert!(
        after.0.contains("weighted_mean") && after.0.ends_with("18 [#0] [#1]\n"),
        "{}",
        after.0
    );
    let err = String::from_utf8(after.1).unwrap();
    let program = err
        .lines()
        .find_map(|s| s.split_once(" program="))
        .unwrap()
        .1;
    let trace: serde_json::Value = serde_json::from_str(program).unwrap();
    assert_eq!(trace["v"], 5);
    assert!(trace.get("answer").is_none());
    let data = format!("{QUESTION}\t{PASSAGE}\t19\n{q}\t{p}\t18\n");
    let bank = PlanBank::decode(&image, Digest::of(&image)).unwrap();
    let selector = fit_linked(LESSON).unwrap().0;
    let mut report = base.retention(&bank, &selector, &data).unwrap();
    assert!(report.preserved());
    assert_eq!(report.gains, [1]);
    report.program_changes.push(0);
    assert!(!report.preserved());
    assert!(!bank.retention(&base, &selector, &data).unwrap().preserved());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn time_weighting_requires_explicit_speeds_and_consistent_units() {
    let selector = fit_linked(LESSON).unwrap().0;
    let v4 = PlanBank::fit(TRAIN)
        .unwrap()
        .fit_skills(OWNERS)
        .unwrap()
        .with_constraints("wording")
        .unwrap()
        .encode()
        .unwrap();
    let base = || PlanBank::decode(&v4, Digest::of(&v4)).unwrap();
    let v5 = base().with_witnesses("motion").unwrap();
    let q = "What is the average speed in kilometers per hour?";
    let p="A train runs at 24 kilometers per hour for 15 minutes then at 48 kilometers per hour for 45 minutes.";
    let original = base().predict(&selector, q, p);
    assert_eq!(original.0.as_ref().unwrap().operator, "mean_speed");
    let (active, program) = v5.predict(&selector, q, p);
    let active = active.unwrap();
    assert_eq!(active.operator, "time_weighted_speed");
    assert_eq!(active.text, "42");
    assert!(program.unwrap().contains("rpn"));
    assert_eq!(
        base()
            .with_witnesses("average")
            .unwrap()
            .predict(&selector, q, p),
        original
    );
    for direct in [
        "A train runs 24 kilometers in 15 minutes then 48 kilometers in 45 minutes.",
        "A train runs 24 kilometers in 15 minutes then at 48 kilometers per hour for 45 minutes.",
        "A train runs at 24 kilometers per hour for 15 minutes then at 48 kilometers per hour for 45 months.",
    ]{
        assert_eq!(base().predict(&selector,q,direct),v5.predict(&selector,q,direct));
    }
}

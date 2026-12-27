//! Synthetic, disjoint training and inference. No private lesson required.
use sml_core::tutor::hash::Digest;
use sml_tutor::episodic::operations::{extended::plans::PlanBank, fit_linked};
use std::process::Command;

const LESSON:&str="How many cats?\tI own 8 cats.\t8\nHow many altogether?\tI own 9 cats. She owns 4 dogs.\t13\nHow many more?\tI own 9 cats. She owns 4 dogs.\t5\n";
const QUESTION: &str = "How many roses are in the garden?";
const PASSAGE: &str = "The garden has 23 red roses and 4 white roses.";

fn training(flip: bool) -> String {
    let mut inputs = String::new();
    for (a, b) in [(13, 5), (21, 8), (33, 7), (27, 11)] {
        for remaining in [false, true] {
            let q = if remaining {
                "How many stones remain in the basket?"
            } else {
                "How many stones are in the basket?"
            };
            let p = if remaining {
                format!("The basket has {a} stones and the child removed {b} stones.")
            } else {
                format!("The basket has {a} gray stones and {b} white stones.")
            };
            let y = if remaining ^ flip { a - b } else { a + b };
            inputs.push_str(&format!("{q}\t{p}\t{y}\n"));
        }
    }
    inputs
}

#[test]
fn learns_from_labels_and_recomputes_on_unseen_arguments() {
    let selector = fit_linked(LESSON).unwrap().0;
    let before = selector.encode();
    for reverse in [false, true] {
        let data = training(reverse);
        let bank = PlanBank::fit_relations(&data).unwrap();
        let image = bank.encode().unwrap();
        assert_eq!(
            image,
            PlanBank::fit_relations(&data).unwrap().encode().unwrap()
        );
        assert_eq!(bank.support(), 8);
        let bank = PlanBank::decode(&image, Digest::of(&image)).unwrap();
        let (a, program) = bank.predict(&selector, QUESTION, PASSAGE);
        let a = a.unwrap();
        assert_eq!(a.operator, "relational_program");
        assert_eq!(a.evidence, [0]);
        assert_eq!(a.text, if reverse { "19" } else { "27" });
        assert_eq!(
            program.as_deref(),
            Some(if reverse { "(n1-n2)" } else { "(n1+n2)" })
        );
        let input = format!("{QUESTION}\t{PASSAGE}\t27\n{QUESTION}\t{PASSAGE}\t19\n");
        let mut trace = vec![];
        let score = bank.audit(&selector, &input, |d| trace.push(d)).unwrap();
        assert_eq!(score.exact, 1);
        assert_eq!(trace[0].formula, trace[1].formula);
        assert_eq!(score, bank.evaluate(&selector, &input).unwrap());
        assert!(bank.evaluate(&selector, &data).is_err());
        assert!(bank.evaluate(&selector, LESSON).is_err());
    }
    assert_eq!(before, selector.encode());
}

#[test]
fn rejects_malformed_or_mixed_images_and_keeps_guards() {
    assert!(PlanBank::fit_relations("").is_err());
    assert!(PlanBank::fit_relations(&training(false).repeat(1025)).is_err());
    let data = training(false);
    let bytes = PlanBank::fit_relations(&data).unwrap().encode().unwrap();
    assert!(PlanBank::decode(&bytes, Digest::ZERO).is_none());
    for (field, new) in [
        ("version", serde_json::json!("SMLPLAN01")),
        ("ranker", serde_json::Value::Null),
        ("ranker", serde_json::json!({"weights":[0]})),
    ] {
        let mut image: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        image[field] = new;
        let malformed = serde_json::to_vec(&image).unwrap();
        assert!(PlanBank::decode(&malformed, Digest::of(&malformed)).is_none());
    }
    let sel = fit_linked(LESSON).unwrap().0;
    let bank = PlanBank::decode(&bytes, Digest::of(&bytes)).unwrap();
    for line in include_str!("data/numeric-extended.tsv").lines() {
        let mut cols = line.split('\t');
        let (p, q, y) = (
            cols.next().unwrap(),
            cols.next().unwrap(),
            cols.next().unwrap(),
        );
        let a = bank.predict(&sel, q, p).0;
        assert_eq!(
            a.as_ref()
                .map(|x| x.text.as_str())
                .unwrap_or("I don't know."),
            y,
            "{line}"
        );
    }
    for (q, p) in [
        ("How many boats does Nina own?", PASSAGE),
        (
            QUESTION,
            "The garden has 23 red roses and either 4 or 9 white roses.",
        ),
        (
            "How much money is in this account?",
            "The account contains 15 euros and another 7 dollars.",
        ),
        (
            "How many roses altogether?",
            "The garden has 12 red roses. The garden has 12 red roses.",
        ),
    ] {
        assert_eq!(bank.predict(&sel, q, p), (None, None));
    }
}

#[test]
fn trains_and_reads_with_pins_in_the_destination_binary() {
    let dir = std::env::temp_dir().join(format!("sml-relations-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let put = |name: &str, bytes: &[u8]| {
        std::fs::write(dir.join(name), bytes).unwrap();
        Digest::of(bytes).to_hex()
    };
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_sml-tutor-a5"))
            .args(args)
            .current_dir(&dir)
            .output()
            .unwrap()
    };
    let train = put("train", training(false).as_bytes());
    let ops = put("ops", &fit_linked(LESSON).unwrap().0.encode());
    let journal = put(
        "journal",
        format!("M\t42\t{PASSAGE}\nQ\t-\t{QUESTION}\n").as_bytes(),
    );
    let fit = ["--numeric-relation-fit", "train", &train, "bank"];
    assert!(run(&fit).status.success());
    assert!(!run(&fit).status.success());
    let b = std::fs::read(dir.join("bank")).unwrap();
    let pin = Digest::of(&b).to_hex();
    let read = [
        "--numeric-plan-read",
        "ops",
        &ops,
        "journal",
        &journal,
        "bank",
        &pin,
    ];
    let result = run(&read);
    assert!(result.status.success());
    assert!(String::from_utf8(result.stdout)
        .unwrap()
        .ends_with("\trelational_program\t0\t0:42:0\t27 [#0]\n"));
    assert!(String::from_utf8(result.stderr)
        .unwrap()
        .contains("program=(n1+n2)"));
    for i in [2, 4, 6] {
        let mut bad = read;
        bad[i] = &train;
        assert!(!run(&bad).status.success());
    }
    assert!(!run(&[
        "--numeric-plan-eval",
        "ops",
        &ops,
        "train",
        &train,
        "bank",
        &pin
    ])
    .status
    .success());
    let change = PlanBank::fit_relations(&training(true))
        .unwrap()
        .encode()
        .unwrap();
    let next = put("changed", &change);
    let exam = put("exam", format!("{QUESTION}\t{PASSAGE}\t27\n").as_bytes());
    let guard = [
        "--numeric-plan-guard",
        "ops",
        &ops,
        "exam",
        &exam,
        "bank",
        &pin,
        "bank",
        &pin,
    ];
    assert!(run(&guard).status.success());
    for idx in [2, 4, 6, 8] {
        let mut bad = guard;
        bad[idx] = &train;
        assert!(!run(&bad).status.success());
    }
    let mut regressed = guard;
    regressed[7] = "changed";
    regressed[8] = &next;
    let blocked = run(&regressed);
    assert!(!blocked.status.success());
    let report: serde_json::Value = serde_json::from_slice(&blocked.stdout).unwrap();
    assert_eq!(report["losses"], serde_json::json!([0]));
    assert_eq!(std::fs::read(dir.join("bank")).unwrap(), b);
    assert_eq!(std::fs::read(dir.join("changed")).unwrap(), change);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn explicit_corrections_must_match_the_closed_program_and_its_value() {
    let plain = training(false);
    let labeled = plain
        .lines()
        .map(|line| {
            let program = if line.contains("removed") {
                "(n1-n2)"
            } else {
                "(n1+n2)"
            };
            format!("{line}\t{program}\n")
        })
        .collect::<String>();
    let bank = PlanBank::fit_relations(&labeled).unwrap();
    let sel = fit_linked(LESSON).unwrap().0;
    assert_eq!(bank.predict(&sel, QUESTION, PASSAGE).0.unwrap().text, "27");
    assert!(bank.evaluate(&sel, &plain).is_err());
    let reversed = plain.lines().rev().collect::<Vec<_>>().join("\r\n");
    assert!(bank.evaluate(&sel, &reversed).is_err());
    assert!(PlanBank::fit(&labeled).is_err());
    for bad in ["(n1-n2)", "n1+n2", "(n4+n2)", "1+1", "(n1+n2)\t0", ""] {
        assert!(
            PlanBank::fit_relations(&labeled.replacen("(n1+n2)", bad, 1)).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn bilingual_series_and_two_part_equations_on_fresh_values() {
    let bank = PlanBank::fit_relations(&training(false)).unwrap();
    let selector = fit_linked(LESSON).unwrap().0;
    for i in 3..=18 {
        let duration = i + 2;
        let sum = (i + 1) * i;
        let cases=[
          (format!("The total of the scores is {sum}. The higher score is {i} times the smaller score."),"What is the smaller score?",i,"ratio_partition"),
          (format!("La somme des montants vaut {sum}. Le grand montant vaut {i} fois le petit montant."),"Quel est le plus grand montant ?",i*i,"ratio_partition"),
          (format!("The combined score is {}. The difference is 4.",2*i+4),"What is the larger score?",i+4,"sum_difference"),
          (format!("La somme des âges vaut {}. La différence est de 4.",2*i+4),"Quel âge a le plus jeune ?",i,"sum_difference"),
          (format!("On the first day she makes {i} toys. She makes 2 more each day for a run of {duration} days."),"How many toys does she make in total?",duration*(i+duration-1),"series_sum"),
          (format!("Le premier jour elle lit {} pages. Elle lit 2 pages de moins chaque jour pendant {duration} jours.",2*duration),"Combien de pages lit-elle le dernier jour ?",2,"series_last"),
        ];
        for (p, q, y, op) in cases {
            let (a, program) = bank.predict(&selector, q, &p);
            let a = a.unwrap_or_else(|| panic!("{p}"));
            assert_eq!(a.operator, op, "{p} {program:?}");
            assert_eq!(a.text, y.to_string(), "{p}");
            assert_eq!(a.evidence, [0, 1]);
            assert!(program.is_some());
        }
    }
}

#[test]
fn rates_respect_durations_dimensions_and_reversed_local_order() {
    let bank = PlanBank::fit_relations(&training(false)).unwrap();
    let sel = fit_linked(LESSON).unwrap().0;
    let trace="For 20 minutes the bus travels at 6 km per hour. It then travels at 24 km per hour for 40 minutes.";
    let pump="Une pompe verse 3 litres par minute pendant 30 secondes. Ensuite elle verse 9 litres par heure pendant 20 minutes.";
    for (p,q,y,op) in [
        (trace,"What is the total distance in meters?","18000","integrated_rate"),
        (trace,"What is the average speed in meters per second?","5","weighted_rate"),
        (pump,"Quel volume total est versé en millilitres ?","4500","integrated_rate"),
        ("For 10 minutes a machine produces 3 kg per hour. It produces 50 grams per minute for 5 minutes.","What is the total mass in kg?","0.75","integrated_rate"),
        ("A van runs at 5 km per hour for 30 minutes. It runs at 8 km per hour for 15 minutes.","What is the average speed in km per hour?","6","weighted_rate")
    ]{
        let (a,t)=bank.predict(&sel,q,p);
        let a=a.unwrap();
        assert_eq!(a.operator,op);
        assert_eq!(a.text,y);
        assert_eq!(a.evidence,[0,1]);
        assert!(t.unwrap().contains("n4"));
    }
    for p in [
        "For 15 minutes he runs at 6 km per hour. He then packs 8 kg per hour for 30 minutes.",
        "The train runs at 6 km per hour for 15 minutes. Later it moves at 8 km per hour.",
        "The train runs at 3 km per hour. The trip lasts 15 minutes. Later it travels at 4 km per hour for 30 minutes.",
    ] {
        assert_eq!(bank.predict(&sel,"What is the total distance in meters?",p),(None,None));
    }
}

#[test]
fn two_categories_need_a_unique_feasible_integral_solution() {
    let bank = PlanBank::fit_relations(&training(false)).unwrap();
    let sel = fit_linked(LESSON).unwrap().0;
    let story = |b, total| {
        format!("The shelter has 17 birds and rabbits in total. Each bird has 2 legs. Each rabbit has {b} legs. The animals have {total} legs altogether.")
    };
    for (q, y) in [
        ("How many rabbits are there?", "8"),
        ("How many birds are there?", "9"),
    ] {
        let (a, t) = bank.predict(&sel, q, &story(4, 50));
        let a = a.unwrap();
        assert_eq!(a.text, y);
        assert_eq!(a.operator, "two_populations");
        assert_eq!(a.evidence, [0, 1, 2, 3]);
        assert!(t.is_some());
    }
    for p in [
        story(2, 34),
        story(4, 51),
        story(4, 70),
        story(4, 12),
        story(4, 50).replace("4 legs", "4 coins"),
    ] {
        assert_eq!(
            bank.predict(&sel, "How many rabbits are there?", &p),
            (None, None),
            "{p}"
        );
    }
}

#[test]
fn french_stock_change_requires_the_same_object_and_subject() {
    let bank = PlanBank::fit_relations(&training(false)).unwrap();
    let sel = fit_linked(LESSON).unwrap().0;
    let q = "Combien de livres possède maintenant la librairie ?";
    let passage = |action: &str| format!("La librairie possède 73 livres. {action}.");
    for (event, expected) in [
        ("Elle achète encore 11 livres", "84"),
        ("La librairie reçoit 17 livres", "90"),
        ("Elle vend 16 livres", "57"),
        ("Puis elle donne 3 livres", "70"),
    ] {
        let (reply, _) = bank.predict(&sel, q, &passage(event));
        let reply = reply.unwrap();
        assert_eq!(reply.text, expected);
        assert_eq!(reply.operator, "stock_change");
        assert_eq!(reply.evidence, [0, 1]);
    }
    for event in [
        "Alice achète 11 livres",
        "Elle reçoit 8 disques",
        "Elle ne vend pas 6 livres",
        "Elle achète 7 livres par jour",
        "Elle vend 88 livres",
    ] {
        let (reply, _) = bank.predict(&sel, q, &passage(event));
        assert!(reply.is_none(), "{event}: {reply:?}");
    }
}

#[test]
fn retention_does_not_hide_losses_behind_gains_or_skip_abstentions() {
    let sel = fit_linked(LESSON).unwrap().0;
    let good = training(false);
    let base = PlanBank::fit_relations(&good).unwrap();
    let alt = PlanBank::fit_relations(&training(true)).unwrap();
    let panel=format!("{QUESTION}\t{PASSAGE}\t27\n{QUESTION}\t{}\t22\nHow many roses altogether?\tThe garden has 12 red roses. The garden has 12 red roses.\tI don't know.\n",PASSAGE.replace("23","26"));
    let r = base.retention(&alt, &sel, &panel).unwrap();
    assert_eq!((r.rows, r.retained), (3, 1));
    assert_eq!(r.gains, [1]);
    assert_eq!(r.losses, [0]);
    assert!(!r.preserved());
    assert!(base.retention(&base, &sel, &panel).unwrap().preserved());
    for s in [
        "",
        "empty",
        "q\tp\t12\tbad",
        "\tp\t2",
        "q\tp\tunknown",
        "q\tp\t1/0",
        "q\tp\t3.0",
        &good,
        LESSON,
    ] {
        assert!(alt.retention(&base, &sel, s).is_err());
    }
    assert!(!base
        .retention(&base, &sel, &format!("{QUESTION}\t{PASSAGE}\t1\n"))
        .unwrap()
        .preserved());
}

#[test]
fn explicit_scale_is_a_bound_and_not_an_extra_mark() {
    let selector = fit_linked(LESSON).unwrap().0;
    let v1 = PlanBank::fit(&training(false)).unwrap();
    let v2 = PlanBank::fit_relations(&training(false)).unwrap();
    let question = "What score out of 20 does Mara need for an average of 14?";
    let p = "Mara scored 12, 14 and 13 on the previous exams.";
    let french = "Quelle note sur 20 faut-il à Paul pour une moyenne de 12 ?";
    for (q, p, y) in [
        (question, p, Some("17")),
        (
            french,
            "Paul a obtenu 11 et 12 aux contrôles précédents.",
            Some("13"),
        ),
        (
            "For an average of 8, what grade out of 10 is required?",
            "Lee scored 8 and 7 on the previous exams.",
            Some("9"),
        ),
        (
            "What mark out of 20 is needed for an average of 12.5?",
            "Lee scored 12 and 13 on the previous exams.",
            Some("12.5"),
        ),
        (
            question,
            "Mara scored 20 and 20 on the previous exams.",
            Some("2"),
        ),
        (question, "Mara scored 3 and 5 on the previous exams.", None),
        (
            question,
            "Mara scored 20, 20 and 20 on the previous exams.",
            None,
        ),
        (
            question,
            "Mara scored 21 and 10 on the previous exams.",
            None,
        ),
        (question, "Mara scored 10 and 18 on weighted exams.", None),
        (
            "What score out of 20 is needed for an average of 21?",
            p,
            None,
        ),
    ] {
        let expected = y.map(|v| ("bounded_score", v.to_owned(), vec![0]));
        for a in [
            selector.predict_extended(q, p),
            v1.predict(&selector, q, p).0,
            v2.predict(&selector, q, p).0,
        ] {
            assert_eq!(
                a.map(|a| (a.operator, a.text, a.evidence)),
                expected,
                "{q} / {p}"
            );
        }
    }
}

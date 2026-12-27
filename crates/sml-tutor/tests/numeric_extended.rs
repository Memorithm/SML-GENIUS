//! Public synthetic cases only. The reader receives no expectation or row ID.
use sml_core::tutor::hash::Digest;
use sml_tutor::episodic::{
    operations::{
        extended::{calculate, plans::PlanBank},
        fit, fit_linked,
    },
    text,
};
use std::process::Command;

const LESSON:&str="How many cats?\tI own 8 cats.\t8\nHow many altogether?\tI own 9 cats. She owns 4 dogs.\t13\nHow many more?\tI own 9 cats. She owns 4 dogs.\t5\n";
const CASES: &str = include_str!("data/numeric-extended.tsv");

#[test]
fn bilingual_programs_and_refusals_both_lesson_layouts() {
    for s in [fit(LESSON).unwrap().0, fit_linked(LESSON).unwrap().0] {
        let before = s.encode();
        let mut results = (0, 0);
        for line in CASES.lines() {
            let (p, tail) = line.split_once('\t').unwrap();
            let (q, y) = tail.split_once('\t').unwrap();
            let a = s.predict_extended(q, p);
            if y == "I don't know." {
                assert_eq!(a, None, "{line}");
                results.1 += 1;
            } else {
                let a = a.unwrap_or_else(|| panic!("refused {line}"));
                assert_eq!(a.text, y, "{line}");
                let spans = text::sentences(p);
                assert!(!a.evidence.is_empty());
                assert!(a.evidence.iter().all(|i| *i < spans.len()));
                assert!(a.evidence.windows(2).all(|p| p[0] < p[1]));
                results.0 += 1;
            }
        }
        assert_eq!(results, (70, 25));
        assert_eq!(before, s.encode());
    }
}

#[test]
fn exact_math_is_local_bounded_and_reversible() {
    for (expr, y) in [
        ("1/3+2/3", "1"),
        ("1/6", "1/6"),
        ("10 - -3", "13"),
        ("3×(4+5)÷6", "4.5"),
        ("-2^2", "-4"),
        ("2^3^2", "512"),
        ("2^-3", "0.125"),
        ("12.5%*240", "30"),
        ("1.2e3 * 1.5e-2", "18"),
        (
            "let price=12.50; let net=price*8*(1-15%); round(net*1.2;2)",
            "102",
        ),
        ("soit taxe = 20%; soit base = 125; base*(1+taxe)", "150"),
        ("3x + 4 = 2x-5", "-9"),
        ("2*(x+3)=10", "2"),
        ("x/3 = 1/7", "3/7"),
        ("mean(12;9;6)", "9"),
        ("median(9;7;20;12)", "10.5"),
        ("min(7;1;4)", "1"),
        ("variance(2;4)", "1"),
        ("stddev(5;9)", "2"),
        ("weighted(9;1;3;2)", "5"),
        ("convert(1/3;hour;minutes)", "20"),
        ("convert(5;miles;km)", "8.04672"),
        ("sqrt(4/9)", "2/3"),
        ("floor(-1/4)", "-1"),
        ("ceil(3/2)", "2"),
        ("gcd(36;48)", "12"),
        ("lcm(36;48)", "144"),
        ("mod(17;5)", "2"),
        ("round(-0.005;2)", "-0.01"),
        ("1,234.56 + 0.44", "1235"),
    ] {
        assert_eq!(calculate(expr, false).as_deref(), Some(y), "{expr}")
    }
    assert_eq!(calculate("1 234,50+0,50", true).as_deref(), Some("1235"));
    assert_eq!(calculate("1,234", true).as_deref(), Some("1.234"));
    for e in [
        "",
        "1/0",
        "1/(1-1)",
        "0^0",
        "0^-1",
        "2^1000000",
        "1e9999",
        "9999999999999999999999999",
        "1,23,4",
        "1.2.3",
        "1=1",
        "x=x",
        "x^2=9",
        "x*x=3",
        "1/x=2",
        "x=y",
        "1+2 blah",
        "2;;3",
        "sqrt(-1)",
        "sqrt(2)",
        "1\t+2",
        "[1]",
        "let a=a; a",
        "let a=1;let a=2;a",
        "convert(2;kg;m)",
        "convert(1;usd;eur)",
        "round(2;13)",
        "gcd(0;0)",
        "weighted(10;0)",
        "1e18+1",
    ] {
        assert_eq!(calculate(e, false), None, "{e}")
    }
    assert!(calculate(&"(".repeat(900), false).is_none());
    assert!(calculate(&"1+".repeat(500), false).is_none());
    assert_eq!(calculate("price", false), None);
}

#[test]
fn bounded_arithmetic_grid() {
    for i in -25..=25 {
        for j in -17..=17 {
            let expr = format!("({i}/7+{j}/7)*7");
            assert_eq!(calculate(&expr, false).unwrap(), (i + j).to_string());
            if j != 0 {
                let expr = format!("({i}/{j})*{j}");
                assert_eq!(calculate(&expr, false).unwrap(), i.to_string());
            }
        }
    }
}

#[test]
fn calendar_evidence_and_training_identity() {
    let s = fit_linked(LESSON).unwrap().0;
    for (p, q, y) in [
        (
            "From 2024-02-28 to 2024-03-01.",
            "How many days elapsed?",
            Some("2"),
        ),
        (
            "Du 2025-02-28 au 2025-03-01.",
            "Combien de jours ?",
            Some("1"),
        ),
        (
            "From 2025-02-29 to 2025-03-01.",
            "How many days elapsed?",
            None,
        ),
        ("From 22:30 to 25:00.", "How many minutes elapsed?", None),
        ("3x+4=16", "Résous", Some("4")),
        ("1/0", "Calculate", None),
        ("1/7", "Calculate", Some("1/7")),
    ] {
        assert_eq!(
            s.predict_extended(q, p).map(|a| a.text).as_deref(),
            y,
            "{p}"
        )
    }
    assert!(s
        .predict_extended(
            "How many euros?",
            &format!("{} 12 euros.", "z".repeat(1030))
        )
        .is_none());
    assert!(s
        .predict_extended("How many euros?", &"5 euros. ".repeat(55))
        .is_none());
    assert!(s.evaluate_extended(LESSON).is_err());
    let score = s
        .evaluate_extended(
            "Calculate\t1/7\t1/7\nSolve\t3x=9\t3\nSolve\t3x=9\t-8\nCalculate\t1/0\t0\n",
        )
        .unwrap();
    assert_eq!((score.rows, score.emitted, score.exact), (4, 3, 2));
    assert!(s.evaluate_extended("Calculate\t2+2\t4\t2").is_err());
}

const PLAN_TRAIN:&str=concat!(
    "How many marbles are inside the basket?\tThe basket has 12 red marbles in one compartment and 5 green marbles.\t17\n",
    "How many beads are inside the basket?\tThe basket has 10 red beads in a compartment and 7 green beads.\t17\n",
    "How many stones are inside the basket?\tThe basket has 11 red stones in a compartment and 6 green stones.\t17\n",
    "How many tokens are inside the basket?\tThe basket has 12 red tokens in a compartment and 8 green tokens.\t20\n",
);

#[test]
fn plans_are_pinned_versioned_and_do_not_replay_training_answers() {
    let frozen = fit(LESSON).unwrap().0;
    let bank = PlanBank::fit(PLAN_TRAIN).unwrap();
    let bytes = bank.encode().unwrap();
    let pin = Digest::of(&bytes);
    assert_eq!(bytes, PlanBank::fit(PLAN_TRAIN).unwrap().encode().unwrap());
    assert!(PlanBank::decode(&bytes, Digest::ZERO).is_none());
    let restored = PlanBank::decode(&bytes, pin).unwrap();
    assert!(restored.support() >= 2);
    for line in CASES.lines() {
        let (p, tail) = line.split_once('\t').unwrap();
        let (q, y) = tail.split_once('\t').unwrap();
        let got = restored.predict(&frozen, q, p).0;
        assert_eq!(
            got.as_ref()
                .map(|a| a.text.as_str())
                .unwrap_or("I don't know."),
            y,
            "{line}"
        );
    }
    assert!(restored.evaluate(&frozen, PLAN_TRAIN).is_err());
    assert!(restored.evaluate(&frozen, LESSON).is_err());
    assert!(restored.audit(&frozen, PLAN_TRAIN, |_| panic!()).is_err());
    let question = "How many beads are inside the basket?";
    let p = "The basket has 23 red beads in a compartment and 4 green beads.";
    let (a, formula) = restored.predict(&frozen, question, p);
    let a = a.unwrap();
    assert_eq!(a.text, "27");
    assert_eq!(a.evidence, [0]);
    assert_eq!(a.operator, "inferred_program");
    assert_eq!(formula.as_deref(), Some("(n1+n2)"));
    let data = format!("{question}\t{p}\t27\n{question}\t{p}\t25\n");
    let mut trace = vec![];
    let score = restored.audit(&frozen, &data, |s| trace.push(s)).unwrap();
    assert_eq!(score.exact, 1);
    assert_eq!(trace[0].formula, trace[1].formula);
    assert_eq!(trace[0].category, "exact");
    let mut invalid: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    invalid["rows"][0]["formulas"][0] = serde_json::json!(65535);
    let bad = serde_json::to_vec(&invalid).unwrap();
    assert!(PlanBank::decode(&bad, Digest::of(&bad)).is_none());
}

#[test]
fn cli_preserves_off_mode_and_never_uses_scalar_under_native_receipt() {
    let dir = std::env::temp_dir().join(format!("sml-tutor-extension-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let put = |name: &str, b: &[u8]| {
        std::fs::write(dir.join(name), b).unwrap();
        Digest::of(b).to_hex()
    };
    let pin = put("selector", &fit_linked(LESSON).unwrap().0.encode());
    let journal = put("journal", b"M\t16\t(2+3)*5\nQ\t-\tCalculate\n");
    let train = put("train", PLAN_TRAIN.as_bytes());
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_sml-tutor-a5"))
            .current_dir(&dir)
            .args(args)
            .output()
            .unwrap()
    };
    let scalar = run(&[
        "--numeric-read-pinned",
        "selector",
        &pin,
        "journal",
        &journal,
        "--extended-numbers",
    ]);
    assert!(scalar.status.success());
    assert!(String::from_utf8(scalar.stdout)
        .unwrap()
        .ends_with("\texpression\t0\t0:16:0\t25 [#0]\n"));
    for mode in [
        "--numeric-read-anf",
        "--numeric-fit",
        "--numeric-fit-linked",
    ] {
        assert!(!run(&[
            mode,
            "selector",
            &pin,
            "journal",
            &journal,
            "--extended-numbers"
        ])
        .status
        .success())
    }
    assert!(run(&["--numeric-plan-fit", "train", &train, "bank"])
        .status
        .success());
    assert!(!run(&["--numeric-plan-fit", "train", &train, "bank"])
        .status
        .success());
    let b = std::fs::read(dir.join("bank")).unwrap();
    let bp = Digest::of(&b).to_hex();
    assert!(!run(&[
        "--numeric-plan-eval",
        "selector",
        &pin,
        "train",
        &train,
        "bank",
        &bp
    ])
    .status
    .success());
    let planned = run(&[
        "--numeric-plan-read",
        "selector",
        &pin,
        "journal",
        &journal,
        "bank",
        &bp,
    ]);
    assert!(planned.status.success());
    assert!(String::from_utf8(planned.stdout)
        .unwrap()
        .ends_with("\t25 [#0]\n"));
    for bad in [2, 4, 6] {
        let mut args = [
            "--numeric-plan-read",
            "selector",
            &pin,
            "journal",
            &journal,
            "bank",
            &bp,
        ];
        let invalid = "0".repeat(64);
        args[bad] = &invalid;
        let output = run(&args);
        assert!(!output.status.success() && output.stdout.is_empty())
    }
    assert_eq!(std::fs::read(dir.join("bank")).unwrap(), b);
    std::fs::remove_dir_all(&dir).unwrap()
}

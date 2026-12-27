use super::*;

const TRAIN:&str=concat!(
    "How many crates does Mia own?\tMia owns 11 crates. The ship is 82 feet long. Ben owns 7 crates.\t11\n",
    "How many crates altogether?\tMia owns 11 crates. The ship is 82 feet long. Ben owns 7 crates.\t18\n",
    "How many more crates does Mia have than Ben?\tMia owns 11 crates. The ship is 82 feet long. Ben owns 7 crates.\t4\n",
    "How many crates altogether?\tThe vessel is 43 feet long. Ben owns 6 crates. Mia owns 15 crates.\t21\n",
    "How many more crates does Mia have than Ben?\tThe vessel is 43 feet long. Ben owns 6 crates. Mia owns 15 crates.\t9\n",
);
const Q: &str = "How many crates altogether?";
const PASSAGE: &str = "Mia owns 17 crates. The ship is 91 feet long. Ben owns 8 crates.";

#[test]
fn same_operations_new_operands_and_independent_lesson_layouts() {
    let (a, counts) = fit(TRAIN).unwrap();
    let (b, counts2) = fit_linked(TRAIN).unwrap();
    assert_eq!(counts, [1, 2, 2]);
    assert_eq!(counts, counts2);
    assert_eq!(&a.weights[..WIDTH / 2], &b.weights[..WIDTH / 2]);
    assert!(b.weights[WIDTH..].iter().any(|&v| v != 0));
    let old = a.encode();
    assert_eq!(
        Digest::of(&old).to_hex(),
        "d1a6d8a1867ee3c839e1d91fb357f3ddca1a3b904892b6f0b6e33f553376217d"
    );
    let bytes = b.encode();
    assert_eq!(fit_linked(TRAIN).unwrap().0.encode(), bytes);
    assert_eq!(bytes.len(), BYTES + 2 * links::EXTRA);
    assert!(b.evaluate(TRAIN).is_err());
    assert!(b.answer(&Problem::new(Q, PASSAGE).unwrap()).is_none());
    assert!(Selector::decode(&bytes, Digest::of(&old)).is_none());
    let partial = &bytes[..BYTES];
    assert!(Selector::decode(partial, Digest::of(partial)).is_none());
    let mut swapped = bytes.clone();
    swapped[..8].copy_from_slice(MAGIC);
    assert!(Selector::decode(&swapped, Digest::of(&swapped)).is_none());
    let mut appended = old.clone();
    appended.extend_from_slice(&bytes[BYTES..]);
    assert!(Selector::decode(&appended, Digest::of(&appended)).is_none());
    assert!(Selector::decode(&old, Digest::of(&old)).is_some());
}

#[test]
fn reload_uses_the_right_sentences_even_when_the_distractor_moves() {
    let bytes = fit_linked(TRAIN).unwrap().0.encode();
    let sel = Selector::decode(&bytes, Digest::of(&bytes)).unwrap();
    let a = sel.predict(Q, PASSAGE).unwrap();
    assert_eq!((a.text.as_str(), a.operator), ("25", "sum"));
    assert_eq!(a.evidence, [0, 2]);
    let b = sel
        .predict("How many more crates does Mia have than Ben?", PASSAGE)
        .unwrap();
    assert_eq!((b.text.as_str(), b.operator), ("9", "absolute_gap"));
    assert_eq!(b.evidence, [0, 2]);
    let c = sel
        .predict(
            Q,
            "The vessel is 37 feet long. Ben owns 8 crates. Mia owns 17 crates.",
        )
        .unwrap();
    assert_eq!((c.text.as_str(), c.operator), ("25", "sum"));
    assert_eq!(c.evidence, [1, 2]);
    let d = sel
        .predict("How many crates does Mia own?", PASSAGE)
        .unwrap();
    assert_eq!(d.text, "17");
    assert_eq!(d.evidence, [0]);
}

#[test]
fn changing_only_a_pair_vote_changes_the_chosen_pair_and_its_provenance() {
    let x = Problem::parse(Q, PASSAGE, true).unwrap();
    let mut m = Selector {
        checked: false,
        training: Digest::of(TRAIN.as_bytes()),
        weights: vec![0; WIDTH + links::EXTRA],
    };
    let first = Program {
        op: ADD,
        a: 0,
        b: 1,
    };
    let desired = Program {
        op: ADD,
        a: 0,
        b: 2,
    };
    assert_eq!(m.program(&x, Some(ADD)), first);
    let common = links::indices(desired, &x.args)
        .find(|j| !links::indices(first, &x.args).any(|k| k == *j))
        .unwrap();
    assert!(common >= WIDTH);
    m.weights[common] = 1;
    let selected = m.program(&x, Some(ADD));
    assert_eq!(selected, desired);
    assert_eq!(x.answer(selected).unwrap().evidence, [0, 2]);
    m.weights[common] = 0;
    assert_eq!(m.program(&x, Some(ADD)), first);
}

#[test]
fn context_is_bounded_and_never_relaxes_the_proof_budget() {
    let query = (0..100).map(|i| format!("token{i} ")).collect::<String>();
    let problem = Problem::parse(&query, &"7 ".repeat(LIMIT), true).unwrap();
    assert_eq!(problem.args.len(), LIMIT);
    assert!(Problem::parse(&query, &"7 ".repeat(LIMIT + 1), true).is_none());
    let model = fit_linked(TRAIN).unwrap().0;
    assert!(model
        .predict(Q, &format!("I saw 7 {}.", "crates ".repeat(200)))
        .is_none());
    assert!(model.predict(Q, "The count is unknown.").is_none());
    let one = model.predict(Q, "Mia owns 12 crates.").unwrap();
    assert_eq!(one.text, "12");
    assert_eq!(one.evidence, [0]);
}

#[test]
fn no_partial_integers_and_no_unsigned_reinterpretation() {
    for s in [
        "− 42 kg",
        "-$75",
        "−1 007",
        "9/12",
        "9 / 12",
        "3⁄8",
        "1.5",
        ".5",
        "5-12",
        "3–9",
        "9 − 2",
        "2024-07-14",
        "2024/07/14",
        "12 %",
        "11:30",
        "7 125 000",
        "1000000",
        "999 999,50",
    ] {
        for linked in [false, true] {
            assert!(
                Problem::parse_with_policy("count?", s, linked, true).is_none(),
                "{s}"
            );
        }
    }
    let x = Problem::parse_with_policy(
        "count?",
        "On 2024-04-04 I saw 1 024 boxes and 6 bags.",
        false,
        true,
    )
    .unwrap();
    assert_eq!(
        x.args.iter().map(|a| a.value).collect::<Vec<_>>(),
        [1024, 6]
    );
}

#[test]
fn explicit_pairs_match_across_layouts_execution_and_evaluation() {
    let a = "Il y a 9 outils. Le mur mesure 23 mètres. Il reste 12 outils.";
    let b = "Rae has 4 coins. Kai has 13 coins.";
    for selector in [fit(TRAIN).unwrap().0, fit_linked(TRAIN).unwrap().0] {
        let encoded = selector.encode();
        let selector = selector.with_checked_numbers();
        assert_eq!(encoded, selector.encode());
        assert!(selector
            .answer(&Problem::new(Q, PASSAGE).unwrap())
            .is_none());
        let mut executor = NumericAnfExecutor::new().unwrap();
        let mut exam = String::new();
        for (q, p, expected, op, ids) in [
            ("Combien d’outils au total ?", a, "21", "sum", vec![0, 2]),
            ("How many coins in total?", b, "17", "sum", vec![0, 1]),
            (
                "How many fewer coins does Rae have than Kai?",
                b,
                "9",
                "absolute_gap",
                vec![0, 1],
            ),
            (
                "How many coins combined?",
                "Rae has 1 007 coins and Kai has 9 coins.",
                "1016",
                "sum",
                vec![0],
            ),
        ] {
            let ans = selector.predict(q, p).unwrap();
            assert_eq!(ans.text, expected);
            assert_eq!(ans.evidence, ids);
            assert_eq!(ans.operator, op);
            let (native, receipt) = selector.predict_anf(q, p, &mut executor).unwrap();
            assert_eq!(native, Some(ans));
            assert!(receipt.is_some());
            exam.push_str(&format!("{q}\t{p}\t{expected}\n"));
        }
        let q = "How many coins in total?";
        for p in [
            "4 coins. 3 cards.",
            "4 coins. 3 coins. 6 coins.",
            "4 coins. -2 coins.",
        ] {
            assert!(selector.predict(q, p).is_none(), "{p}");
            assert!(matches!(
                selector.predict_anf(q, p, &mut executor),
                Ok((None, None))
            ));
            exam.push_str(&format!("{q}\t{p}\t7\n"));
        }
        assert!(selector
            .predict(
                "How many more coins does Ali have than Kai?",
                "Ali has 4 coins. Kai has 3 cards. Mina has 2 coins."
            )
            .is_none());
        let score = selector.evaluate(&exam).unwrap();
        assert_eq!((score.rows, score.emitted, score.exact), (7, 4, 4));
    }
}

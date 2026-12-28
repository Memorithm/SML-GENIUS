use sml_tutor::episodic::operations::extended::ir::characterization::{
    comparison::{Mode, Model},
    Refusal,
};
const LABELS: &str = include_str!("../../../scripts/episodic/astra/comparisons.jsonl");
const Q: &str = "How many beads do they have altogether?";
const P: &str =
    "Iris has 16 beads. Otto has 3 more beads than Iris. Jill has twice as many beads as Otto.";
fn model() -> Model {
    Model::fit(LABELS).unwrap()
}

#[test]
fn comparison_needed_positions_follow_the_target_before_arithmetic() {
    let m = model();
    let q = "How many beads does Otto have?";
    for n in ["16", "0", "256", "invalid"] {
        let p = P.replace("16", n);
        let plan = m.plan(q, &p, Mode::Both).unwrap();
        assert_eq!(plan.needed, [0, 1]);
        assert_eq!(plan.paths[0][1].to, "Otto");
    }
    let d = m.read(q, P, Mode::Both, 10000);
    assert_eq!(d.answer.as_deref(), Some("19"));
    assert_eq!(d.proof.steps.len(), 1);
    assert_eq!(
        m.read(Q, P, Mode::Off, 10000).refusal,
        Some(Refusal::Unsupported)
    );
    let all = m.read(Q, P, Mode::Both, 10000);
    assert_eq!(all.answer.as_deref(), Some("73"));
    assert_eq!(all.proof.literals.len(), 3);
    assert!(all.proof.steps.iter().all(|s| s.native_parity));
}

#[test]
fn comparison_inverts_only_the_necessary_edges() {
    let m = model();
    let p = "Otto has 3 more beads than Iris. Jill has twice as many beads as Otto.";
    let q = "If Jill has 38 beads, how many beads do the three of them have in total?";
    let d = m.read(q, p, Mode::Both, 10000);
    assert_eq!(d.answer.as_deref(), Some("73"));
    let plan = d.plan.unwrap();
    let count = plan.target.cardinality.unwrap();
    assert_eq!(&q[count.start..count.end], "three");
    assert_eq!(plan.facts.len(), 3);
    assert_eq!(plan.paths[0].iter().filter(|x| x.inverse).count(), 2);
    assert_eq!(m.read(q, p, Mode::Forward, 10000).answer, None);
    assert_eq!(
        m.read(&q.replace("three", "four"), p, Mode::Both, 10000)
            .refusal,
        Some(Refusal::Conflict)
    );
}

#[test]
fn comparison_links_survive_order_and_resolve_a_unique_pronoun() {
    let m = model();
    let p =
        "Jill has twice as many beads as Otto. Otto has 3 more beads than Iris. Iris has 16 beads.";
    assert_eq!(m.read(Q, p, Mode::Local, 10000).answer, None);
    assert_eq!(
        m.read(Q, p, Mode::Forward, 10000).answer.as_deref(),
        Some("73")
    );
    let p = "Inès has 22 beads. She has 4 fewer beads than Olga.";
    assert_eq!(
        m.read(Q, p, Mode::Both, 10000).answer.as_deref(),
        Some("48")
    );
    let p = "Inès has 22 beads. Olga has 2 beads. She has 4 fewer beads than Ada.";
    assert_eq!(
        m.read(Q, p, Mode::Both, 10000).refusal,
        Some(Refusal::Ambiguous)
    );
}

#[test]
fn comparison_fraction_and_offset_reverse_in_the_right_order() {
    let m = model();
    for (p, n) in [
        (
            "Fina has 3 more than half as many beads as Edna. Edna has 14 beads.",
            "24",
        ),
        (
            "Fina has 3 more than half as many beads as Edna. Fina has 10 beads.",
            "24",
        ),
        (
            "Fina has 3 fewer than twice as many beads as Edna. Fina has 11 beads.",
            "18",
        ),
        (
            "Fina has one-third as many beads as Edna. Edna has 12 beads.",
            "16",
        ),
        (
            "Fina has 3/4 as many beads as Edna. Edna has 12 beads.",
            "21",
        ),
        (
            "Fina has 25 percent fewer beads than Edna. Edna has 12 beads.",
            "21",
        ),
        (
            "Fina has 25% more beads than Edna. Fina has 15 beads.",
            "27",
        ),
    ] {
        let d = m.read(Q, p, Mode::Both, 50000);
        assert_eq!(d.answer.as_deref(), Some(n), "{p}: {:?}", d.refusal);
        assert_eq!(
            d.proof.gates,
            d.proof.steps.iter().map(|z| z.gates).sum::<usize>()
        );
    }
}

#[test]
fn comparison_implicit_unit_requires_one_consistent_object() {
    let m = model();
    let p="Jo has double the number of red socks as Ada, who has 4 more socks than Bea. Bea has 8 red socks.";
    assert_eq!(
        m.read("How many does Jo have?", p, Mode::Both, 50000)
            .answer
            .as_deref(),
        Some("24")
    );
    assert_eq!(
        m.read(
            "How many red socks does Jo have?",
            &p.replace("8 red", "8 blue"),
            Mode::Both,
            50000
        )
        .refusal,
        Some(Refusal::Dimension)
    );
}

#[test]
fn comparison_validates_even_an_unselected_branch() {
    let m = model();
    let q = "How many beads does Otto have?";
    for tail in [
        " May has 99 fewer beads than Otto.",
        " May has half as many beads as Otto.",
        " Jill has 38 beads.",
        " May has 3 more beads than Kim. Kim has 3 fewer beads than May.",
    ] {
        let d = m.read(q, &format!("{P}{tail}"), Mode::Both, 50000);
        assert!(d.answer.is_none() && d.proof.steps.is_empty() && d.proof.gates == 0);
    }
}

#[test]
fn comparison_wrong_relation_vetoes_even_an_equal_answer() {
    let swap = LABELS.replace("\"plus\"", "\"minus\"");
    let p = "Vera has 16 beads. Nina has 0 more beads than Vera.";
    let m = Model::fit(&swap).unwrap();
    let d = m.read(Q, p, Mode::Both, 50000);
    assert_eq!(d.refusal, Some(Refusal::Conflict));
    assert!(d.answer.is_none() && d.proof.gates == 0);
    let collision = Model::fit(&format!("{LABELS}{swap}")).unwrap();
    assert_eq!(
        collision.read(Q, p, Mode::Both, 50000).refusal,
        Some(Refusal::Ambiguous)
    );
    let empty = Model::fit(LABELS.lines().next().unwrap()).unwrap();
    assert_eq!(
        empty.read(Q, p, Mode::Both, 50000).refusal,
        Some(Refusal::Untrained)
    );
}

#[test]
fn comparison_budget_never_falls_back_to_the_reference_number() {
    let m = model();
    let p = "Rudy has 3 times as many beads as Kate. Rudy has 54 beads.";
    let d = m.read(Q, p, Mode::Both, 50000);
    assert_eq!(d.answer.as_deref(), Some("72"));
    let cost = d.proof.gates;
    for limit in [0, 1, cost - 1] {
        let d = m.read(Q, p, Mode::Both, limit);
        assert_eq!(d.refusal, Some(Refusal::Budget));
        assert!(d.answer.is_none() && d.proof.gates <= limit);
    }
    assert_eq!(m.read(Q, p, Mode::Both, cost).answer, d.answer);
}

#[test]
fn comparison_exhaustive_integral_inverse_and_conflicting_remainders() {
    let m = model();
    for k in 2..=6 {
        for y in 0..=50 {
            let p = format!("Fina has {k} times as many beads as Edna. Fina has {y} beads.");
            let d = m.read("How many beads does Edna have?", &p, Mode::Both, 50000);
            if y % k == 0 {
                assert_eq!(d.answer, Some((y / k).to_string()));
                assert!(d
                    .proof
                    .steps
                    .iter()
                    .any(|s| s.op == "div" && s.native_parity));
            } else {
                assert_eq!(d.refusal, Some(Refusal::Domain));
                assert_eq!(d.proof.gates, 0);
            }
        }
    }
}

#[test]
fn comparison_rejects_mixed_times_and_unbound_quantities() {
    let m = model();
    for p in [
        "Nia had 20 beads. Zoe has half as many beads as Nia.",
        "Nia collected 20 beads. Zoe collects twice as many beads as Nia.",
        "Nia has 5 beads. Zoe has 3 times as many beads as Nia. Max has some beads.",
        "Nia has 20 beads. Zoe has half as many beads as Nia. She has 7 beads.",
        "Nia has 2 red beads. Zoe has twice as many blue beads as Nia.",
    ] {
        let d = m.read(Q, p, Mode::Both, 10000);
        assert!(d.answer.is_none() && d.proof.steps.is_empty());
    }
}

//! Distinguish question conditions, requested units and passage evidence.
use sml_tutor::episodic::operations::extended::ir::{
    characterization::{
        bridge::{Mode, Model, Role},
        Refusal,
    },
    Source,
};
const TRAIN: &str = include_str!("../../../scripts/episodic/astra/bridges.jsonl");
const Q: &str = "If there are 5 pallets, how many seals are there?";
const P: &str = "Each bin contains 3 seals. Every pallet holds 5 bins. There are 5 desks.";
fn model() -> Model {
    Model::fit(TRAIN).unwrap()
}

#[test]
fn forward_witness_agrees_with_backward_noncontiguous_sources() {
    let m = model();
    for mode in [Mode::All, Mode::Local] {
        let d = m.solve(Q, P, mode, 5000);
        assert!(d.answer.is_none() && d.verified_path.is_none() && d.gates == 0);
    }
    for mode in [Mode::Units, Mode::Both] {
        let d = m.solve(Q, P, mode, 5000);
        assert_eq!(d.answer.as_deref(), Some("75"));
        assert_eq!(d.plan.needed, [0, 1, 3]);
        assert_eq!(d.plan.path, [3, 1, 0]);
        assert_eq!(d.plan.path, d.verified_path.unwrap());
        assert_eq!(d.plan.mentions[3].number.source, Source::Question);
        assert_eq!(d.plan.mentions[1].number.source, Source::Passage);
        assert_eq!(d.plan.mentions[1].role, Some(Role::Rate));
        assert_eq!(d.steps[0].value, "25");
        assert!(d.steps.iter().all(|s| s.native_parity));
        assert_eq!(d.gates, d.steps.iter().map(|x| x.gates).sum::<usize>());
    }
}

#[test]
fn a_question_rate_can_be_the_middle_of_the_chain() {
    let m = model();
    let p = "Il y a 9 boîtes. Chaque pochette contient 4 clés.";
    let q = "Combien de clés y a-t-il si chaque boîte contient 2 pochettes ?";
    let d = m.solve(q, p, Mode::Both, 10000);
    assert_eq!(d.answer.as_deref(), Some("72"));
    assert_eq!(d.plan.path, [0, 2, 1]);
    let u = d.plan.mentions[2].input.unwrap();
    assert_eq!(&q[u.start..u.end], "boîte");
    let v = d.plan.target.unwrap();
    assert_eq!(&q[v.start..v.end], "clés");
    let inverted = m.solve(
        "Si chaque boîte contient 2 pochettes, combien de clés y a-t-il ?",
        p,
        Mode::Both,
        10000,
    );
    assert_eq!(d.answer, inverted.answer);
    assert_eq!(d.plan.path, inverted.plan.path);
}

#[test]
fn changing_goal_does_not_change_facts_or_force_question_number() {
    let m = model();
    let p = "Each tin holds 3 pearls. There are 4 tins.";
    let q = "How many pearls are there if there are 3 lamps?";
    let d = m.solve(q, p, Mode::Both, 4000);
    assert_eq!(d.answer.as_deref(), Some("12"));
    assert_eq!(d.plan.needed, [0, 1]);
    let z = m.solve(&Q.replace("seals", "bins"), P, Mode::Both, 4000);
    assert_eq!(z.answer.as_deref(), Some("25"));
    assert_eq!(z.plan.path, [3, 1]);
}

#[test]
fn magnitude_neutral_and_budget_tight() {
    let m = model();
    let a = m.solve(Q, P, Mode::Both, 10000);
    let b = m.solve(
        &Q.replace('5', "8"),
        &P.replace('3', "7"),
        Mode::Both,
        10000,
    );
    assert_eq!(a.plan.needed, b.plan.needed);
    assert_eq!(a.plan.path, b.plan.path);
    for (x, y) in a.plan.mentions.iter().zip(b.plan.mentions.iter()) {
        assert_eq!((x.margin, x.input, x.role), (y.margin, y.input, y.role));
    }
    assert_eq!(b.answer.as_deref(), Some("280"));
    let c = m.solve(Q, P, Mode::Both, a.gates);
    assert_eq!(a.answer, c.answer);
    let short = m.solve(Q, P, Mode::Both, a.gates - 1);
    assert_eq!(short.refusal, Some(Refusal::Budget));
    assert!(short.answer.is_none() && short.gates < a.gates);
    assert_eq!(short.plan.path, a.plan.path);
    let zero = m.solve(Q, P, Mode::Both, 0);
    assert!(zero.gates == 0 && zero.steps.is_empty() && zero.answer.is_none());
}

#[test]
fn contradictory_or_incomplete_conditions_never_start_a_gate() {
    let m = model();
    for q in [
        "If there are -5 pallets, how many seals are there?",
        "If there are 5.2 pallets, how many seals are there?",
        "If there are 5 pallets, how many seals were lost?",
        "If there are 5 pallets, how many seals are there now?",
        "If there are 5 pallets or 6 pallets, how many seals are there?",
        "If there are 5 pallets, how many seals are there? Note.",
        "If there are only 5 pallets, how many seals are there?",
        "If there are 5/7 pallets, how many seals are there?",
        "If there are 5 bins, how many seals are there?",
        "If there are 5 pallets, how many seals are there",
    ] {
        let d = m.solve(q, P, Mode::Both, 5000);
        assert!(
            d.answer.is_none() && d.verified_path.is_none() && d.gates == 0,
            "{q}"
        );
    }
    for extra in [
        " Note.",
        " There are 8 bins.",
        " Every chest holds 2 pens.",
        " Each desk holds 2 desks.",
        " There are 50%.",
        " There are 1 liters.",
        " Each bucket holds 5 lamps. Each lamp holds 2 buckets.",
    ] {
        let d = m.solve(Q, &format!("{P}{extra}"), Mode::Both, 5000);
        assert!(
            d.answer.is_none() && d.verified_path.is_none() && d.gates == 0,
            "{extra}"
        );
    }
}

#[test]
fn roles_are_learned_and_bad_votes_cannot_invoke_arithmetic() {
    for change in ["base", "keep"] {
        let mut a = String::new();
        for line in TRAIN.lines() {
            let row = if line.contains(" holds ") {
                line.replace("\"rate\"", &format!("\"{change}\""))
            } else {
                line.to_owned()
            };
            a += &row;
            a += "\n";
        }
        let m = Model::fit(&a).unwrap();
        let d = m.solve(Q, P, Mode::Both, 5000);
        assert!(d.answer.is_none() && d.verified_path.is_none() && d.gates == 0);
        assert_ne!(d.plan.mentions[1].role, Some(Role::Rate));
        assert_ne!(d.plan.weights, model().select(Q, P, Mode::Both).weights);
    }
}

#[test]
fn source_identity_and_training_limits_fail_closed() {
    assert!(Model::fit(&TRAIN.replacen("\"Question\"", "\"Passage\"", 1)).is_err());
    assert!(Model::fit(&format!("{TRAIN}{TRAIN}")).is_err());
    assert!(Model::fit(&TRAIN.replacen("{", "{\"answer\":5,", 1)).is_err());
    assert!(Model::fit("").is_err());
    let m = model();
    assert_eq!(
        m.solve(Q, &"3 ".repeat(65), Mode::Both, 4000).refusal,
        Some(Refusal::Budget)
    );
    assert_eq!(
        m.solve(&"x".repeat(2049), P, Mode::Both, 4000).refusal,
        Some(Refusal::Source)
    );
}

#[test]
fn equal_digits_in_the_question_are_distinct_proposals() {
    let m = model();
    let q = "If Ken has 22 pencils at 22 cents each, how much did he pay?";
    let r = m.select(q, "Ken needs 100 pencils.", Mode::All);
    assert_eq!(r.needed, [0, 1, 2]);
    assert_ne!(r.mentions[1].number, r.mentions[2].number);
    assert_eq!(r.mentions[2].number.source, Source::Question);
    assert!(r.path.is_empty());
    assert!(m
        .solve(q, "Ken needs 100 pencils.", Mode::Both, 4000)
        .answer
        .is_none());
}

#[test]
fn validate_even_the_last_factor_before_the_first_gate() {
    let m = model();
    let huge = "9".repeat(155);
    for p in [
        P.replace('3', &huge),
        P.replace("5 desks", &format!("{huge} desks")),
    ] {
        let d = m.solve(Q, &p, Mode::Both, 4_000_000);
        assert_eq!(d.refusal, Some(Refusal::Domain));
        assert!(d.verified_path.is_none() && d.steps.is_empty() && d.gates == 0);
    }
    let z = m.solve(Q, &P.replace('3', "0"), Mode::Both, 4000);
    assert_eq!(z.answer.as_deref(), Some("0"));
}

#[test]
fn reordering_clauses_keeps_proof_and_rebinds_positions() {
    let m = model();
    let d = m.solve(
        Q,
        "There are 5 desks. Every pallet holds 5 bins. Each bin contains 3 seals.",
        Mode::Both,
        5000,
    );
    assert_eq!(d.answer.as_deref(), Some("75"));
    assert_eq!(d.verified_path, Some(vec![3, 1, 2]));
    assert_eq!(d.plan.needed, [1, 2, 3]);
    let conflict=m.solve(Q,"There are 5 desks. Every pallet holds 5 bins. Each bin contains 3 seals. There are 5 bins.",Mode::Both,5000);
    assert!(conflict.answer.is_none() && conflict.gates == 0);
}

#[test]
fn matching_one_count_does_not_prove_a_dependency() {
    let m = model();
    let p = "There are 30 bottles. A waiter sells 7.";
    let q = "If a customer returns 5, how many bottles remain?";
    let plan = m.select(q, p, Mode::Units);
    assert!(plan.path.is_empty());
    assert_eq!(plan.needed, [0, 1, 2]);
    assert_eq!(
        m.select(q, p, Mode::Both).needed,
        m.select(q, p, Mode::Local).needed
    );
    assert!(m.solve(q, p, Mode::Both, 4000).answer.is_none());
}

#[test]
fn extension_retains_the_original_proof_even_at_the_budget_boundary() {
    use sml_tutor::episodic::operations::extended::ir::characterization::{
        bridge::Extension, dependencies,
    };
    let m = model();
    let old = dependencies::Model::fit(include_str!(
        "../../../scripts/episodic/astra/dependencies.jsonl"
    ))
    .unwrap();
    let p = "Nina avait 21 cartes. Nina en donne 6. Elle en reçoit 3.";
    let q = "Combien de cartes possède Nina maintenant ?";
    for limit in [0, 4000] {
        let expected = old.inventory(q, p, dependencies::Use::Both, limit);
        let Extension::Retained { original } = m.extend(&old, q, p, Mode::Both, limit) else {
            panic!("replaced an existing selection")
        };
        assert_eq!(
            serde_json::to_vec(&original).unwrap(),
            serde_json::to_vec(&expected).unwrap()
        );
        assert_eq!(original.answer.is_some(), limit > 0);
        let Extension::Proposed { prior, candidate } = m.extend(&old, Q, P, Mode::Both, limit)
        else {
            panic!("missing proposal")
        };
        assert!(prior.refusal.is_some());
        assert_eq!(candidate.answer.is_some(), limit > 0);
        assert!(candidate.gates <= limit);
    }
}

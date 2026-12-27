//! Roles and source identities are checked before any numerical answer.
use sml_tutor::episodic::operations::extended::ir::{
    characterization::{
        necessity::{Policy, Selector},
        Mode, Model, Refusal,
    },
    Source,
};

const TRAIN: &str = include_str!("../../../scripts/episodic/astra/necessity.jsonl");
const ROLES: &str = include_str!("../../../scripts/episodic/astra/inventory.jsonl");
const P: &str = "File number 50. Tom had 10 stars. Lila had 10 stars. Tom gave 3 stars to Lila.";
const Q: &str = "How many stars does Lila have now?";
const OTHER: &str = "How many stars does Tom have now?";
fn trained() -> Selector {
    Selector::fit(TRAIN, Policy::Joint).unwrap()
}

#[test]
fn same_value_different_question_changes_only_the_required_anchor() {
    let f = trained();
    let m = Model::fit(ROLES).unwrap();
    let prior = m.read(Q, P, 4000, Mode::Learned);
    let off = Selector::fit(TRAIN, Policy::All)
        .unwrap()
        .inventory(&m, Q, P, 4000);
    assert_eq!(
        serde_json::to_value(prior).unwrap(),
        serde_json::to_value(off.inventory).unwrap()
    );
    for (q, anchor, y) in [(Q, 2, "13"), (OTHER, 1, "7")] {
        let d = f.inventory(&m, q, P, 4000);
        assert!(d.selection.refusal.is_none());
        let chosen: Vec<_> = d
            .selection
            .proposals
            .iter()
            .enumerate()
            .filter(|(_, r)| r.required == Some(true))
            .map(|(i, _)| i)
            .collect();
        assert_eq!(chosen, [anchor, 3]);
        assert_eq!(d.inventory.answer.as_deref(), Some(y));
        assert!(d.inventory.proof.gates > 0);
        assert_eq!(
            d.inventory
                .proof
                .leaves
                .iter()
                .map(|l| l.observation)
                .collect::<Vec<_>>(),
            chosen
        );
        for fact in d.inventory.verified_sources {
            assert_eq!(fact.number, d.selection.proposals[fact.index].number);
        }
    }
}

#[test]
fn the_margin_is_learned_and_a_wrong_mask_cannot_start_execution() {
    let flip = TRAIN
        .lines()
        .map(|l| {
            let mut v: serde_json::Value = serde_json::from_str(l).unwrap();
            for a in v["labels"].as_array_mut().unwrap() {
                a[3] = (!a[3].as_bool().unwrap()).into();
            }
            v.to_string()
        })
        .collect::<Vec<_>>()
        .join("\n");
    let other = Selector::fit(&flip, Policy::Joint).unwrap();
    let good = trained().select(Q, P);
    let bad = other.inventory(&Model::fit(ROLES).unwrap(), Q, P, 4000);
    assert_ne!(bad.selection.weights, good.weights);
    for (x, y) in good.proposals.iter().zip(&bad.selection.proposals) {
        assert_eq!(x.number, y.number);
        assert_ne!(x.required, y.required);
        assert_eq!(x.margin, -y.margin);
    }
    assert_eq!(bad.inventory.refusal, Some(Refusal::Conflict));
    assert!(bad.inventory.answer.is_none());
    assert_eq!(bad.inventory.proof.gates, 0);
    assert!(bad.inventory.proof.steps.is_empty());
}

#[test]
fn no_magnitude_or_name_identity_in_the_model() {
    let f = trained();
    let bits = |q, p| {
        f.select(q, p)
            .proposals
            .into_iter()
            .map(|x| (x.attributes, x.margin, x.required))
            .collect::<Vec<_>>()
    };
    let renamed = P
        .replace("Lila", "Élise")
        .replace("Tom", "Sébastien")
        .replace("50", "0")
        .replace("10", "827");
    assert_eq!(bits(Q, P), bits(&Q.replace("Lila", "Élise"), &renamed));
    let d = f.select(&Q.replace("Lila", "Élise"), &renamed);
    let anchor = d.proposals[2].number;
    assert_eq!(anchor.source, Source::Passage);
    assert_eq!(&renamed[anchor.start..anchor.end], "827");
    assert_ne!(d.passage, f.select(Q, P).passage);
    assert_eq!(d.weights, trained().select(Q, P).weights);
}

#[test]
fn annotations_are_bound_to_actual_byte_ranges_and_sources() {
    let sample = r#"{"question":"How many blue?","passage":"Éva has 8 blue and 8 red.","labels":[["Passage",9,10,true],["Passage",20,21,false]]}"#;
    assert!(Selector::fit(sample, Policy::Joint).is_ok());
    for forged in [
        sample.replace("9,10", "20,21"),
        sample.replace("Passage", "Question"),
        sample.replace("20,21", "19,20"),
        sample.replace("false", "true"),
        sample.replace("\"labels\"", "\"answer\":8,\"labels\""),
        format!("{sample}\n{sample}"),
    ] {
        assert!(Selector::fit(&forged, Policy::Joint).is_err());
    }
}

#[test]
fn no_silent_truncation_or_budget_fallback() {
    let f = trained();
    let m = Model::fit(ROLES).unwrap();
    for p in [
        "No facts.".into(),
        "X".repeat(16385),
        "File number 80. ".repeat(257),
        format!("{P} Indeterminate 3-9."),
    ] {
        let d = f.inventory(&m, Q, &p, 4000);
        assert!(d.selection.refusal.is_some());
        assert_eq!(d.inventory.proof.gates, 0);
        assert!(d.inventory.answer.is_none());
    }
    let d = f.inventory(&m, Q, P, 0);
    assert!(d.selection.refusal.is_none());
    assert_eq!(d.inventory.refusal, Some(Refusal::Budget));
    assert_eq!(d.inventory.proof.gates, 0);
    assert!(d.inventory.answer.is_none());
}

#[test]
fn other_accounts_are_still_checked_even_when_irrelevant_to_the_answer() {
    let f = trained();
    let m = Model::fit(ROLES).unwrap();
    let d = f.inventory(&m, Q, &P.replacen("10", "1", 1), 4000);
    assert_eq!(d.selection.proposals[1].required, Some(false));
    assert_eq!(d.inventory.refusal, Some(Refusal::Domain));
    assert_eq!(d.inventory.proof.gates, 0);
}

#[test]
fn explicit_question_occurrences_are_separate_from_passage_positions() {
    let d = trained().select("How many pages in 5 days?", "Beth reads 8 pages per day.");
    assert_eq!(d.proposals.len(), 2);
    assert_eq!(d.proposals[0].number.source, Source::Passage);
    assert_eq!(d.proposals[1].number.source, Source::Question);
    assert!(d.proposals.iter().all(|p| p.required == Some(true)));
}

#[test]
fn relevance_breaks_a_role_tie_but_cannot_bypass_the_witness() {
    // Deliberately conflicting role lesson, same alignment as the opening.
    let mixed = ROLES.trim_end().to_owned()
        + "\n"
        + r#"{"question":"How many stars does Lila have now?","passage":"Lila had 10 stars. Tom gave 3 stars to Lila.","roles":["other","inflow"],"target":"forward"}"#;
    let m = Model::fit(&mixed).unwrap();
    assert_eq!(
        m.read(Q, P, 4000, Mode::Learned).refusal,
        Some(Refusal::Ambiguous)
    );
    let f = trained();
    let d = f.inventory(&m, Q, P, 4000);
    assert_eq!(d.inventory.answer.as_deref(), Some("13"));
    assert!(d.inventory.hypotheses[2].chosen.is_none());
    // Swap only the equally valued opening quantities in the training
    // supervision. The same 10 + 3 would be numerically indistinguishable.
    let swapped = r#"{"question":"How many stars does Lila have now?","passage":"File number 50. Tom had 10 stars. Lila had 10 stars. Tom gave 3 stars to Lila.","labels":[["Passage",12,14,false],["Passage",24,26,true],["Passage",43,45,false],["Passage",62,63,true]]}"#;
    let s = Selector::fit(swapped, Policy::Joint).unwrap();
    let rejected = s.inventory(&m, Q, P, 4000);
    assert_eq!(
        rejected
            .selection
            .proposals
            .iter()
            .map(|r| r.required)
            .collect::<Vec<_>>(),
        [Some(false), Some(true), Some(false), Some(true)]
    );
    assert!(rejected.inventory.answer.is_none());
    assert_eq!(rejected.inventory.proof.gates, 0);
}

//! Public contracts. No test corpus or production model is required.
use sml_tutor::episodic::operations::extended::ir::characterization::{
    Edge, Form, Mode, Model, Refusal,
};
const LABELS: &str = include_str!("../../../scripts/episodic/astra/inventory.jsonl");
const Q: &str = "How many beads does Pia have now?";
const P: &str = "Pia had 20 beads. Ray gave 8 beads to Pia. Pia sent 4 beads to Eve.";
const MAX: usize = 4_000_000;

#[test]
fn edge_and_form_predictions_have_separate_causal_effects() {
    let m = Model::fit(LABELS).unwrap();
    let d = m.read(Q, P, MAX, Mode::Learned);
    assert_eq!(d.answer.as_deref(), Some("24"), "{d:?}");
    assert_eq!(d.attempted, Some(Form::Forward));
    assert_eq!(
        d.verified_sources
            .iter()
            .map(|f| f.edge)
            .collect::<Vec<_>>(),
        [Edge::Opening, Edge::Inflow, Edge::Outflow]
    );
    assert_eq!(d.proof.steps.len(), 2);
    assert_eq!(d.proof.steps[0].value, "28");
    assert_eq!(d.proof.gates, d.proof.truth2 + d.proof.wide);
    assert!(d.proof.gates > 0);
    for mode in [Mode::Lexical, Mode::Structure, Mode::Off] {
        let control = m.read(Q, P, MAX, mode);
        assert!(control.answer.is_none());
        assert_eq!(control.proof.gates, 0);
    }
    let q = "How many beads did Pia have initially?";
    let p = "Ray gave 8 beads to Pia. Pia sent 4 beads to Eve. Pia now has 24 beads.";
    let r = m.read(q, p, MAX, Mode::Learned);
    assert_eq!(r.attempted, Some(Form::Inverse));
    assert_eq!(r.answer.as_deref(), Some("20"), "{r:?}");
    let f = m.read(q, p, MAX, Mode::Fixed);
    assert_eq!(r.comparisons, f.comparisons);
    assert_eq!(f.refusal, Some(Refusal::Proof));
    assert_eq!(f.proof.gates, 0);
}

#[test]
fn changing_the_endpoints_changes_the_operation_not_the_source() {
    let m = Model::fit(LABELS).unwrap();
    let q = "Combien de billes a Nina maintenant ?";
    for (event, expected) in [
        ("Nina donne 3 billes à Jo", "10"),
        ("Jo donne 3 billes à Nina", "16"),
    ] {
        for id in [42, 314159] {
            let p = format!("Dossier {id}. Nina avait 13 billes. Nina avait 13 cartes. {event}.");
            let d = m.read(q, &p, MAX, Mode::Learned);
            assert_eq!(d.answer.as_deref(), Some(expected), "{d:?}");
            assert_eq!(
                d.verified_sources
                    .iter()
                    .map(|f| f.index)
                    .collect::<Vec<_>>(),
                [1, 3]
            );
            for f in &d.verified_sources {
                assert_eq!(&p[f.owner.start..f.owner.end], "Nina");
                assert_eq!(&p[f.item.start..f.item.end], "billes");
            }
        }
    }
}

#[test]
fn incomplete_or_invalid_sources_never_reach_the_circuit() {
    let m = Model::fit(LABELS).unwrap();
    for p in [
        "Pia gave 7 beads to Eva.",
        "Pia had 1 beads. Pia gave 2 beads to Eva. Eva gave 4 beads to Pia.",
        "Pia had 6 beads. Pia gave 3 beads to Eva. Pia had 5 beads.",
        "Pia had 12 beads. Ray gave 2 beads to Pia or Ava.",
        "Pia had 12 beads. Pia did not give 3 beads to Eva.",
        "Pia had 7 beads. Pia gave 3 kg to Ray.",
        "Pia had 20 beads. Ray gave about 8 beads to Pia.",
        "Pia had 1 beads. Ray gave -3 beads to Pia.",
        "Pia had 30 beads. Pia gave 3 beads to Pia.",
    ] {
        let d = m.read(Q, p, MAX, Mode::Learned);
        assert!(d.answer.is_none() && d.refusal.is_some(), "{d:?}");
        assert_eq!(d.proof.gates, 0);
    }
    let overflow = format!("Pia had {} beads.", "3 beads and ".repeat(52));
    let d = m.read(Q, &overflow, MAX, Mode::Learned);
    assert!(!d.unparsed.is_empty());
    assert_eq!(d.refusal, Some(Refusal::Source));
}

#[test]
fn training_annotations_change_predictions_but_cannot_certify_themselves() {
    assert!(Model::fit(&LABELS.replace("\"roles\"", "\"answer\"")).is_err());
    let poisoned = Model::fit(&LABELS.replace("\"inflow\"", "\"outflow\"")).unwrap();
    let d = poisoned.read(Q, P, MAX, Mode::Learned);
    assert_eq!(d.hypotheses[1].chosen, Some(Edge::Outflow));
    assert_eq!(d.refusal, Some(Refusal::Proof));
    assert_eq!(d.proof.gates, 0);
    let mislabeled = Model::fit(&LABELS.replace("\"forward\"", "\"inverse\"")).unwrap();
    let d = mislabeled.read(Q, P, MAX, Mode::Learned);
    assert_eq!(d.attempted, Some(Form::Inverse));
    assert_eq!(d.refusal, Some(Refusal::Proof));
    assert_eq!(d.proof.gates, 0);
    let ambiguous = Model::fit(
        &format!(
            "{LABELS}\n{}",
            LABELS
                .lines()
                .next()
                .unwrap()
                .replace("\"forward\"", "\"inverse\"")
        )
        .replace("\n\n", "\n"),
    )
    .unwrap();
    assert_eq!(
        ambiguous.read(Q, P, MAX, Mode::Learned).refusal,
        Some(Refusal::Ambiguous)
    );
}

#[test]
fn trace_is_deterministic_and_budget_bound() {
    let m = Model::fit(LABELS).unwrap();
    let read = |b| m.read(Q, P, b, Mode::Learned);
    let d = read(MAX);
    assert_eq!(
        serde_json::to_vec(&d).unwrap(),
        serde_json::to_vec(&read(MAX)).unwrap()
    );
    assert_eq!(read(d.proof.gates).answer, d.answer);
    let under = read(d.proof.gates - 1);
    assert_eq!(under.refusal, Some(Refusal::Budget));
    assert!(under.answer.is_none() && under.proof.gates < d.proof.gates);
}

#[test]
fn bound_the_selected_graph_and_never_truncate_the_tail() {
    let m = Model::fit(LABELS).unwrap();
    let transfer = "Pia gave 1 beads to Eva. ";
    let transfer_set = |count| {
        format!(
            "File number 918. Pia had 200 beads. {}",
            transfer.repeat(count)
        )
    };
    let full = transfer_set(127);
    let d = m.read(Q, &full, MAX, Mode::Learned);
    assert_eq!(d.answer.as_deref(), Some("73"));
    assert_eq!(d.proof.steps.len(), 127);
    assert_eq!(d.observations.len(), 129);
    assert_eq!(d.excluded.len(), 1);
    let failed = m.read(Q, &(full + "Unknown claim."), MAX, Mode::Learned);
    assert!(failed.answer.is_none() && failed.proof.gates == 0);
    let overflow = m.read(Q, &transfer_set(128), MAX, Mode::Learned);
    assert_eq!(overflow.refusal, Some(Refusal::Budget));
    assert_eq!(overflow.proof.gates, 0);
}

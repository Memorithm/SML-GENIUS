use sml_tutor::episodic::operations::extended::ir::characterization::{
    transfer::{Mode, Moment},
    Model, Refusal,
};

const TRAIN: &str = include_str!("../../../scripts/episodic/astra/inventory.jsonl");
const Q: &str = "How many tokens do Dana and Owen have now?";
const P:&str="Dana had 11 tokens. Owen had 7 tokens. Dana gave 4 tokens to Owen. Owen gave 4 tokens to Tess.";
fn model() -> Model {
    Model::fit(TRAIN).unwrap()
}

#[test]
fn transfer_occurrences_cancel_only_inside_the_requested_group() {
    let m = model();
    let d = m.transfers(Q, P, Mode::Both, 5000);
    assert_eq!(d.answer.as_deref(), Some("14"));
    assert_eq!(d.plan.unwrap().coefficients, [1, 1, 0, -1]);
    let c = d.certificate.unwrap();
    assert_eq!(c.cancelled, [2]);
    assert_eq!(c.support, [0, 1, 3]);
    assert_eq!(c.indispensable, c.support);
    assert_eq!(c.unobserved_accounts, 1);
    let z = d.proof.leaves.last().unwrap().number;
    assert_eq!(z[0], P.rfind('4').unwrap());
    assert_eq!(d.proof.steps.len(), 2);
    assert!(d.proof.steps.iter().all(|s| s.native_parity));
    let solo = m.transfers("How many tokens does Owen have now?", P, Mode::Both, 5000);
    assert_eq!(solo.answer.as_deref(), Some("7"));
    assert_eq!(solo.plan.unwrap().coefficients, [0, 1, 1, -1]);
}

#[test]
fn transfer_mixed_observations_keep_the_internal_movement() {
    let m = model();
    let p="Dossier 4. Élie avait 9 billes. Inès reçoit 4 billes de Élie. Inès donne 2 billes à Jo. Inès possède 6 billes maintenant.";
    for (time, mask, total) in [
        ("au départ", [0, 1, -1, 1, 1], "13"),
        ("après le transfert 1", [0, 1, -1, 1, 1], "13"),
        ("après le transfert 2", [0, 1, -1, 0, 1], "11"),
    ] {
        let q = format!("Combien de billes avaient Élie et Inès {time} ?");
        let d = m.transfers(&q, p, Mode::Both, 5000);
        assert_eq!(d.answer.as_deref(), Some(total));
        assert_eq!(d.plan.unwrap().coefficients, mask);
        assert!(d.certificate.unwrap().cancelled.is_empty());
    }
}

#[test]
fn transfer_ordinal_counts_all_moves_but_is_never_an_operand() {
    let m = model();
    let q = "How many tokens did Dana have after transfer 1?";
    let p = "Dana had 7 tokens. Uma gave 3 books to Dana. Dana gave 3 tokens to Uma.";
    let d = m.transfers(q, p, Mode::Both, 0);
    assert_eq!(d.answer.as_deref(), Some("7"));
    let plan = d.plan.unwrap();
    assert_eq!(plan.goal.moment, Moment::After(1));
    assert_eq!(plan.coefficients, [1, 0, 0]);
    assert_eq!(d.proof.gates, 0);
    assert_eq!(d.proof.leaves.len(), 1);
    for rank in ["0", "01", "3", "-1", "1.0"] {
        assert!(m
            .transfers(&q.replace('1', rank), p, Mode::Both, 5000)
            .answer
            .is_none());
    }
}

#[test]
fn transfer_locked_coordinate_is_not_a_cancellation() {
    let m = model();
    let p="Dana had 5 tokens. Owen had 0 tokens. Dana gave 5 tokens to Owen. Owen gave 5 tokens to Tess.";
    let q = "How many tokens does Dana have now?";
    let d = m.transfers(q, p, Mode::Both, 5000);
    assert_eq!(d.answer.as_deref(), Some("0"));
    let c = d.certificate.unwrap();
    assert_eq!(c.locked, [2]);
    assert_eq!(c.indispensable, [0]);
    assert!(c.cancelled.is_empty());
    for x in ["4", "6"] {
        assert_eq!(
            m.transfers(
                q,
                &p.replace("gave 5 tokens to Owen", &format!("gave {x} tokens to Owen")),
                Mode::Both,
                5000
            )
            .refusal,
            Some(Refusal::Domain)
        );
    }
}

#[test]
fn transfer_checks_the_entire_ledger_and_each_source_before_gates() {
    let m = model();
    for p in [
        P.replace("11", "1"),
        P.replace("11", "011"),
        P.replace("11", "-5"),
        P.replace("11", "2.5"),
        P.replace("11", "99999999999999999999"),
        P.replace("to Owen", "to Dana"),
        P.replace("to Tess", "to She"),
        P.replace("7 tokens", "7 cards"),
        P.replace("Dana gave", "Dana might give"),
        format!("{P} Tess had 1 tokens."),
        format!("{P} Ali had 2 cards. Ali gave 3 cards to Joe. Joe gave 3 cards to Ali."),
        format!("{P} Ali gave 3 cards to Joe. Joe now has 2 cards."),
        format!("{P} Dana now has 7 tokens."),
        P.trim_end_matches('.').into(),
    ] {
        let d = m.transfers(Q, &p, Mode::Both, 5000);
        assert!(d.refusal.is_some(), "{p}");
        assert!(d.certificate.is_none() && d.proof.leaves.is_empty() && d.answer.is_none());
    }
    assert!(m
        .transfers(&Q.replace("Owen", "Dana"), P, Mode::Both, 5000)
        .answer
        .is_none());
}

#[test]
fn transfer_mechanisms_have_separate_causal_effects() {
    let m = model();
    let q = "How many tokens did Dana and Owen have after transfer 1?";
    for mode in [Mode::Surface, Mode::Time, Mode::Group] {
        let d = m.transfers(q, P, mode, 5000);
        assert!(d.plan.is_some());
        assert_eq!(d.refusal, Some(Refusal::Conflict));
        assert!(d.certificate.is_none());
        assert_eq!(d.proof.gates, 0);
    }
    let d = m.transfers(q, P, Mode::Both, 5000);
    assert_eq!(d.answer.as_deref(), Some("18"));
    let cost = d.proof.gates;
    assert!(cost > 0);
    assert_eq!(m.transfers(q, P, Mode::Both, cost).answer, d.answer);
    let short = m.transfers(q, P, Mode::Both, cost - 1);
    assert_eq!(short.refusal, Some(Refusal::Budget));
    assert!(short.answer.is_none() && short.certificate.is_some() && short.proof.gates < cost);
}

#[test]
fn transfer_missing_and_contradictory_lessons_fail_closed() {
    let restricted = TRAIN
        .lines()
        .filter(|s| !s.contains(" gave "))
        .collect::<Vec<_>>()
        .join("\n");
    let d = Model::fit(&restricted)
        .unwrap()
        .transfers(Q, P, Mode::Both, 5000);
    assert_eq!(d.refusal, Some(Refusal::Untrained));
    let changed = TRAIN.lines().next().unwrap().replace("outflow", "inflow");
    let d = Model::fit(&format!("{TRAIN}\n{changed}\n").replace("\n\n", "\n"))
        .unwrap()
        .transfers(Q, P, Mode::Both, 5000);
    assert_eq!(d.refusal, Some(Refusal::Ambiguous));
    let reverse = TRAIN.replace("outflow", "inflow");
    let d = Model::fit(&reverse)
        .unwrap()
        .transfers(Q, P, Mode::Both, 5000);
    assert_eq!(d.refusal, Some(Refusal::Conflict));
    assert_eq!(d.proof.gates, 0);
}

#[test]
fn transfer_selection_is_independent_of_magnitudes_and_execution() {
    let m = model();
    for amount in ["0", "7", "900", "9x"] {
        let p = P.replace('4', amount);
        let plan = m.transfer_plan(Q, &p, Mode::Both).unwrap();
        assert_eq!(plan.coefficients, [1, 1, 0, -1]);
        for i in [2, 3] {
            let s = plan.rows[i].number;
            assert_eq!(&p[s.start..s.end], amount);
        }
    }
}

#[test]
fn transfer_veto_rejects_an_equal_answer_with_the_wrong_direction() {
    // Reversing the internal movement cannot change the group's answer.
    // The witness must still reject the incorrect learned edge.
    let p = "Dana had 11 tokens. Owen had 7 tokens. Dana gave 4 tokens to Owen.";
    let changed = Model::fit(&TRAIN.replace("outflow", "inflow")).unwrap();
    let good = model().transfers(Q, p, Mode::Both, 5000);
    let bad = changed.transfers(Q, p, Mode::Both, 5000);
    assert_eq!(good.answer.as_deref(), Some("18"));
    assert_eq!(
        good.plan.unwrap().coefficients,
        bad.plan.unwrap().coefficients
    );
    assert_eq!(bad.refusal, Some(Refusal::Conflict));
    assert!(bad.proof.steps.is_empty() && bad.answer.is_none());
}

//! Pre-arithmetic necessity certificates on immutable two-source documents.
use sml_tutor::episodic::operations::extended::ir::characterization::{
    bridge::{Mode, Model, Policy},
    Refusal,
};

const TRAIN: &str = include_str!("../../../scripts/episodic/astra/bridges.jsonl");
const Q: &str = "If there are 5 trunks, how many seals are there?";
const P: &str = "Each bin contains 3 seals. Every trunk holds 5 bins. There are 0 desks.";

fn unknown() -> Model {
    let labels = TRAIN
        .lines()
        .map(|line| {
            if line.contains(" carries ") {
                line.replace("\"rate\"", "\"keep\"")
            } else {
                line.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    Model::fit(&labels).unwrap()
}

#[test]
fn positive_slots_include_one_but_exclude_off_path_zero() {
    let m = Model::fit(TRAIN).unwrap();
    let d = m.audit(
        Q,
        &P.replace("3 seals", "1 seals"),
        Mode::Both,
        Policy::Isolate,
    );
    let c = d.certificate.unwrap();
    assert_eq!(c.path, [3, 1, 0]);
    assert_eq!(c.indispensable, [0, 1, 3]);
    assert_eq!(c.minimal_supports, [vec![0, 1, 3]]);
    assert_eq!(c.outside, [2]);
    assert!(c.isolated.is_empty());
}

#[test]
fn question_zero_is_a_value_support_not_a_statement_deletion() {
    let m = Model::fit(TRAIN).unwrap();
    let q = Q.replace("5 trunks", "0 trunks");
    let d = m.audit(&q, P, Mode::Both, Policy::Strict);
    let c = d.certificate.unwrap();
    assert_eq!(d.plan.needed, [0, 1, 3]);
    assert_eq!(c.indispensable, [3]);
    assert_eq!(c.minimal_supports, [vec![3]]);
    assert!(m
        .audit(
            &q,
            &P.replace("Every trunk holds 5 bins.", ""),
            Mode::Both,
            Policy::Isolate
        )
        .certificate
        .is_none());
}

#[test]
fn alternative_zero_supports_do_not_make_the_empty_set_sufficient() {
    let m = Model::fit(TRAIN).unwrap();
    let d = m.audit(
        &Q.replace("5 trunks", "0 trunks"),
        &P.replace("3 seals", "0 seals"),
        Mode::Units,
        Policy::Isolate,
    );
    let c = d.certificate.unwrap();
    assert_eq!(c.minimal_supports, [vec![0], vec![3]]);
    assert!(c.indispensable.is_empty());
    assert!(d.refusal.is_none());
}

#[test]
fn only_an_absent_secondary_vote_can_be_isolated_and_never_executed() {
    let m = unknown();
    let p = format!("{P} Each desk carries 7 lamps.");
    let strict = m.audit(Q, &p, Mode::Both, Policy::Strict);
    assert_eq!(strict.refusal, Some(Refusal::Conflict));
    let isolated = m.audit(Q, &p, Mode::Both, Policy::Isolate);
    let c = isolated.certificate.unwrap();
    assert_eq!(c.isolated, [3]);
    assert_eq!(c.outside, [2, 3]);
    assert_eq!(c.indispensable, [0, 1, 4]);
    let checked = m.solve(Q, &p, Mode::Both, 4000000);
    assert!(checked.answer.is_none() && checked.gates == 0);
    assert_eq!(checked.refusal, strict.refusal);
    let other = Q.replace("seals", "lamps");
    assert!(m
        .audit(&other, &p, Mode::Both, Policy::Isolate)
        .certificate
        .is_none());
}

#[test]
fn contradictory_votes_do_not_become_missing_evidence() {
    let p = format!("{P} Each desk carries 7 lamps.");
    for labels in [
        TRAIN
            .lines()
            .map(|s| {
                if s.contains(" carries ") {
                    s.replace("\"rate\"", "\"base\"")
                } else {
                    s.to_owned()
                }
            })
            .collect::<Vec<_>>()
            .join("\n"),
        format!(
            "{TRAIN}{}\n",
            TRAIN
                .lines()
                .nth(1)
                .unwrap()
                .replace("\"rate\"", "\"base\"")
                .replace("barges", "barons")
        ),
    ] {
        let m = Model::fit(&labels).unwrap();
        let d = m.audit(Q, &p, Mode::Both, Policy::Isolate);
        assert!(d.certificate.is_none());
        assert_eq!(d.refusal, Some(Refusal::Conflict));
    }
}

#[test]
fn isolation_still_checks_the_entire_secondary_branch() {
    let model = unknown();
    for invalid in [
        "Each desk carries 9 desks.",
        "Each desk carries 08 lamps.",
        "Each desk invents 8 lamps.",
        "Each jar carries 6 spoons.",
        "Each lamp carries 4 lamps.",
        "Each desk carries 2 lamps. There are 3 lamps.",
        "Each desk carries 3 lamps. Each lamp holds 2 desks.",
        "Each tray carries 3 spoons. Each spoon contains 2 trays.",
    ] {
        let p = format!("{P} {invalid}");
        assert!(
            model
                .audit(Q, &p, Mode::Both, Policy::Isolate)
                .certificate
                .is_none(),
            "{p}"
        );
    }
}

#[test]
fn a_local_mask_is_never_a_necessity_proof() {
    let model = Model::fit(TRAIN).unwrap();
    for mode in [Mode::All, Mode::Local] {
        for policy in [Policy::Strict, Policy::Isolate] {
            let d = model.audit(Q, P, mode, policy);
            assert!(d.certificate.is_none() && d.refusal.is_some());
        }
    }
}

#[test]
fn exhaustive_distinct_positions_have_exact_minimal_supports() {
    let model = Model::fit(TRAIN).unwrap();
    for bits in 0u8..16 {
        let digits = (0..4)
            .map(|i| if bits & (1 << i) != 0 { 0u32 } else { 2 })
            .collect::<Vec<_>>();
        let p = format!(
            "Each bin contains {} seals. Every trunk holds {} bins. There are {} desks.",
            digits[0], digits[1], digits[2]
        );
        let q = format!(
            "If there are {} trunks, how many seals are there?",
            digits[3]
        );
        let c = model
            .audit(&q, &p, Mode::Both, Policy::Strict)
            .certificate
            .unwrap();
        for mask in 0u8..16 {
            let mut observed = std::collections::BTreeSet::new();
            for replacements in 0u8..16 {
                let value = [0usize, 1, 3]
                    .iter()
                    .map(|&i| {
                        if mask & (1 << i) != 0 {
                            digits[i]
                        } else {
                            u32::from((replacements >> i) & 1)
                        }
                    })
                    .product::<u32>();
                observed.insert(value);
            }
            assert_eq!(
                observed.len() == 1,
                c.minimal_supports
                    .iter()
                    .any(|set| set.iter().all(|i| mask & (1 << i) != 0))
            );
        }
    }
}

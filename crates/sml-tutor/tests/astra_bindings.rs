use sml_tutor::episodic::operations::extended::ir::characterization::{
    comparison::binding::{Decision, Model, Route},
    Refusal,
};

const LINKS: &str = include_str!("../../../scripts/episodic/astra/comparisons.jsonl");
const ROLES: &str = include_str!("../../../scripts/episodic/astra/bindings.jsonl");
const WINDOW: &str = "How many pages does Emi print in 3 hours?";
const RATE: &str = "Emi prints 5 pages every 15 minutes.";
fn model() -> Model {
    Model::fit(LINKS, ROLES).unwrap()
}
fn read(q: &str, p: &str) -> Decision {
    model().read(q, p, Route::All, 4000000).1
}
fn answer(q: &str, p: &str, n: u64, mode: Route) -> Decision {
    let d = read(q, p);
    assert_eq!(d.answer, Some(n.to_string()), "{q} {p} {d:?}");
    assert_eq!(d.route, Some(mode));
    assert!(d.proof.program.is_some() && d.proof.gates > 0);
    assert!(d.proof.steps.iter().all(|op| op.native_parity));
    assert_eq!(
        d.proof.steps.iter().map(|op| op.gates).sum::<usize>(),
        d.proof.gates
    );
    d
}
fn reject(q: &str, p: &str) {
    let d = read(q, p);
    assert!(d.refusal.is_some() && d.answer.is_none(), "{q} {p} {d:?}");
}

#[test]
fn binding_list_keeps_order_and_member_identity() {
    let p =
        "Ben has 7 shells. Inès has 6 more shells than Ben. Cy has twice as many shells as Inès.";
    let q = "How many shells do Cy, Ben, and Inès have together?";
    let plan = answer(q, p, 46, Route::People).graph.unwrap();
    assert_eq!(plan.target.accounts, ["Cy", "Ben", "Inès"]);
    assert_eq!(plan.needed, [0, 1, 2]);
    for name in ["Cy", "Uma", "they"] {
        reject(&q.replace("Ben", name), p)
    }
    reject(&q.replace("and", "or"), p);
    reject(&q.replace("shells", "pencils"), p);
}
#[test]
fn binding_family_keeps_direction_and_identity() {
    let p = "Lou collected 9 flags and her sister collected twice as many as Lou.";
    let q = "How many more flags did her sister collect compared to Lou?";
    answer(q, p, 9, Route::People);
    reject(
        "How many more flags did Lou collect compared to her sister?",
        p,
    );
    reject(&q.replace("sister", "brother"), p);
    reject(q, &format!("{p} Ina collected 2 flags."));
    reject(
        q,
        &format!("Lou and her sister went shopping for 5 days. {p}"),
    );
}
#[test]
fn binding_pair_ratios_preserve_the_anchor_unit() {
    let p = "Ivo has 18 pairs of boots. Luz has half as many boots as Ivo.";
    let q = "How many pairs of boots do they have together?";
    answer(q, p, 27, Route::Pairs);
    reject(&q.replace("pairs of ", ""), p);
    reject(q, &p.replace("half as many boots as", "2 more boots than"));
    reject(q, &p.replace("boots as", "mittens as"));
    reject(q, &p.replace("18", "13"));
}
#[test]
fn binding_pool_checks_both_sides_and_exactness() {
    for n in [2, 11, 101] {
        let q = format!(
            "How many kites does Liv have if they have {} kites in total?",
            n * 4
        );
        let p = "Ugo has 3 times as many kites as Liv.";
        answer(&q, p, n, Route::Total);
        answer(&q.replace("Liv", "Ugo"), p, n * 3, Route::Total);
        answer(
            &q,
            "Ugo has 2 fewer kites than Liv.",
            2 * n + 1,
            Route::Total,
        );
        reject(&q.replace("Liv", "Vic"), p);
        reject(&q.replace("kites", "balls"), p);
        reject(&q, "Ugo has 3 more kites than Liv.");
    }
}
#[test]
fn binding_shares_derive_the_divisor_from_distinct_people() {
    let q = "If they divide the plums evenly, how many plums will each person get?";
    let p = "Lou has 12 plums, Pia has 8 plums, and Ava has 4 plums.";
    answer(q, p, 8, Route::Total);
    reject(q, &p.replace("Ava", "Pia"));
    reject(q, &p.replace("4 plums", "4 pears"));
    reject(q, &p.replace("12", "11"));
}
#[test]
fn binding_price_is_a_common_multiplier() {
    let q = "If they bought the vases for $6 each, how much less money did Jay pay than Don?";
    let p = "Don has 11 vases and Jay has 4 vases.";
    answer(q, p, 42, Route::Rate);
    reject(&q.replace("less", "more"), p);
    reject(&q.replace("vases", "cars"), p);
    reject(&q.replace("each", "in total"), p);
}
#[test]
fn binding_week_checks_period_and_bounds() {
    let q = "Working 4 days a week, how much is the difference between their weekly pay?";
    let p = "Leo's daily pay is $16 and Kay's daily pay is $21.";
    answer(q, p, 20, Route::Rate);
    reject(&q.replace('4', "8"), p);
    reject(q, &p.replace("daily", "monthly"));
}
#[test]
fn binding_cycles_preserve_the_clock_and_session() {
    answer(WINDOW, RATE, 60, Route::Rate);
    reject(WINDOW, &RATE.replace("15", "13"));
    reject(WINDOW, &RATE.replace("15", "0"));
    reject(&WINDOW.replace("Emi", "Bella"), RATE);
    reject(&WINDOW.replace("hours", "months"), RATE);
    let q = "How many pages does Emi print in 2 days?";
    answer(
        q,
        "Emi prints 8 pages per hour for 4 hours a day.",
        64,
        Route::Rate,
    );
    reject(q, "Emi prints 8 pages per hour for 25 hours a day.");
    answer(
        &WINDOW.replace("hours", "years"),
        "Emi prints 4 pages per month.",
        144,
        Route::Rate,
    );
    reject(
        "How many pages does Emi print in 99999999 weeks?",
        "Emi prints 99999999 pages every second.",
    );
}
#[test]
fn binding_capacity_requires_a_complete_recipe() {
    let p = "Amir buys 6 boxes containing 12 cards each. It takes 8 cards to make a set.";
    let q = "How many sets can Amir make?";
    answer(q, p, 9, Route::Rate);
    reject(q, &p.replace("8", "11"));
    reject(q, &p.replace("8 cards", "8 boxes"));
    reject(&q.replace("sets", "bags"), p);
}
#[test]
fn binding_motion_cross_checks_direction_and_units() {
    let p="Eli starts at an altitude of 90 meters. Eli descends at a rate of 8 meters per minute for 3 minutes.";
    let q = "What is Eli's altitude now?";
    answer(q, p, 66, Route::Rate);
    answer(q, &p.replace("descends", "climbs"), 114, Route::Rate);
    reject(q, &p.replace("8 meters", "8 feet"));
    reject(q, &p.replace("3 minutes", "3 hours"));
    reject(q, &p.replace("90", "5"));
}
#[test]
fn binding_unlearned_conflicting_or_false_roles_veto() {
    let wrong = r#"{"clause":"The team runs every day","role":"pool","marker":"every"}"#;
    let labels = format!("{ROLES}\n{wrong}").replace("\n\n", "\n");
    for (lessons, reason) in [
        (wrong, Refusal::Conflict),
        (&labels, Refusal::Ambiguous),
        (
            r#"{"clause":"Go per team","marker":"per","role":"period"}"#,
            Refusal::Untrained,
        ),
    ] {
        let d = Model::fit(LINKS, lessons)
            .unwrap()
            .read(WINDOW, RATE, Route::Rate, 100000)
            .1;
        assert_eq!(d.refusal, Some(reason));
        assert!(d.answer.is_none() && d.proof.program.is_none());
    }
    assert!(Model::fit(LINKS, "").is_err());
    assert!(Model::fit(
        LINKS,
        r#"{"clause":"Not present","marker":"per","role":"unit"}"#
    )
    .is_err());
}
#[test]
fn binding_limit_is_shared_and_parent_is_preserved() {
    let m = model();
    let n = read(WINDOW, RATE).proof.gates;
    for limit in [0, n - 1] {
        let d = m.read(WINDOW, RATE, Route::All, limit).1;
        assert_eq!(d.refusal, Some(Refusal::Budget));
        assert!(d.proof.gates <= limit && d.answer.is_none());
    }
    assert_eq!(
        m.read(WINDOW, RATE, Route::Rate, n).1.answer.as_deref(),
        Some("60")
    );
    for mode in [Route::Prior, Route::People, Route::Pairs, Route::Total] {
        assert!(m.read(WINDOW, RATE, mode, n).1.answer.is_none());
    }
    let q = "How many caps do they have together?";
    let p = "Mae has 6 caps. Tom has twice as many caps as Mae.";
    let (parent, extra) = m.read(q, p, Route::All, 50000);
    assert_eq!(parent.answer.as_deref(), Some("18"));
    assert!(extra.answer.is_none() && extra.proof.program.is_none());
}

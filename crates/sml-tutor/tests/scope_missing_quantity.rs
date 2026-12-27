use sml_tutor::episodic::operations::extended::ir::scoped::{Model, Refusal};

const LABELS: &str = include_str!("../../../scripts/episodic/scoped/columns.tsv");
const SPEND: &str = "How much did Ada spend on books in 2026?";
const COUNT: &str = "How many books did Ada buy in 2026?";
const HEADER: &str = "id|buyer|year|item|unit price|amount";

fn document(price: &str, amount: &str) -> String {
    format!("{HEADER}\n1|Ada|2026|books|{price} EUR|{amount} EUR")
}

#[test]
fn read_only_the_explicit_amount_even_if_a_count_could_be_inferred() {
    let m = Model::fit(LABELS).unwrap();
    for (price, amount, expected) in [
        ("5", "15", "15"),
        ("005", "00015", "15"),
        ("000", "00", "0"),
        ("7", "0", "0"),
    ] {
        let p = document(price, amount);
        let d = m.read(SPEND, &p, 0);
        assert_eq!(d.answer.as_deref(), Some(expected));
        assert_eq!(d.unit.as_deref(), Some("EUR"));
        assert!(d.checks.binding && d.checks.program && d.checks.conclusion);
        assert!(!d.checks.native && d.steps.is_empty());
        assert_eq!(d.root, Some(0));
        let trace = serde_json::to_value(&d).unwrap();
        assert_eq!(
            trace["graph"],
            serde_json::json!([{"op":{"source":{"row":0,"field":"amount"}},"dimension":"currency"}])
        );
        let missing = m.read(COUNT, &p, 10_000);
        assert_eq!(missing.refusal, Some(Refusal::Missing));
        assert!(missing.answer.is_none() && missing.graph.is_empty());
    }
}

#[test]
fn reject_impossible_purchases_and_preserve_refusal_order() {
    let m = Model::fit(LABELS).unwrap();
    let triple = |n: &str| {
        format!("id|buyer|year|item|units|unit price|amount\n1|Ada|2026|books|{n}|5 EUR|15 EUR")
    };
    for (p, reason) in [
        (document("0", "1"), Refusal::Conflict),
        (document("7", "3"), Refusal::Conflict),
        (document("5", "16"), Refusal::Conflict),
        (
            document("5", "16").replace("16 EUR", "16 GBP"),
            Refusal::Dimension,
        ),
        (
            document("5", "15").replace("5 EUR|", "5 kg|"),
            Refusal::Dimension,
        ),
        (document("5.0", "15"), Refusal::UnsupportedNumber),
        (triple("2"), Refusal::Conflict),
        (triple(""), Refusal::Missing),
    ] {
        let d = m.read(SPEND, &p, 10_000);
        assert_eq!(d.refusal, Some(reason), "{p}");
        assert!(d.answer.is_none() && d.graph.is_empty() && d.steps.is_empty());
    }
    assert_eq!(m.read(SPEND, &triple("3"), 0).answer.as_deref(), Some("15"));
}

#[test]
fn verify_each_selected_line_before_adding_explicit_amounts() {
    let m = Model::fit(LABELS).unwrap();
    let p = "référence|montant|client|année|prix unitaire|article\n1|15 CHF|Léa|2026|5 CHF|livres\n2|9 CHF|Léa|2026|3 CHF|livres\n3|8 USD|Bob|2026|0 USD|livres";
    let q = "Combien Léa a-t-elle dépensé pour les livres en 2026 ?";
    let d = m.read(q, p, 20);
    assert_eq!(d.answer.as_deref(), Some("24"));
    assert_eq!(d.unit.as_deref(), Some("CHF"));
    assert!(d.checks.native && d.checks.conclusion);
    assert_eq!(d.steps.len(), 1);
    assert_eq!(d.steps[0].truth2_gates, 20);
    assert_eq!(m.read(q, p, 19).refusal, Some(Refusal::Budget));
    let conflict = p.replace("9 CHF", "8 CHF");
    assert_eq!(m.read(q, &conflict, 0).refusal, Some(Refusal::Conflict));
    let mixed = p.replace("9 CHF", "9 EUR").replace("3 CHF", "3 EUR");
    assert_eq!(m.read(q, &mixed, 0).refusal, Some(Refusal::Dimension));
}

#[test]
fn exact_remainder_for_wide_and_small_inputs() {
    let m = Model::fit(LABELS).unwrap();
    // Both 10^154 and its near neighbours fit in 512 bits.
    let total = format!("1{}", "0".repeat(154));
    let rate = format!("5{}", "0".repeat(153));
    for price in [&total, &rate] {
        let d = m.read(SPEND, &document(price, &total), 0);
        assert_eq!(d.answer.as_ref(), Some(&total));
    }
    let smaller = "9".repeat(154);
    assert_eq!(
        m.read(SPEND, &document(&smaller, &total), 0).refusal,
        Some(Refusal::Conflict)
    );
    let overflow = "9".repeat(155);
    assert_eq!(
        m.read(SPEND, &document(&overflow, &total), 0).refusal,
        Some(Refusal::UnsupportedNumber)
    );
    for price in 0u32..=24 {
        for amount in 0u32..=105 {
            let p = document(&price.to_string(), &amount.to_string());
            let d = m.read(SPEND, &p, 0);
            if amount.is_multiple_of(price) {
                assert_eq!(d.answer, Some(amount.to_string()), "{p}");
            } else {
                assert_eq!(d.refusal, Some(Refusal::Conflict), "{p}");
            }
        }
    }
}

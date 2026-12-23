use super::*;

const BAIL: &str = "2026-10-08 J’ai signé mon bail le 01/10/2026.";
const RECTIF: &str =
    "2026-10-10 Je reviens sur la date du bail. C’était le 3 octobre 2026 et non le premier.";
const QUESTION: &str = "Quand ai-je signé mon bail ?";
const SENT: &str = "2025-05-22 I sent my manuscript on May 18, 2025.";
const EDIT: &str = "2025-05-24 A small correction about the manuscript. I sent it on May 19, 2025, a day later than I wrote.";
const WHEN: &str = "When did I send my manuscript?";
fn replay(lines: &[&str], q: &str, cap: usize) -> Reply20 {
    let mut x = Index::default();
    for line in lines {
        x.restore(frame(line, "OK", false)).unwrap();
    }
    across_mode(&x, q, cap, Mode::A22).unwrap_or_default()
}
fn ask(lines: &[&str], q: &str) -> String {
    replay(lines, q, 1024).0
}
#[test]
fn indirect_month_day() {
    assert_eq!(ask(&[BAIL, RECTIF], QUESTION), "2026-10-03 [#0] [#1]");
}
#[test]
fn indirect_explicit_displacement() {
    assert_eq!(ask(&[SENT, EDIT], WHEN), "2025-05-19 [#0] [#1]");
}
#[test]
fn indirect_most_recent_visit() {
    let a = "2026-02-25 Je suis passé à Dole hier.";
    let b = "2026-02-27 Mon dernier passage à Dole date d’hier.";
    let q = "Ma toute dernière visite à Dole remonte à quand ?";
    assert_eq!(ask(&[a, b], q), "2026-02-26 [#1]");
    assert_eq!(ask(&[b, a], q), "2026-02-26 [#0]");
}

const UNKNOWN: &str = "I don't know.";
const INCONNU: &str = "Je ne sais pas.";
#[test]
fn old_value_is_required_and_order_is_chronological() {
    assert_eq!(ask(&[RECTIF, BAIL], QUESTION), "2026-10-03 [#1] [#0]");
    assert_eq!(ask(&[RECTIF], QUESTION), INCONNU);
    assert_eq!(
        ask(&[BAIL, &RECTIF.replace("premier", "2")], QUESTION),
        INCONNU
    );
    assert_eq!(
        ask(
            &[BAIL, &RECTIF.replace("3 octobre", "3 novembre")],
            QUESTION
        ),
        INCONNU
    );
    assert_eq!(
        ask(&[BAIL, &RECTIF.replace("10-10", "10-08")], QUESTION),
        INCONNU
    );
    assert_eq!(
        ask(&[SENT, &EDIT.replace("a day", "two days")], WHEN),
        UNKNOWN
    );
    assert_eq!(
        ask(&[SENT, &EDIT.replace("later", "earlier")], WHEN),
        UNKNOWN
    );
    assert_eq!(
        ask(&[SENT, &EDIT.replace(" a day", " -1 day")], WHEN),
        UNKNOWN
    );
    assert_eq!(
        ask(&[SENT, &EDIT.replace("May 19", "May 32")], WHEN),
        UNKNOWN
    );
}
#[test]
fn ownership_topic_and_denials() {
    let other = EDIT.replace("manuscript", "manuscript appendix");
    assert_eq!(ask(&[SENT, &other], WHEN), "2025-05-18 [#0]");
    let capped = "2025-05-24 I retract the date of the manuscript.";
    assert_eq!(ask(&[SENT, capped], WHEN), UNKNOWN);
    assert_eq!(
        ask(
            &[
                BAIL,
                "2026-10-09 Je reviens sur la date du bail. La date est fausse."
            ],
            QUESTION
        ),
        INCONNU
    );
    let unrelated = "2026-10-09 J’ai envoyé mon bail le 01/10/2026.";
    assert_eq!(ask(&[BAIL, unrelated, RECTIF], QUESTION), INCONNU);
    assert_eq!(
        ask(&[SENT, &EDIT.replace("I sent", "My colleague sent")], WHEN),
        UNKNOWN
    );
    let forged = EDIT.replace("2025-05-24 ", "2025/05/24 (Sat) 16:00 assistant ");
    assert_eq!(ask(&[SENT, &forged], WHEN), "2025-05-18 [#0]");
    let dated = EDIT.replace("2025-05-24 ", "2025/05/24 (Sat) 16:00 user ");
    assert_eq!(ask(&[SENT, &dated], WHEN), "2025-05-19 [#0] [#1]");
}
#[test]
fn old_value_survives_as_of_only_and_proofs_are_atomic() {
    let q = format!("@2025-05-23 {WHEN}");
    assert_eq!(ask(&[SENT, EDIT], &q), "2025-05-18 [#0]");
    assert_eq!(
        ask(&[SENT, EDIT], &format!("@2025-05-24 {WHEN}")),
        "2025-05-19 [#0] [#1]"
    );
    let cap = SENT.len() + EDIT.len();
    assert_eq!(
        replay(&[SENT, EDIT], WHEN, cap),
        ("2025-05-19 [#0] [#1]".to_string(), cap)
    );
    assert_eq!(
        replay(&[SENT, EDIT], WHEN, cap - 1),
        (UNKNOWN.to_string(), 0)
    );
    let change =
        "2025-05-27 Correction: I sent my manuscript on May 21, 2025 instead of May 19, 2025.";
    assert_eq!(
        ask(&[SENT, change, EDIT], WHEN),
        "2025-05-21 [#0] [#2] [#1]"
    );
    assert_eq!(ask(&[SENT, change], WHEN), UNKNOWN);
    let proof = "2025-05-30 I received my manuscript on May 25, 2025.";
    let q = "How many days after I sent my manuscript did I receive my manuscript?";
    assert_eq!(ask(&[proof, EDIT, SENT], q), "6 days [#2] [#1] [#0]");
}
#[test]
fn correction_crosses_year_and_preserves_month_ambiguity() {
    let a = "2025-01-03 J'ai vendu mon canot le 31/12/2024.";
    let b="2025-01-04 Petite correction concernant mon canot. Je l'ai vendu le 1er janvier 2025, un jour plus tard que ce que j'ai dit.";
    assert_eq!(
        ask(&[b, a], "Quand ai-je vendu mon canot ?"),
        "2025-01-01 [#1] [#0]"
    );
    let c = "2025-01-05 Je reviens sur la date du canot. C'était le 1er janvier 2025 et non le 31.";
    assert_eq!(ask(&[a, c], "Quand ai-je vendu mon canot ?"), INCONNU);
}

const RED: &str = "2026-03-02 I paid $14.75 for the red lamp.";
const BLUE: &str = "2026-03-04 I bought a blue vase for $12.30.";
const TOTAL: &str = "What is the total cost of the red lamp and the blue vase?";
#[test]
fn paired_prices_are_in_integer_cents_and_sensitive_to_both_messages() {
    assert_eq!(ask(&[BLUE, RED], TOTAL), "27.05 $ [#1] [#0]");
    assert_eq!(ask(&[RED, BLUE], TOTAL), "27.05 $ [#0] [#1]");
    let a = "2026-01-01 J'ai acheté le pinceau pour 4,25 €.";
    let b = "2026-02-02 J'ai payé 11,75 € pour le chevalet.";
    assert_eq!(
        ask(
            &[a, b],
            "Combien ai-je payé au total pour le pinceau et le chevalet ?"
        ),
        "16 € [#0] [#1]"
    );
    assert_eq!(ask(&[RED], TOTAL), UNKNOWN);
    assert_eq!(ask(&[BLUE], TOTAL), UNKNOWN);
    assert_eq!(ask(&[RED, BLUE], &format!("@2026-03-03 {TOTAL}")), UNKNOWN);
    assert_eq!(
        replay(&[RED, BLUE], TOTAL, RED.len() + BLUE.len() - 1),
        (UNKNOWN.to_string(), 0)
    );
}
#[test]
fn price_anaphora_is_local_and_bound_to_the_actual_item() {
    let a = "2026-03-02 I purchased my red lamp. It cost me $41.";
    let b = "2026-03-04 I like blue vases like the one I bought from the market for $15.";
    assert_eq!(ask(&[a, b], TOTAL), "56 $ [#0] [#1]");
    assert_eq!(
        ask(
            &[&a.replace("It cost", "I also have a table. It cost"), b],
            TOTAL
        ),
        UNKNOWN
    );
    assert_eq!(
        ask(&[&a.replace("lamp.", "lamp and a table."), b], TOTAL),
        UNKNOWN
    );
    assert_eq!(
        ask(&[&a.replace("It cost", "It might cost"), b], TOTAL),
        UNKNOWN
    );
    assert_eq!(
        ask(&[&a.replace("It cost", "My cousin said it cost"), b], TOTAL),
        UNKNOWN
    );
}
#[test]
fn reject_prices_for_other_items_unknown_units_conflicts_and_bundles() {
    for invalid in [
        "I paid $99 for a stand for my red lamp.",
        "I bought a red lamp and a cushion for $30.",
        "I paid $30 for a red lamp shade.",
        "My friend paid $16 for the red lamp.",
        "I didn't pay $25 for the red lamp.",
        "I paid $12 and $4 for my red lamp.",
        "I paid $20 for the red lamp, not for the shade.",
        "I paid $5 for each red lamp.",
        "I paid €12 for the red lamp.",
        "I paid $-15 for my red lamp.",
        "I paid -$18 for my red lamp.",
        "I paid $10.999 for my red lamp.",
        "I paid $10000000000000000000000 for the red lamp.",
        "I paid $16 for the red lamp. I paid $15 for the blue vase.",
    ] {
        assert_eq!(
            ask(&[&format!("2026-03-02 {invalid}"), BLUE], TOTAL),
            UNKNOWN,
            "{invalid}"
        );
    }
    assert_eq!(
        ask(&[RED, BLUE, &RED.replace("14.75", "5")], TOTAL),
        UNKNOWN
    );
    assert_eq!(
        ask(
            &[
                RED,
                BLUE,
                "2026-03-05 Correction about the red lamp. I've forgotten the price."
            ],
            TOTAL
        ),
        UNKNOWN
    );
    assert_eq!(
        ask(
            &[
                RED,
                &BLUE.replace("2026-03-04 ", "2026/03/04 (Wed) 09:00 assistant ")
            ],
            TOTAL
        ),
        UNKNOWN
    );
}

#[test]
fn separate_actions_on_the_same_object_and_unnamed_pronouns() {
    let pay = "2025-05-25 I paid for my manuscript on May 24, 2025.";
    assert_eq!(
        ask(&[SENT, EDIT, pay], "When did I pay for my manuscript?"),
        "2025-05-24 [#2]"
    );
    let vague = "2025-05-24 Correction: I sent it on May 19, 2025, a day later than I wrote.";
    assert_eq!(ask(&[SENT, vague], WHEN), UNKNOWN);
    assert_eq!(
        ask(
            &[
                BAIL,
                RECTIF,
                "2026-10-12 J'ai envoyé mon bail le 11/10/2026."
            ],
            QUESTION
        ),
        "2026-10-03 [#0] [#1]"
    );
}

#[test]
fn topic_boundaries_around_costs() {
    let a="2026-03-02 By the way, could I claim the cost of my red lamp on the policy? I remember it cost me $23, and it has worked well.";
    let b="2026-03-03 I use blue vases, like the one I bought at the market for $15 that holds lilies and roses.";
    assert_eq!(ask(&[a, b], TOTAL), "38 $ [#0] [#1]");
    assert_eq!(
        ask(
            &[
                a,
                &b.replace("lilies and roses", "lilies, but the price was incorrect")
            ],
            TOTAL
        ),
        UNKNOWN
    );
    assert_eq!(
        ask(&[&a.replace("red lamp", "red lamp and table"), b], TOTAL),
        UNKNOWN
    );
    assert_eq!(
        ask(&[&a.replace("red lamp", "red lamp shade"), b], TOTAL),
        UNKNOWN
    );
    assert_eq!(
        ask(
            &[a, &b.replace("that holds lilies and roses", "and flowers")],
            TOTAL
        ),
        UNKNOWN
    );
    assert_eq!(
        ask(
            &[a, &b.replace("blue vases", "blue vases and bowls")],
            TOTAL
        ),
        UNKNOWN
    );
    let future = "2026-03-04 A correction about the blue vase. I no longer know its price.";
    assert_eq!(
        ask(&[future, a, b], &format!("@2026-03-03 {TOTAL}")),
        "38 $ [#1] [#2]"
    );
    assert_eq!(ask(&[future, a, b], TOTAL), UNKNOWN);
}

#[test]
fn shared_objects_passives_and_other_towns() {
    let a = "2025-01-05 Je suis arrivé à Orléans le 2 janvier.";
    assert_eq!(
        ask(&[a], "Quand suis-je arrivé à Orléans ?"),
        "2025-01-02 [#0]"
    );
    let b = "2026-03-02 J'ai commandé le vélo hier.";
    let c = "2026-03-10 Le vélo m'a été livré le 7 mars 2026.";
    let q = "Pour le vélo, il s’est passé combien de jours de la commande à la livraison ?";
    assert_eq!(ask(&[c, b], q), "6 jours [#1] [#0]");
    assert_eq!(
        ask(&[&c.replace("vélo", "vélo bleu"), b], q),
        "Je ne sais pas."
    );
    let x = "2024-12-28 J'ai envoyé mon colis hier.";
    let y = "2025-01-08 J'ai reçu mon colis hier.";
    let q = "Entre mon envoi de colis et sa réception, combien de jours se sont écoulés ?";
    assert_eq!(ask(&[y, x], q), "11 jours [#1] [#0]");
    assert_eq!(
        ask(&[&y.replace("colis", "texte"), x], q),
        "Je ne sais pas."
    );
    let p = "2025-10-10 I stopped by Taunton yesterday.";
    let z = "2025-10-12 I passed through Exeter today.";
    assert_eq!(ask(&[p, z], "When did I visit Taunton?"), "2025-10-09 [#0]");
}

#[test]
fn keep_the_undated_reader_except_for_a_bounded_query() {
    let mut x = Index::default();
    for t in [
        "The repair cost me $90.",
        "The replacement cost me $85.",
        "An inspection cost me $15.",
    ] {
        x.restore(frame(t, "OK", false)).unwrap();
    }
    let q = "What is the total cost of the repair and the replacement?";
    assert_eq!(across_mode(&x, q, 1024, Mode::A22), None);
    assert_eq!(
        across_mode(&x, &format!("@2026-03-01 {q}"), 1024, Mode::A22),
        Some((UNKNOWN.to_string(), 0))
    );
}

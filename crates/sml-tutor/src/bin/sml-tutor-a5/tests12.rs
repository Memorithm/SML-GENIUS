use super::*;
fn index(lines: &[&str]) -> Index {
    let mut x = Index::default();
    for s in lines {
        x.restore(frame(s, "OK", false)).unwrap()
    }
    x
}
fn reply(lines: &[&str], q: &str, cap: usize) -> (String, usize) {
    let x = index(lines);
    let ids = x.docs.keys().copied().collect::<Vec<_>>();
    reason::run(&x, None, q, &ids, cap, language(q))
        .unwrap_or_else(|| (missing_text(language(q)).to_owned(), 0))
}
#[test]
fn same_facts_different_priorities() {
    let texts = [
        "Mon budget est de 1200 €.",
        "Le délai maximal est de 8 jours.",
        "Atlas coûte 940 €.",
        "Atlas prend 7 jours.",
        "Boréal coûte 1150 €.",
        "Boréal prend 5 jours.",
    ];
    let quick = "Compare Atlas et Boréal et choisis le plus rapide.";
    let (a, n) = reply(&texts, quick, 1024);
    assert!(a.contains("je retiens Boréal") && a.contains("50 €") && a.contains("3 jours"));
    assert_eq!(a.split_once(" [").unwrap().1.len() - 1, n);
    assert_eq!(reply(&texts, quick, n - 1).0, UNKNOWN);
    assert_eq!(reply(&texts, quick, n).0, a);
    assert!(reply(
        &texts,
        "Si mon budget passe à 1000 €, compare Atlas et Boréal.",
        1024
    )
    .0
    .contains("je retiens Atlas"));
    assert!(reply(&texts, "Compare Atlas et Boréal.", 1024)
        .0
        .contains("Aucun choix unique"));
    assert_eq!(
        reply(&texts, "Compare Atlas, Cargo et Boréal.", 1024).0,
        UNKNOWN
    );
    assert_eq!(reply(&texts[..5], quick, 1024).0, UNKNOWN);
    assert_eq!(reply(&texts, quick, 1024).0, a);
}
#[test]
fn compare_requires_units_and_consistency() {
    let mut facts = vec![
        "budget = 100 USD",
        "deadline = 4 days",
        "cost north = 50 USD",
        "duration north = 3 days",
        "cost south = 60 USD",
        "duration south = 2 days",
    ];
    let q = "Compare north and south and choose the cheapest.";
    assert!(reply(&facts, q, 512).0.contains("I recommend north"));
    facts.push("The budget is 120 USD.");
    assert_eq!(reply(&facts, q, 512).0, "I don't know.");
    facts.pop();
    facts[4] = "cost south = 60 EUR";
    assert_eq!(reply(&facts, q, 512).0, "I don't know.");
    facts[4] = "cost south = 55 USD";
    facts[3] = "duration north = 2 hours";
    assert_eq!(reply(&facts, q, 512).0, "I don't know.");
}
#[test]
fn mixed_rules_do_not_self_justify() {
    let q = "Can we infer that the lamp is lit?";
    let mut facts = vec![
        "If the switch is closed and the battery is charged then the circuit is live.",
        "If the circuit is live then the lamp is lit.",
        "The switch is closed.",
    ];
    assert_eq!(reply(&facts, q, 1024).0, "I don't know.");
    facts.push("The battery is charged.");
    let a = reply(&facts, q, 1024).0;
    assert!(
        a.contains("the lamp is lit")
            && a.contains("#2")
            && a.contains("#3")
            && a.contains("#1")
            && a.contains("#0")
    );
    facts.push("The battery is not charged.");
    assert_eq!(reply(&facts, q, 1024).0, "I don't know.");
}
#[test]
fn no_circular_or_competing_explanation() {
    let mut notes = vec![
        "Le départ est retardé car la route est fermée.",
        "La route est fermée car le pont est instable.",
    ];
    let q = "Pourquoi le départ est-il retardé ?";
    let a = reply(&notes, q, 1024).0;
    assert!(a.starts_with("Le pont est instable.") && a.contains("#0") && a.contains("#1"));
    notes.push("Le pont est instable car le départ est retardé.");
    assert_eq!(reply(&notes, q, 1024).0, UNKNOWN);
    notes[2] = "La route est fermée car la tempête approche.";
    assert_eq!(reply(&notes, q, 1024).0, UNKNOWN);
}
#[test]
fn timeline_respects_cutoff_and_zero() {
    let notes = [
        "2024-02-28 ventes = 0",
        "2024-02-29 ventes = 40",
        "2024-03-01 ventes = 10",
        "2024-03-02 ventes = 700",
    ];
    let a = reply(&notes, "Résume la tendance des ventes au 2024-03-01.", 1024).0;
    assert!(
        a.contains("2 jours")
            && a.contains("+10")
            && a.contains("inversée")
            && !a.contains('%')
            && !a.contains("700")
    );
    assert_eq!(
        reply(&notes, "Résume la tendance des ventes au 2023-02-29.", 1024).0,
        UNKNOWN
    );
}
#[test]
fn elapsed_dates_are_not_message_dates() {
    let q = "How many days elapsed between my train arrival and my hotel booking?";
    let mut notes = [
        "2024/03/01 (Fri) 11:30 user My train arrived yesterday.",
        "2024/03/07 (Thu) 20:30 user My hotel booking was made two days ago.",
    ];
    assert!(reply(&notes, q, 1024).0.starts_with("5 days"));
    notes[1] = "2024/03/07 (Thu) 20:30 user My hotel booking was made.";
    assert_eq!(reply(&notes, q, 1024).0, "I don't know.");
    notes[1] = "2024/03/07 (Thu) 20:30 assistant My hotel booking was made two days ago.";
    assert_eq!(reply(&notes, q, 1024).0, "I don't know.");
}
#[test]
fn french_event_paraphrase_and_duplicate() {
    let q = "Combien de jours entre la réception du colis et l’installation du module ?";
    let mut notes = vec![
        "Le 2024-02-28 j’ai reçu le colis.",
        "Le 2024-03-02 j’ai installé le module.",
    ];
    assert!(reply(&notes, q, 1024).0.contains("3 jours"));
    notes.push("Le 2024-03-01 j’ai reçu le colis.");
    assert_eq!(reply(&notes, q, 1024).0, UNKNOWN);
}
#[test]
fn distinguish_day_frequency_number_and_quantity() {
    assert!(!compatible(
        "How often do I swim?",
        "I swim on Fridays.",
        "Fridays"
    ));
    assert!(!compatible(
        "How many cats do I have?",
        "I have 3 dogs and some cats.",
        "3"
    ));
    assert!(!compatible(
        "What replaced my 2012 car?",
        "My 2014 car was replaced by a truck.",
        "truck"
    ));
    assert!(compatible(
        "How many cats do I have?",
        "I have 3 cats.",
        "3"
    ));
}
#[test]
fn brief_quotes_distinct_user_lines_only() {
    let lines = [
        "Projet Mistral avance sur le solaire.",
        "Projet Mistral avance sur le solaire.",
        "2024/02/18 (Sun) 12:00 assistant Projet Mistral a disparu.",
        "Projet Mistral travaille à Marseille.",
    ];
    let (a, n) = reply(&lines, "Résume le projet Mistral.", 256);
    assert!(
        n <= 256
            && a.contains("2 observations")
            && !a.contains("disparu")
            && a.matches("solaire").count() == 1
    );
}
#[test]
fn selector_rejects_bad_data() {
    assert!(Selector::decode(b"SML12S01").is_none());
    let mut bytes = [0u8; 216];
    bytes[..8].copy_from_slice(b"SML12S01");
    bytes[8..16].copy_from_slice(&f64::NAN.to_le_bytes());
    assert!(Selector::decode(&bytes).is_none());
    assert!(load(Path::new("not-a-real-selector.bin")).is_err());
}
#[test]
fn independent_retrieval_per_clause() {
    let g = Generator {
        decoder: None,
        pointer: Pointer {
            weights: vec![0.; 3 * 262144],
        },
        selector: None,
        limit: 1024,
    };
    let x = index(&["train = 32 €", "taxi = 4 €", "room = 90 €"]);
    let mut calls = vec![];
    let result = g
        .dialogue(
            &x,
            None,
            "Quel est le total du train et du taxi ? What is the difference between room and taxi?",
            |s| {
                calls.push(s.to_string());
                Ok(vec![])
            },
        )
        .unwrap();
    assert_eq!(calls.len(), 2);
    assert!(result.contains("36 €") && result.contains("86 €"));
}
#[test]
fn aggregate_separate_durations() {
    let q = "Quelle est la durée totale pour la marche et le vélo ?";
    let lines = ["La marche a duré 50 minutes.", "Le vélo a duré 1,5 heure."];
    let a = reply(&lines, q, 512).0;
    assert!(a.contains("2 h 20 min") && a.contains("#0") && a.contains("#1"));
    let q2 = "What is my total time for yoga and cycling?";
    let lines = ["I did yoga for 1 hour.", "I spent 80 minutes cycling."];
    assert!(reply(&lines, q2, 512).0.contains("2 h 20 min"));
    assert_eq!(
        reply(&["I did yoga and cycling for 1 hour."], q2, 512).0,
        "I don't know."
    );
}
#[test]
fn distant_constraints_can_be_absent_from_the_question_and_initial_ranking() {
    let mut x = index(&[
        "My budget is 900 USD.",
        "The deadline is 4 days.",
        "Oslo costs 780 USD.",
        "Riga takes 2 days.",
        "Riga costs 890 USD.",
        "Oslo takes 4 days.",
    ]);
    for i in 0..180 {
        x.restore(frame(&format!("Stored record {i}."), "OK", false))
            .unwrap();
    }
    let ask = |x: &Index, q: &str| reason::run(x, None, q, &[], 1024, false).unwrap().0;
    let q = "Compare Oslo and Riga and choose the fastest?";
    assert!(ask(&x, q).contains("I recommend Riga"));
    assert!(ask(
        &x,
        "If my budget is 800 USD, compare Oslo and Riga and choose the fastest?"
    )
    .contains("I recommend Oslo"));
    assert!(ask(&x, q).contains("900 $"));
    x.restore(frame("My budget is 790 USD.", "OK", false))
        .unwrap();
    assert_eq!(ask(&x, q), "I don't know.");
}
#[test]
fn excessive_constraint_candidates_do_not_silently_hide_conflicts() {
    let mut x = index(&[
        "Mon budget est de 500 €.",
        "Le délai maximal est de 4 jours.",
        "Est coûte 600 €.",
        "Ouest coûte 800 €.",
        "Est prend 3 jours.",
        "Ouest prend 2 jours.",
    ]);
    for i in 0..513 {
        x.restore(frame(&format!("Note sur le budget {i}."), "OK", false))
            .unwrap();
    }
    x.restore(frame("Mon budget est de 900 €.", "OK", false))
        .unwrap();
    let q = "Compare Est et Ouest et choisis le plus rapide ?";
    assert_eq!(
        reason::run(&x, None, q, &[], 1024, true).unwrap().0,
        UNKNOWN
    );
}

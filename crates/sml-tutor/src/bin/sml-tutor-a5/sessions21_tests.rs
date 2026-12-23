use super::*;
const A: &str = "2026-03-03 I bought my violin on 2026-03-01.";
const B: &str = "2026-03-20 I sold my violin on March 16th, 2026.";
const C: &str = "2026-03-08 Correction: I purchased my violin on 2026-03-02 instead of 2026-03-01.";
const Q: &str =
    "How many days passed between the day I purchased my violin and the day I sold my violin?";
const NO: &str = "I don't know.";

fn index(lines: &[&str]) -> Index {
    let mut x = Index::default();
    for t in lines {
        x.restore(frame(t, "OK", false)).unwrap();
    }
    x
}
fn ask(lines: &[&str], q: &str) -> String {
    across(&index(lines), q, 1024, true)
        .map(|p| p.0)
        .unwrap_or_default()
}
#[test]
fn association_follows_event_not_input_order() {
    assert_eq!(ask(&[B, A], Q), "15 days [#1] [#0]");
    assert_eq!(ask(&[A, B], Q), "15 days [#0] [#1]");
    assert_eq!(ask(&[B], Q), NO);
    assert_eq!(ask(&[A], Q), NO);
}
#[test]
fn each_revision_requires_its_predecessor_and_the_full_budget() {
    let x = index(&[C, B, A]);
    let bytes = A.len() + B.len() + C.len();
    assert_eq!(
        across(&x, Q, bytes, true),
        Some(("14 days [#2] [#0] [#1]".to_owned(), bytes))
    );
    for (cap, revision) in [(bytes - 1, true), (1024, false)] {
        assert_eq!(across(&x, Q, cap, revision), Some((NO.to_owned(), 0)));
    }
    assert_eq!(ask(&[C, B], Q), NO);
    assert_eq!(ask(&[&C.replace("03-01", "02-28"), B, A], Q), NO);
    assert_eq!(ask(&[&C.replace("03-08", "03-03"), B, A], Q), NO);
    assert_eq!(ask(&[C, B, A, &A.replace("03-03", "03-11")], Q), NO);
}
#[test]
fn chained_correction_and_retired_value() {
    let d = "2026-03-10 Correction: I bought my violin on 2026-03-03 instead of 2026-03-02.";
    assert_eq!(ask(&[A, B, d, C], Q), "13 days [#0] [#3] [#2] [#1]");
    assert_eq!(
        ask(&[A, B, &d.replace("on 2026-03-03", "on 2026-03-01"), C], Q),
        NO
    );
}
#[test]
fn repeated_mentions_do_not_vote() {
    assert_eq!(ask(&[A, B, A], Q), "15 days [#0] [#1]");
    assert_eq!(ask(&[A, B, A, &A.replace("03-01", "03-02")], Q), NO);
}
#[test]
fn no_borrowed_or_unasserted_dates() {
    for other in [
        "I bought my violin.",
        "I bought my violin on 2026-02-29.",
        "I bought my violin next week.",
        "I might have bought my violin yesterday.",
        "My sister bought my violin yesterday.",
        "I bought my violin and sold the lamp yesterday.",
        "I bought my violin yesterday on March 1st.",
        "I bought my violin on 2026-03-07.",
        "I did not buy my violin yesterday.",
        "I bought my violin yesterday?",
        "I bought my violin. I walked home yesterday.",
    ] {
        assert_eq!(ask(&[B, &format!("2026-03-03 {other}")], Q), NO, "{other}");
    }
}
#[test]
fn roles_and_separate_evidence() {
    let t = "2026/03/03 (Tue) 09:00 assistant I bought my violin yesterday.";
    assert_eq!(ask(&[t, B], Q), NO);
    assert_eq!(ask(&[t, B, A], Q), "15 days [#2] [#1]");
    assert_eq!(
        ask(
            &["2026-03-20 I bought my violin on 2026-03-01. I sold my violin on March 16, 2026."],
            Q
        ),
        NO
    );
}
#[test]
fn chronological_direction_and_whole_units() {
    let notes = [A, B, C];
    assert_eq!(
        ask(
            &notes,
            "How many weeks after I bought my violin did I sell my violin?"
        ),
        "2 weeks [#0] [#2] [#1]"
    );
    assert_eq!(
        ask(
            &notes,
            "How many days before I bought my violin did I sell my violin?"
        ),
        NO
    );
    assert_eq!(
        ask(
            &[A, B],
            "How many weeks after I bought my violin did I sell my violin?"
        ),
        NO
    );
}
#[test]
fn clock_never_guessed_or_leaked() {
    let q = "How many days ago did I purchase my violin?";
    assert_eq!(ask(&[A, B], q), NO);
    assert_eq!(ask(&[A, B, C], &format!("@2026-03-05 {q}")), "4 days [#0]");
    assert_eq!(
        ask(&[A, B, C], &format!("@2026-03-09 {q}")),
        "7 days [#0] [#2]"
    );
    assert_eq!(ask(&[A], &format!("@2026-03-02 {q}")), NO);
    let mut x = index(&[A, B, C]);
    x.question_day = Some("2026-03-09".into());
    assert_eq!(across(&x, q, 1024, true).unwrap().0, "7 days [#0] [#2]");
}
#[test]
fn choice_requires_unequal_dates() {
    let b = "2026-03-20 I purchased my flute on March 16th, 2026.";
    let q = "Which instrument did I buy first, the violin or the flute?";
    assert_eq!(ask(&[b, A], q), "the violin [#1] [#0]");
    assert_eq!(
        ask(&[b, A], &q.replace("first", "last")),
        "the flute [#1] [#0]"
    );
    assert_eq!(ask(&[&b.replace("16th", "1st"), A], q), NO);
}
#[test]
fn leap_days_and_french_relative_phrasing() {
    assert_eq!(
        ask(
            &["2024-03-01 Je suis passé à Grenoble hier."],
            "À quelle date suis-je passé à Grenoble ?"
        ),
        "2024-02-29 [#0]"
    );
    let data = [
        "2025-10-06 J’ai visité Dinan hier.",
        "2025-10-13 J’ai visité Dinan hier.",
    ];
    assert_eq!(
        ask(&data, "Ma toute dernière visite à Dinan remonte à quand ?"),
        "2025-10-12 [#1]"
    );
    assert_eq!(ask(&data, "Quand ai-je visité Dinan ?"), "Je ne sais pas.");
    let t = [
        "2025-07-12 J'ai ouvert le stand le 10/07/2025.",
        "2025-07-15 J'ai fermé le stand le 13/07/2025.",
    ];
    assert_eq!(
        ask(
            &t,
            "Combien de jours séparent l’ouverture et la fermeture du stand ?"
        ),
        "3 jours [#0] [#1]"
    );
}
#[test]
fn relative_anchors_and_repeated_visits() {
    let v = [
        "2024-06-19 I visited Dublin two weeks ago.",
        "2024-06-25 I visited Dublin yesterday.",
    ];
    assert_eq!(
        ask(&v, "When did I visit Dublin for the first time?"),
        "2024-06-05 [#0]"
    );
    assert_eq!(ask(&v, "When did I last visit Dublin?"), "2024-06-24 [#1]");
    for (rel, want) in [
        ("last Monday", "2024-06-17"),
        ("the day before yesterday", "2024-06-17"),
        ("on December 23rd", "2023-12-23"),
    ] {
        assert_eq!(
            ask(
                &[&v[0].replace("two weeks ago", rel)],
                "When did I visit Dublin?"
            ),
            format!("{want} [#0]"),
            "{rel}"
        );
    }
}
#[test]
fn sentence_revision_must_identify_the_old_place() {
    let a = "2026-03-01 Since 2026-03-01, my warehouse is in York.";
    let b="2026-03-09 My earlier note was wrong. My warehouse was actually in Dover from March 1, 2026, rather than York.";
    let q = "Where was my warehouse on 2026-03-04?";
    assert_eq!(ask(&[a, b], q), "Dover [#0] [#1]");
    assert_eq!(ask(&[a, &b.replace("York", "Leeds")], q), NO);
    assert_eq!(
        ask(
            &[a, b],
            "Where was my warehouse on 2026-03-04 as known on 2026-03-06?"
        ),
        "York [#0]"
    );
}
#[test]
fn location_with_inversion() {
    let notes=["2025-04-09 Depuis le 01/04/2025, mon voilier est à Lorient.","2025-04-10 Je rectifie mon message du 9 avril. C’est à Vannes que mon voilier est amarré depuis le 1er avril 2025, pas à Lorient."];
    assert_eq!(
        ask(&notes, "Où était mon voilier le 05/04/2025 ?"),
        "Vannes [#0] [#1]"
    );
}

#[test]
fn ambiguous_subjects_and_dates_do_not_link() {
    assert_eq!(
        ask(
            &["2026-03-03 My colleague bought my violin yesterday.", B],
            Q
        ),
        NO
    );
    assert_eq!(
        ask(
            &[A, B],
            "@2026-02-29 How many days ago did I purchase my violin?"
        ),
        NO
    );
    let mut x = index(&[A, B]);
    x.question_day = Some("2026-03-04".into());
    assert_eq!(
        across(
            &x,
            "@2026-03-09 How many days ago did I purchase my violin?",
            1024,
            true
        )
        .unwrap()
        .0,
        NO
    );
}
#[test]
fn qualifiers_in_rectification_are_significant() {
    let a = "2025-04-09 Depuis le 01/04/2025, mon voilier est à Lorient.";
    let b="2025-04-10 Je rectifie mon message. C’est à Vannes que mon voilier est peut-être amarré depuis le 1er avril 2025, pas à Lorient.";
    assert_eq!(
        ask(&[a, b], "Où était mon voilier le 05/04/2025 ?"),
        "Je ne sais pas."
    );
}

#[test]
fn coordination_selects_only_the_dated_clause() {
    let t = [
        "2025-01-03 I opened my studio today, and it was a relief!",
        "2025-01-11 I closed my studio today where I stored tools.",
    ];
    let q =
        "How many days passed between the day I opened my studio and the day I closed my studio?";
    assert_eq!(ask(&t, q), "8 days [#0] [#1]");
    for v in [
        "I opened my studio that arrived today.",
        "I opened my studio which my brother painted yesterday.",
        "I opened my studio and repaired the piano yesterday.",
        "I opened my studio today and I did not finish.",
    ] {
        assert_eq!(ask(&[&format!("2025-01-03 {v}"), t[1]], q), NO);
    }
}
#[test]
fn action_in_the_question_applies_to_both_alternatives() {
    let q = "Which parcels were opened first, the small parcels or the large parcels?";
    let a = "2026-03-10 I opened the small parcels yesterday.";
    assert_eq!(
        ask(&[a, "2026-03-11 I opened the large parcels today."], q),
        "the small parcels [#0] [#1]"
    );
    assert_eq!(
        ask(
            &[a, "2026-03-11 I received the large parcels yesterday."],
            q
        ),
        NO
    );
    assert_eq!(
        ask(
            &[
                a,
                "2026-03-11 I opened the large parcels that arrived yesterday."
            ],
            q
        ),
        NO
    );
}
#[test]
fn named_entities_are_not_substrings() {
    let a = "2026-03-08 I visited York yesterday.";
    let b = "2026-02-11 I visited New York yesterday.";
    assert_eq!(
        ask(&[b, a], "When did I first visit York?"),
        "2026-03-07 [#1]"
    );
    assert_eq!(
        ask(&[b, a], "When did I visit New York?"),
        "2026-02-10 [#0]"
    );
    let b = "2026-03-08 I bought my violin 2 yesterday.";
    assert_eq!(ask(&[b, A, B], Q), "15 days [#1] [#2]");
}

#[test]
fn an_undated_comment_does_not_revoke_a_dated_event() {
    let a = "2024-02-02 I visited my aunt's gallery yesterday.";
    let b = "2024-02-03 I visited my uncle's studio today.";
    let q="Which event happened first, my visit to my aunt's gallery or my visit to my uncle's studio?";
    let saved = ask(&[a, b], q);
    assert_eq!(saved, "my visit to my aunt's gallery [#0] [#1]");
    for note in [
        "2024-02-08 My visit to my uncle's studio made me think of my childhood.",
        "2024-02-13 Since my visit to my uncle's studio I want to study art.",
    ] {
        assert_eq!(ask(&[a, b, note], q), saved);
    }
    for note in [
        "2024-02-08 I never visited my uncle's studio.",
        "2024-02-08 My visit to my uncle's studio was cancelled.",
        "2024-02-08 I think I visited my uncle's studio yesterday.",
    ] {
        assert_eq!(ask(&[a, b, note], q), NO);
    }
}
#[test]
fn an_undated_correction_is_not_a_comment() {
    let change = "2026-03-10 Correction: I bought my violin recently instead of 2026-03-01.";
    assert_eq!(ask(&[A, B, change], Q), NO);
}

#[test]
fn french_relative_clauses_do_not_date_the_main_event() {
    let q="Combien de jours entre le jour où j’ai acheté mon vélo et le jour où j’ai vendu mon vélo ?";
    let sell = "2025-08-13 J’ai vendu mon vélo hier.";
    for text in [
        "que mon voisin a réparé hier",
        "qu’on a réparé hier",
        "qui avait été réparé hier",
        "dont j’ai changé la roue hier",
    ] {
        assert_eq!(
            ask(
                &[&format!("2025-08-06 J'ai acheté mon vélo {text}."), sell],
                q
            ),
            "Je ne sais pas."
        );
    }
    assert_eq!(
        ask(&["2025-08-06 J’ai acheté mon vélo hier.", sell], q),
        "7 jours [#0] [#1]"
    );
}
#[test]
fn two_sentence_date_edits_are_checked_in_both_languages() {
    let a = "2025-08-06 J’ai acheté mon vélo hier.";
    let b =
        "2025-08-07 Je m’étais trompée. J’ai acheté mon vélo le 04/08/2025, et non le 05/08/2025.";
    let q = "Quand ai-je acheté mon vélo ?";
    assert_eq!(ask(&[a, b], q), "2025-08-04 [#0] [#1]");
    assert_eq!(
        ask(&[a, &b.replace("05/08", "03/08")], q),
        "Je ne sais pas."
    );
    let c = "2026-03-08 I made a mistake. I purchased my violin on 2026-03-02, not 2026-03-01.";
    assert_eq!(ask(&[c, B, A], Q), "14 days [#2] [#0] [#1]");
    assert_eq!(ask(&[c, B], Q), NO);
}
#[test]
fn yearless_leap_day_checks_both_calendar_years_but_an_explicit_year_is_binding() {
    let v = "2025-03-01 I visited Verona on February 29th.";
    let q = "When did I visit Verona?";
    assert_eq!(ask(&[v], q), "2024-02-29 [#0]");
    assert_eq!(
        ask(
            &[v, "2025-03-02 I visited Genoa yesterday."],
            "How many days between my visit to Verona and my visit to Genoa?"
        ),
        "366 days [#0] [#1]"
    );
    assert_eq!(
        ask(
            &["2025-02-12 J’ai visité Lyon le 29 février."],
            "Quand ai-je visité Lyon ?"
        ),
        "2024-02-29 [#0]"
    );
    assert_eq!(
        ask(&["2025-03-01 I visited Verona on February 29th, 2025."], q),
        NO
    );
    assert_eq!(
        ask(&["2026-03-01 I visited Verona on February 29th."], q),
        NO
    );
    assert_eq!(
        ask(&["2025-03-01 I visited Verona on February 30th."], q),
        NO
    );
    assert_eq!(
        ask(&["2024-02-01 I visited Verona on February 29th."], q),
        NO
    );
    assert_eq!(
        ask(&["2024-02-29 I visited Verona on February 29th."], q),
        "2024-02-29 [#0]"
    );
}
#[test]
fn interval_with_only_landmarks_stays_on_the_existing_reader() {
    let notes = [
        "2025/10/09 (Thu) 12:00 user My bag was stolen yesterday, in front of the bakery.",
        "2025/10/11 (Sat) 18:00 user A passer-by found my bag today, near the museum.",
    ];
    let x = index(&notes);
    let q = "How many days passed between the bakery and the museum?";
    for mode in [false, true] {
        assert_eq!(across(&x, q, 1024, mode), None);
        assert_eq!(
            across(&x, &format!("@2025-10-10 {q}"), 1024, mode),
            Some((NO.to_owned(), 0))
        );
    }
}

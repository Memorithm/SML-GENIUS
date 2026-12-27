use sml_tutor::episodic::operations::extended::ir::scoped::{Model, Refusal};

const BASE: &str = include_str!("../../../scripts/episodic/scoped/initial.tsv");
const LABELS: &str = include_str!("../../../scripts/episodic/scoped/columns.tsv");
const REVIEW: &str = include_str!("../../../scripts/episodic/scoped/review.jsonl");
const LIMIT: usize = 150;

#[test]
fn cli_checks_all_input_identities_and_fails_closed() {
    use sml_core::tutor::hash::Digest;
    use std::{path::Path, process::Command};
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/episodic/scoped");
    let run = |corrupt: Option<usize>, reverse: bool| {
        let mut args = [
            ("initial.tsv", BASE),
            ("columns.tsv", LABELS),
            ("review.jsonl", REVIEW),
        ];
        if reverse {
            args.swap(0, 1);
        }
        let mut command = Command::new(env!("CARGO_BIN_EXE_sml-tutor-a5"));
        command.arg("--numeric-scope-guard");
        for (i, (file, text)) in args.iter().enumerate() {
            let bytes = if corrupt == Some(i) {
                &b"incorrect"[..]
            } else {
                text.as_bytes()
            };
            command.arg(dir.join(file)).arg(Digest::of(bytes).to_hex());
        }
        command.arg(LIMIT.to_string()).output().unwrap()
    };
    for i in 0..3 {
        let output = run(Some(i), false);
        assert!(!output.status.success() && output.stdout.is_empty());
    }
    for reverse in [false, true] {
        let output = run(None, reverse);
        assert_eq!(output.status.success(), !reverse);
        let r: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(r["passes"], !reverse);
        assert_eq!(r["gate_budget"], LIMIT);
        assert_eq!(r["panel_sha256"], Digest::of(REVIEW.as_bytes()).to_hex());
    }
}

#[test]
fn growth_requires_preserving_every_previously_supported_heading() {
    let m = Model::fit(BASE).unwrap();
    let full = Model::fit(LABELS).unwrap();
    let report = m.review(&full, REVIEW, LIMIT).unwrap();
    assert!(report.passes);
    assert_eq!((report.retained, report.refusals_verified), (1, 1));
    assert_eq!(report.gained, [1]);
    assert_eq!(
        report.headings.kept.len() + report.headings.gained.len(),
        35
    );
    assert!(report.headings.uncovered.is_empty());
    assert!(!REVIEW.to_lowercase().contains("client"));
    // Both candidates pass all three observed cases. Only one still accepts client.
    let tied = Model::fit(&format!("{LABELS}count\tclient\n")).unwrap();
    let report = m.review(&tied, REVIEW, LIMIT).unwrap();
    assert_eq!((report.retained, report.refusals_verified), (1, 1));
    assert_eq!(report.gained, [1]);
    assert!(report.violations.is_empty() && report.lost.is_empty());
    assert_eq!(report.headings.lost, ["client"]);
    assert!(!report.passes);
    let q = "Combien de livres pour Léa en 2026 ?";
    let p = "référence| CLIENT |année|produit|quantité\nA|Léa|2026|livres|3";
    assert_eq!(m.read(q, p, 0).answer.as_deref(), Some("3"));
    assert_eq!(full.read(q, p, 0).answer.as_deref(), Some("3"));
    assert_eq!(tied.read(q, p, 0).refusal, Some(Refusal::AmbiguousField));
}

#[test]
fn wrong_role_conflicts_even_outside_prior_coverage() {
    let m = Model::fit(BASE).unwrap();
    let wrong = Model::fit(&LABELS.replace("item\tarticle", "count\tarticle")).unwrap();
    let r = m.review(&wrong, REVIEW, LIMIT).unwrap();
    assert!(r.lost.is_empty() && r.headings.lost.is_empty());
    assert_eq!(r.headings.conflicting, ["article"]);
    assert!(!r.passes);
}

#[test]
fn correct_value_alone_cannot_validate_a_scope() {
    let m = Model::fit(BASE).unwrap();
    let full = Model::fit(LABELS).unwrap();
    for (from, to) in [
        ("[0]", "[1]"),
        ("15", "25"),
        ("dimension", "missing"),
        ("\"unit\":\"USD\"", "\"unit\":\"EUR\""),
    ] {
        let changed = REVIEW.replace(from, to);
        assert_ne!(changed, REVIEW);
        let r = m.review(&full, &changed, LIMIT).unwrap();
        assert!(!r.passes && r.violations.len() == 1);
    }
    let r = m.review(&full, REVIEW, LIMIT - 1).unwrap();
    assert!(!r.passes && r.violations == [0]);
    assert!(m
        .review(&full, &REVIEW.replace("dimension", "budget"), LIMIT)
        .is_err());
}

#[test]
fn reject_missing_evidence_and_unobservable_gains() {
    let m = Model::fit(BASE).unwrap();
    let full = Model::fit(LABELS).unwrap();
    for panel in [
        String::new(),
        REVIEW.repeat(2),
        REVIEW.replace("[1,2]", "[2,1]"),
        REVIEW.replace("[0]", "[9]"),
        REVIEW.replace("[0]", "[]"),
        REVIEW.replace("\"15\"", "\"015\""),
        REVIEW.replace("\"target\":", "\"extra\":1,\"target\":"),
    ] {
        assert!(m.review(&full, &panel, LIMIT).is_err());
    }
    for omitted in 0..3 {
        let part = REVIEW
            .lines()
            .enumerate()
            .filter_map(|(i, l)| (i != omitted).then_some(l))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(!m.review(&full, &part, LIMIT).unwrap().passes);
    }
    assert!(!full.review(&full, REVIEW, LIMIT).unwrap().passes);
    let reverse = full.review(&m, REVIEW, LIMIT).unwrap();
    assert!(!reverse.passes);
    assert_eq!(reverse.lost, [1]);
}

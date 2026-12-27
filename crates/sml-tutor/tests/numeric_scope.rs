use sml_tutor::episodic::operations::extended::ir::scoped::{Model, Refusal};
const LABELS: &str = include_str!("../../../scripts/episodic/scoped/columns.tsv");
const FR: &str = "Combien Léa a-t-elle dépensé pour les livres en 2026 ?";
const H: &str = "Référence | Acheteur | Année | Produit | Quantité | Prix unitaire";
const ITEMS:&str="73|Léa|2026|stylos|17|11 EUR\n28|Léa|2026|livres|2|11 EUR\n4|Léa|2026|cahiers|2|11 EUR\n5|Léa|2025|livres|12|11 EUR\n6|Max|2026|livres|7|9 USD\n7|Léa|2026|livres|4|8 EUR";
const EN: &str = "How much did Ada spend on books in 2026?";
const HEADER: &str = "Line id|Buyer name|Purchase year|Product category|Units purchased|Unit price";
#[test]
fn same_price_is_not_the_same_operand() {
    let m = Model::fit(LABELS).unwrap();
    let p = format!("{H}\n{ITEMS}");
    let d = m.read(FR, &p, 10_000);
    assert_eq!(d.answer.as_deref(), Some("54"));
    assert_eq!(d.unit.as_deref(), Some("EUR"));
    assert!(d.checks.binding && d.checks.program && d.checks.native && d.checks.conclusion);
    assert_eq!(d.steps.len(), 3);
    assert!(d.steps.iter().all(|n| n.native_parity));
    let raw = serde_json::to_value(&d).unwrap();
    let ids: Vec<_> = raw["records"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["selection"].as_str().unwrap())
        .collect();
    assert_eq!(
        ids,
        [
            "other_item",
            "included",
            "other_item",
            "other_period",
            "other_owner",
            "included"
        ]
    );
    for (row, wanted) in [(1, "2"), (5, "4")] {
        let c = &raw["records"][row]["cells"][4];
        assert_eq!(
            &p[c["start"].as_u64().unwrap() as usize..c["end"].as_u64().unwrap() as usize],
            wanted
        );
    }
    for (from, to, wanted) in [
        ("73|", "319|", "54"),
        ("stylos|17", "stylos|170", "54"),
        ("Max|2026", "Max|2020", "54"),
        ("livres|4|8", "livres|4|9", "58"),
        ("livres|2|11", "livres|3|11", "65"),
    ] {
        assert_eq!(
            m.read(FR, &p.replace(from, to), 10_000).answer.as_deref(),
            Some(wanted)
        );
    }
    let count = m.read("Combien de livres pour Léa en 2026 ?", &p, 10_000);
    assert_eq!(count.answer.as_deref(), Some("6"));
    assert_eq!(count.unit.as_deref(), Some("livres"));
}
#[test]
fn generalizes_to_unseen_headings_column_permutations_and_odd_sizes() {
    let m = Model::fit(LABELS).unwrap();
    let mut doc =
        "Product category|Purchase year|Units purchased|Unit price|Buyer name|Line id\r\n"
            .to_string();
    for i in 1..=31 {
        doc += &format!("books|2026|{i}|{} USD|Ada|{i}\r\n", i + 3);
        let got = m.read(EN, &doc, 1_000_000);
        let expected = (1..=i).map(|k| k * (k + 3)).sum::<i32>().to_string();
        assert_eq!(got.answer, Some(expected));
        assert_eq!(got.steps.len(), (2 * i - 1) as usize);
        assert_eq!(got.unit.as_deref(), Some("USD"));
        let qty = m.read("How many books did Ada buy in 2026?", &doc, 100_000);
        assert_eq!(qty.answer, Some((i * (i + 1) / 2).to_string()));
        assert_eq!(qty.checks.native, i > 1);
    }
}
#[test]
fn unrelated_numeric_identifiers_cannot_authorize_inference() {
    let doc = format!("{HEADER}\n9|Ada|2026|books|3|5 USD");
    let no_price = Model::fit(&LABELS.replace("price\tunit price\n", "")).unwrap();
    assert_eq!(
        no_price.read(EN, &doc, 999).refusal,
        Some(Refusal::UnknownField)
    );
    let swapped = Model::fit(
        &LABELS
            .replace("id\tid", "count\tid")
            .replace("count\tunits", "id\tunits"),
    )
    .unwrap();
    assert_eq!(swapped.read(EN, &doc, 999).refusal, Some(Refusal::Binding));
    let tied = Model::fit(&format!("{LABELS}owner\tid\n")).unwrap();
    assert_eq!(
        tied.read(EN, &doc, 999).refusal,
        Some(Refusal::AmbiguousField)
    );
    let m = Model::fit(LABELS).unwrap();
    assert_eq!(m.read(EN, &doc, 999).answer.as_deref(), Some("15"));
    for (q, p, failure) in [
        (
            EN,
            doc.replace("Unit price", "Incorrect unit price"),
            Refusal::UnverifiedField,
        ),
        (
            EN,
            doc.replace("5 USD", "5.50 USD"),
            Refusal::UnsupportedNumber,
        ),
        (EN, doc.replace("5 USD", "5"), Refusal::Dimension),
        (EN, doc.replace("5 USD", ""), Refusal::Missing),
        (EN, doc.replace("Ada", "Bob"), Refusal::Missing),
        (
            EN,
            format!("{doc}\n9|Ada|2026|books|3|5 USD"),
            Refusal::DuplicateId,
        ),
        (
            EN,
            format!("{doc}\n7|Ada|2026|books|3|5 EUR"),
            Refusal::Dimension,
        ),
        (
            "How much did Ada spend on books and pens in 2026?",
            doc.clone(),
            Refusal::Question,
        ),
        (
            "How much did Ada spend in 2026?",
            doc.clone(),
            Refusal::Question,
        ),
    ] {
        let d = m.read(q, &p, 10_000);
        assert_eq!(d.refusal, Some(failure));
        assert!(d.steps.is_empty() && d.answer.is_none() && !d.checks.conclusion);
    }
}
#[test]
fn declared_total_and_composition_must_agree() {
    let m = Model::fit(LABELS).unwrap();
    let p = format!("{HEADER}|Line amount\n15|Ada|2026|books|3|5 USD|15 USD");
    let d = m.read(EN, &p, 0);
    assert_eq!(d.answer.as_deref(), Some("15"));
    assert!(!d.checks.native && d.checks.conclusion && d.steps.is_empty());
    assert_eq!(
        m.read(EN, &p.replace("|15 USD", "|16 USD"), 999).refusal,
        Some(Refusal::Conflict)
    );
    assert_eq!(
        m.read(EN, &p.replace("|15 USD", "|15 EUR"), 999).refusal,
        Some(Refusal::Dimension)
    );
}
#[test]
fn no_truncation_or_fallback() {
    let m = Model::fit(LABELS).unwrap();
    let max="13407807929942597099574024998205846127479365820592393377723561443721764030073546976801874298166903427690031858186486050853753882811946569946433649006084095";
    let p = format!("{HEADER}\n1|Ada|2026|books|{max}|{max} USD\n2|Ada|2026|books|{max}|{max} USD");
    let d = m.read(EN, &p, 4_000_000);
    assert_eq!(d.answer.as_deref(),Some("359538626972463181545861038157804946723595395788461314546860162315465351611001926265416954644815072042240227759742786715317579537628833244985694861278948195124304067079342572256504446379107678321442883534596500643430526477628805468759919013584461806712990261241739850535691076861428184823390926924652423938050"));
    assert_eq!(d.steps[0].output_bits, 1024);
    assert!(d.steps[1].reused_circuit);
    assert_eq!(d.steps[2].output_bits, 1025);
    let work = d.steps.iter().map(|s| s.truth2_gates).sum::<usize>();
    let short = m.read(EN, &p, work - 1);
    assert!(short.answer.is_none() && short.checks.program && !short.checks.native);
    assert_eq!(short.refusal, Some(Refusal::Budget));
    assert_eq!(short.steps.len(), 2);
    assert_eq!(m.read(EN, &p, work).answer, d.answer);
    let huge=p.replace(max,"13407807929942597099574024998205846127479365820592393377723561443721764030073546976801874298166903427690031858186486050853753882811946569946433649006084096");
    assert_eq!(
        m.read(EN, &huge, usize::MAX).refusal,
        Some(Refusal::UnsupportedNumber)
    );
}

#[test]
fn pinned_cli_replay_rejects_a_modified_receipt_even_with_a_new_pin() {
    use sml_core::tutor::hash::Digest;
    use std::{fs, path::Path, process::Command};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/episodic/scoped");
    let file = std::env::temp_dir().join(format!(
        "sml-scope-{}-{}.jsonl",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let call = |action: &str| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_sml-tutor-a5"));
        cmd.arg(action);
        let pin = |p: &Path| Digest::of(&fs::read(p).unwrap()).to_hex();
        for p in [root.join("columns.tsv"), root.join("example.jsonl")] {
            cmd.arg(&p).arg(pin(&p));
        }
        cmd.arg("10000");
        if action == "--numeric-scope-replay" {
            cmd.arg(&file).arg(pin(&file));
        }
        cmd.output().unwrap()
    };
    let run = call("--numeric-scope-read");
    assert!(run.status.success());
    assert_eq!(call("--numeric-scope-profile").stdout, run.stdout);
    let text = String::from_utf8(run.stdout).unwrap();
    assert_eq!(text.lines().count(), 2);
    assert!(text.contains("\"answer\":\"54\""));
    let mut altered = text.replace("\"answer\":\"54\"", "\"answer\":\"55\"");
    assert_ne!(text, altered);
    {
        use std::io::Write;
        fs::File::create_new(&file)
            .unwrap()
            .write_all(text.as_bytes())
            .unwrap();
    }
    assert!(call("--numeric-scope-replay").status.success());
    fs::write(&file, &altered).unwrap();
    assert!(!call("--numeric-scope-replay").status.success());
    altered = text + "\n";
    fs::write(&file, altered).unwrap();
    assert!(!call("--numeric-scope-replay").status.success());
    fs::remove_file(file).unwrap();
}

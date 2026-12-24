//! Operator-admitted, private two-panel evaluation of the existing native
//! context bank. Does not publish the source text, weights, or serving state.
use super::{load, read, save, Digest, Path, Result};
use sml_core::{
    posit::nli::progressive::{
        coverage,
        qualification::{self, Admission, IndependentPanel},
    },
    tutor::{
        agentic_learning::{case_id, connected::ExamRow, held_out_pin, HeldOutCase, Verdict},
        domain::Domain,
    },
};
use std::collections::BTreeSet;
use std::fmt::Write;

pub(super) struct Inputs<'a> {
    pub bank: &'a Path,
    pub bank_pin: Digest,
    pub anchor: &'a Path,
    pub anchor_pin: Digest,
    pub panel_a: &'a Path,
    pub panel_a_pin: Digest,
    pub panel_b: &'a Path,
    pub panel_b_pin: Digest,
    pub exclusions: &'a Path,
    pub exclusions_pin: Digest,
    pub output: &'a Path,
    pub selection: Option<[Digest; 2]>,
}
fn pinned_bytes(path: &Path, pin: Digest, cap: usize) -> Result<Vec<u8>> {
    let bytes = read(path, cap)?;
    if pin == Digest::ZERO || Digest::of(&bytes) != pin {
        return Err("unbound external evaluation input".into());
    }
    Ok(bytes)
}
fn parse_rows(data: &str) -> Result<Vec<ExamRow<'_>>> {
    let mut rows = Vec::new();
    for line in data.lines() {
        let cols: Vec<_> = line.split('\t').collect();
        if cols.len() != 5 || rows.len() >= 100_000 {
            return Err("expected language, family digest, label, premise, hypothesis".into());
        }
        let language = match cols[0] {
            "en" => Domain::English,
            "fr" => Domain::French,
            _ => return Err("unsupported language".into()),
        };
        let family = Digest::from_hex(cols[1])
            .filter(|x| *x != Digest::ZERO)
            .ok_or("family")?;
        let label = match cols[2] {
            "0" => Verdict::Entailment,
            "1" => Verdict::Indeterminate,
            "2" => Verdict::Contradiction,
            _ => return Err("label".into()),
        };
        rows.push(ExamRow {
            premise: cols[3],
            hypothesis: cols[4],
            case: HeldOutCase {
                case: case_id(cols[3], cols[4]),
                family,
                language,
                label,
            },
        });
    }
    Ok(rows)
}
fn parse_exclusions(data: &str) -> Result<(BTreeSet<Digest>, BTreeSet<Digest>)> {
    let mut cases = BTreeSet::new();
    let mut families = BTreeSet::new();
    for line in data.lines() {
        let (kind, pin) = line.split_once('\t').ok_or("exclusion record")?;
        let pin = Digest::from_hex(pin)
            .filter(|x| *x != Digest::ZERO)
            .ok_or("exclusion pin")?;
        let target = match kind {
            "case" => &mut cases,
            "family" => &mut families,
            _ => return Err("exclusion kind".into()),
        };
        if !target.insert(pin) {
            return Err("duplicate exclusion".into());
        }
    }
    if cases.is_empty() || families.is_empty() {
        return Err("historical exposure inventory missing".into());
    }
    Ok((cases, families))
}
fn parse_sources(data: &str) -> Result<Vec<coverage::SourceRow<'_>>> {
    let mut rows = Vec::new();
    for line in data.lines() {
        let cols: Vec<_> = line.split('\t').collect();
        if cols.len() != 4 || rows.len() >= 100_000 {
            return Err("expected language, family digest, premise, hypothesis (no label)".into());
        }
        let language = match cols[0] {
            "en" => Domain::English,
            "fr" => Domain::French,
            _ => return Err("unsupported language".into()),
        };
        let family = Digest::from_hex(cols[1])
            .filter(|x| *x != Digest::ZERO)
            .ok_or("family")?;
        rows.push(coverage::SourceRow {
            premise: cols[2],
            hypothesis: cols[3],
            identity: coverage::Identity {
                case: case_id(cols[2], cols[3]),
                family,
                language,
            },
        });
    }
    Ok(rows)
}

pub(super) fn cover(input: Inputs<'_>) -> Result<()> {
    let a = String::from_utf8(pinned_bytes(input.panel_a, input.panel_a_pin, 128 << 20)?)?;
    let b = String::from_utf8(pinned_bytes(input.panel_b, input.panel_b_pin, 128 << 20)?)?;
    let exclude = String::from_utf8(pinned_bytes(
        input.exclusions,
        input.exclusions_pin,
        128 << 20,
    )?)?;
    let (ex_cases, ex_families) = parse_exclusions(&exclude)?;
    let a = parse_sources(&a)?;
    let b = parse_sources(&b)?;
    let bank = load(input.bank, 25000, input.bank_pin)?;
    let anchor = pinned_bytes(input.anchor, input.anchor_pin, 3 << 20)?;
    let plans = coverage::plan(
        &bank,
        &anchor,
        coverage::Admission {
            bank_pin: input.bank_pin,
            anchor_pin: input.anchor_pin,
            pools: [&a, &b],
            excluded_cases: &ex_cases,
            excluded_families: &ex_families,
        },
        || false,
    )?;
    let mut output = String::from("SML_G25_COVERAGE_V1\n");
    writeln!(
        output,
        "bank\t{}\nanchor\t{}\nexclusions\t{}\npool_a\t{}\npool_b\t{}",
        input.bank_pin.to_hex(),
        input.anchor_pin.to_hex(),
        input.exclusions_pin.to_hex(),
        input.panel_a_pin.to_hex(),
        input.panel_b_pin.to_hex()
    )?;
    for (i, p) in plans.iter().enumerate() {
        let pin = coverage::selection_pin(
            input.bank_pin,
            input.anchor_pin,
            input.exclusions_pin,
            i,
            &p.selected,
        );
        writeln!(
            output,
            "panel\t{i}\t{}\t{}\t{}\t{}\t{}\t{}",
            p.rows,
            p.selected.len(),
            p.covered(),
            p.wrong_language,
            p.unrouted,
            pin.to_hex()
        )?;
        for id in &p.selected {
            writeln!(
                output,
                "select\t{i}\t{}\t{}\t{}",
                id.case.to_hex(),
                id.family.to_hex(),
                id.language.name()
            )?;
        }
        for (unit, c) in p.families.iter().enumerate() {
            writeln!(output, "unit\t{i}\t{unit}\t{c}")?;
        }
    }
    save(input.output, output.as_bytes())?;
    println!("coverage_a={} coverage_b={} units=25000 selected_a={} selected_b={} report_sha={} certified=0 promotion=none",plans[0].covered(),plans[1].covered(),plans[0].selected.len(),plans[1].selected.len(),Digest::of(output.as_bytes()).to_hex());
    Ok(())
}

fn verify_selection(input: &Inputs<'_>, rows: [&[ExamRow<'_>]; 2]) -> Result<()> {
    if let Some(expected) = input.selection {
        for (i, panel) in rows.iter().enumerate() {
            let ids: Vec<_> = panel
                .iter()
                .map(|r| coverage::Identity {
                    case: r.case.case,
                    family: r.case.family,
                    language: r.case.language,
                })
                .collect();
            if coverage::selection_pin(
                input.bank_pin,
                input.anchor_pin,
                input.exclusions_pin,
                i,
                &ids,
            ) != expected[i]
            {
                return Err("labeled panel differs from frozen source selection".into());
            }
        }
    }
    Ok(())
}
pub(super) fn run(input: Inputs<'_>, trial: bool) -> Result<()> {
    let a = String::from_utf8(pinned_bytes(input.panel_a, input.panel_a_pin, 128 << 20)?)?;
    let b = String::from_utf8(pinned_bytes(input.panel_b, input.panel_b_pin, 128 << 20)?)?;
    let exclude = String::from_utf8(pinned_bytes(
        input.exclusions,
        input.exclusions_pin,
        128 << 20,
    )?)?;
    let (ex_cases, ex_families) = parse_exclusions(&exclude)?;
    let a = parse_rows(&a)?;
    let b = parse_rows(&b)?;
    verify_selection(&input, [&a, &b])?;
    let pin = |rows: &[ExamRow<'_>]| held_out_pin(&rows.iter().map(|r| r.case).collect::<Vec<_>>());
    let bank = load(input.bank, 25000, input.bank_pin)?;
    let checkpoint = pinned_bytes(input.anchor, input.anchor_pin, 3 << 20)?;
    let report = qualification::qualify(
        &bank,
        &checkpoint,
        Admission {
            bank_pin: input.bank_pin,
            checkpoint: input.anchor_pin,
            panels: [
                IndependentPanel {
                    rows: &a,
                    pin: pin(&a),
                },
                IndependentPanel {
                    rows: &b,
                    pin: pin(&b),
                },
            ],
            excluded_cases: &ex_cases,
            excluded_families: &ex_families,
            min_families_per_panel: 2,
            min_gains_per_panel: 1,
        },
        || false,
    )?;
    for (panel, counts) in report.languages.iter().enumerate() {
        for (lang, m) in ["en", "fr"].into_iter().zip(counts) {
            println!("panel={panel} lang={lang} rows={} observe={} full={} gains={} losses={} empty={} misrouted={} unchanged={}",m.rows,m.observe,m.full,m.gains,m.losses,m.empty,m.misrouted,m.unchanged);
        }
    }
    let mut output = String::from("unit\ta_routed\ta_families\ta_gains\ta_losses\tb_routed\tb_families\tb_gains\tb_losses\teligible\n");
    for unit in &report.units {
        let [a, b] = unit.panels;
        writeln!(
            output,
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            unit.id,
            a.routed,
            a.families,
            a.gains,
            a.losses,
            b.routed,
            b.families,
            b.gains,
            b.losses,
            u8::from(unit.eligible)
        )?;
    }
    if trial {
        output = report.trial_receipt(input.exclusions_pin)?;
    }
    save(input.output, output.as_bytes())?;
    println!("bank={} checkpoint={} exam_a={} exam_b={} excluded={} restored={} eligible={} global_gains={:?} global_losses={:?} report_sha={} certified=0 promotion=none",
        report.bank.to_hex(),report.checkpoint.to_hex(),report.panels[0].to_hex(),report.panels[1].to_hex(),
        input.exclusions_pin.to_hex(),report.units.len(),report.units.iter().filter(|u|u.eligible).count(),
        report.global_gains,report.global_losses,Digest::of(output.as_bytes()).to_hex());
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn qualification_inputs_are_strict_and_bound_to_actual_pairs() {
        let family = Digest::of(b"family").to_hex();
        let data = format!("en\t{family}\t1\tSensor reads ten.\tA valve is broken.");
        let rows = parse_rows(&data).unwrap();
        assert_eq!(
            rows[0].case.case,
            case_id("Sensor reads ten.", "A valve is broken.")
        );
        let source = format!("en\t{family}\tSensor reads ten.\tA valve is broken.");
        assert_eq!(
            parse_sources(&source).unwrap()[0].identity.case,
            rows[0].case.case
        );
        assert!(parse_sources(&data).is_err());
        let pin = Digest::of(b"test input");
        let path = Path::new("unused");
        let mut input = Inputs {
            bank: path,
            bank_pin: pin,
            anchor: path,
            anchor_pin: pin,
            panel_a: path,
            panel_a_pin: pin,
            panel_b: path,
            panel_b_pin: pin,
            exclusions: path,
            exclusions_pin: pin,
            output: path,
            selection: None,
        };
        let ids = [parse_sources(&source).unwrap()[0].identity];
        input.selection = Some([
            coverage::selection_pin(pin, pin, pin, 0, &ids),
            coverage::selection_pin(pin, pin, pin, 1, &ids),
        ]);
        assert!(verify_selection(&input, [&rows, &rows]).is_ok());
        assert!(verify_selection(&input, [&rows, &[]]).is_err());
        let altered = data.replace("Sensor reads ten.", "Sensor reads twenty.");
        assert!(verify_selection(&input, [&parse_rows(&altered).unwrap(), &rows]).is_err());
        assert!(parse_rows("en\tinvalid\t1\tx\ty").is_err());
        assert!(parse_rows(&data.replace("\t1\t", "\t9\t")).is_err());
        assert!(parse_exclusions(&format!("case\t{family}")).is_err());
        assert!(parse_exclusions(&format!("case\t{family}\nfamily\t{family}")).is_ok());
    }
}

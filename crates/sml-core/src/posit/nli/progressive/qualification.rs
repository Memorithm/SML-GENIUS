//! Native candidate coverage, conditional leave-one-out and two-panel
//! qualification. A bank with 25,000 addresses is not 25,000 qualified experts.
use super::{Arm, Bank, Inference};
use crate::tutor::{
    agentic_learning::{case_id, connected::ExamRow, held_out_pin},
    domain::Domain,
    g25::UNITS,
    hash::Digest,
    posit_nli::restore,
};
use std::collections::BTreeSet;

const MAX_ROWS: usize = 100_000;
const MAX_INPUT_BYTES: usize = 16 * 1024;
const MAX_PANEL_BYTES: usize = 128 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Effect {
    pub routed: usize,
    pub families: usize,
    pub gains: usize,
    pub losses: usize,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Unit {
    pub id: u32,
    pub panels: [Effect; 2],
    /// Experimental qualification for these cohorts only, not a certificate,
    /// permission, general competence or promotion into the serving model.
    pub eligible: bool,
}
/// Paired comparisons by declared language, never by the selected page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Language {
    pub rows: usize,
    pub observe: usize,
    pub full: usize,
    pub gains: usize,
    pub losses: usize,
    pub empty: usize,
    pub misrouted: usize,
    pub unchanged: usize,
}
#[derive(Debug)]
pub struct Report {
    pub bank: Digest,
    pub checkpoint: Digest,
    pub panels: [Digest; 2],
    pub units: Vec<Unit>,
    pub global_gains: [usize; 2],
    pub global_losses: [usize; 2],
    /// Panel A, B; English, French within each.
    pub languages: [[Language; 2]; 2],
}

pub struct IndependentPanel<'a> {
    pub rows: &'a [ExamRow<'a>],
    /// Independent examiner-issued pin, not learned from prediction output.
    pub pin: Digest,
}
pub struct Admission<'a> {
    pub bank_pin: Digest,
    pub checkpoint: Digest,
    pub panels: [IndependentPanel<'a>; 2],
    pub excluded_cases: &'a BTreeSet<Digest>,
    pub excluded_families: &'a BTreeSet<Digest>,
    pub min_families_per_panel: usize,
    pub min_gains_per_panel: usize,
}
fn validate(admission: &Admission<'_>) -> Result<(), &'static str> {
    if admission.min_families_per_panel < 2 || admission.min_gains_per_panel < 1 {
        return Err("insufficient qualification policy");
    }
    let mut cases = admission.excluded_cases.clone();
    let mut families = admission.excluded_families.clone();
    for panel in &admission.panels {
        if !(1..=MAX_ROWS).contains(&panel.rows.len())
            || panel.pin == Digest::ZERO
            || held_out_pin(&panel.rows.iter().map(|r| r.case).collect::<Vec<_>>()) != panel.pin
        {
            return Err("unbound qualification panel");
        }
        let mut size = 0usize;
        let mut current_families = BTreeSet::new();
        let mut language = [false; 2];
        for row in panel.rows {
            let c = row.case;
            let n = row
                .premise
                .len()
                .checked_add(row.hypothesis.len())
                .ok_or("input budget")?;
            size = size.checked_add(n).ok_or("panel budget")?;
            if row.premise.trim().is_empty()
                || row.hypothesis.trim().is_empty()
                || n > MAX_INPUT_BYTES
                || size > MAX_PANEL_BYTES
                || c.case != case_id(row.premise, row.hypothesis)
                || c.family == Digest::ZERO
                || !cases.insert(c.case)
                || families.contains(&c.family)
            {
                return Err("overlapping or invalid qualification panel");
            }
            language[match c.language {
                Domain::English => 0,
                Domain::French => 1,
                _ => return Err("unsupported language"),
            }] = true;
            current_families.insert(c.family);
        }
        if !language.iter().all(|v| *v) {
            return Err("missing language");
        }
        families.extend(current_families);
    }
    Ok(())
}

pub(super) struct PanelResult {
    pub(super) effects: Vec<Effect>,
    pub(super) languages: [Language; 2],
    gains: usize,
    losses: usize,
}

pub(super) fn evaluate_panel(
    model: &Inference,
    bank: &Bank,
    limit: usize,
    rows: &[ExamRow<'_>],
    cancelled: &impl Fn() -> bool,
) -> Result<PanelResult, &'static str> {
    let mut results = PanelResult {
        effects: vec![Effect::default(); limit],
        languages: [Language::default(); 2],
        gains: 0,
        losses: 0,
    };
    let mut families = vec![BTreeSet::new(); limit];
    for row in rows {
        if cancelled() {
            return Err("qualification cancelled");
        }
        let predict =
            |arm| model.predict_progressive(row.premise, row.hypothesis, bank, limit, arm);
        let full = predict(Arm::Full)?;
        let off = predict(Arm::Observe)?;
        let gold = row.case.label as u8;
        if full.page != off.page
            || full.units != off.units
            || full.units.len() > 4
            || full.page > 1
            || full.class > 2
            || off.class > 2
        {
            return Err("unpaired native route");
        }
        results.gains += usize::from(full.class == gold && off.class != gold);
        results.losses += usize::from(full.class != gold && off.class == gold);
        let expected_page = u32::from(row.case.language == Domain::French);
        let lang = &mut results.languages[expected_page as usize];
        lang.rows += 1;
        lang.observe += usize::from(off.class == gold);
        lang.full += usize::from(full.class == gold);
        lang.gains += usize::from(off.class != gold && full.class == gold);
        lang.losses += usize::from(off.class == gold && full.class != gold);
        lang.empty += usize::from(full.units.is_empty());
        lang.misrouted += usize::from(full.page != expected_page);
        lang.unchanged += usize::from(full.class == off.class);
        let mut seen = BTreeSet::new();
        for unit in &full.units {
            if cancelled() {
                return Err("qualification cancelled");
            }
            let idx = unit.0 as usize;
            if idx >= limit || unit.0 % 2 != full.page || !seen.insert(unit.0) {
                return Err("invalid native unit");
            }
            let without = predict(Arm::Without(unit.0))?;
            if without.page != full.page || without.units != full.units || without.class > 2 {
                return Err("unpaired native ablation");
            }
            let effect = &mut results.effects[idx];
            effect.routed += 1;
            // Do not certify a unit from a sample routed in the wrong language.
            if expected_page == full.page {
                families[idx].insert(row.case.family);
                effect.gains += usize::from(without.class != gold && full.class == gold);
            }
            effect.losses += usize::from(without.class == gold && full.class != gold);
        }
    }
    for (effect, family) in results.effects.iter_mut().zip(families) {
        effect.families = family.len();
    }
    Ok(results)
}

pub(super) fn eligible(panels: [Effect; 2], min_families: usize, min_gains: usize) -> bool {
    panels
        .iter()
        .all(|p| p.families >= min_families && p.gains >= min_gains && p.losses == 0)
}

/// Audit every native weight body, then evaluate the exact same 25,000-unit
/// bank on two independent frozen cohorts. An unseen, ineffective, regressing
/// or insufficiently evidenced unit remains ineligible. No weight update or
/// automatic serving activation. Cohort provenance/split completeness remain
/// independently verified by the operator.
pub fn qualify(
    bank: &Bank,
    checkpoint: &[u8],
    admission: Admission<'_>,
    cancelled: impl Fn() -> bool,
) -> Result<Report, &'static str> {
    validate(&admission)?;
    if cancelled()
        || bank.count() != UNITS as usize
        || bank.pin != admission.bank_pin
        || Digest::of(checkpoint) != admission.checkpoint
    {
        return Err("unbound or incomplete expert bank");
    }
    bank.audit_from_with(0, &cancelled)?;
    let model = restore(checkpoint, admission.checkpoint)?;
    let [a, b] = &admission.panels;
    let a_result = evaluate_panel(&model, bank, bank.count(), a.rows, &cancelled)?;
    let b_result = evaluate_panel(&model, bank, bank.count(), b.rows, &cancelled)?;
    if cancelled() {
        return Err("qualification cancelled");
    }
    let units = a_result
        .effects
        .into_iter()
        .zip(b_result.effects)
        .enumerate()
        .map(|(id, (a, b))| Unit {
            id: id as u32,
            panels: [a, b],
            eligible: eligible(
                [a, b],
                admission.min_families_per_panel,
                admission.min_gains_per_panel,
            ),
        })
        .collect();
    Ok(Report {
        bank: admission.bank_pin,
        checkpoint: admission.checkpoint,
        panels: [a.pin, b.pin],
        units,
        global_gains: [a_result.gains, b_result.gains],
        global_losses: [a_result.losses, b_result.losses],
        languages: [a_result.languages, b_result.languages],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn qualification_requires_two_panels_and_never_averages_a_loss() {
        let good = Effect {
            routed: 3,
            families: 2,
            gains: 1,
            losses: 0,
        };
        assert!(eligible([good, good], 2, 1));
        assert!(!eligible([good, Effect::default()], 2, 1));
        assert!(!eligible(
            [
                good,
                Effect {
                    families: 1,
                    ..good
                }
            ],
            2,
            1
        ));
        assert!(!eligible([good, Effect { gains: 0, ..good }], 2, 1));
        assert!(!eligible(
            [
                good,
                Effect {
                    gains: 100,
                    losses: 1,
                    ..good
                }
            ],
            2,
            1
        ));
    }
}

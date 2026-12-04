//! SML-EAC deterministic trace: drives the reference ElasticActivationController
//! and ElasticWeightPlanner through a fixed synthetic evidence schedule.
//!
//! Evidence is inference-visible only (route margin, structural disagreement,
//! verification outcome, memory pressure). No dataset label, oracle or hidden
//! outcome is used, and the output is deterministic.
//!
//! Status: reference controller, not a trained model, production serving path,
//! or measured inference speedup. No learned-quality or physical-speed claim.

use std::{
    io::{self, Write},
    process::ExitCode,
};

use sml_core::{
    elastic_activation::{
        EacAction, EacEvidence, EacPolicy, EacProposal, ElasticActivationController, EAC_PPM,
    },
    elastic_weights::{
        ElasticWeightPage, ElasticWeightPlanner, ElasticWeightPolicy, ResidencyTier,
        WeightPrecision,
    },
    PageId,
};

const PAGE_COUNT: u32 = 8;
const PAGE_PARAMETERS: u64 = 100;
/// 1-based cycle index of the memory-pressure cycle (checked by the tests).
#[cfg(test)]
const PRESSURE_CYCLE: u64 = 15;
const CAVEAT: &str = "caveat: reference controller, not a trained model, production serving path, or measured inference speedup; no learned-quality or physical-speed claim.";

#[derive(Debug, Clone, Copy)]
struct Row {
    cycle: u64,
    evidence: EacEvidence,
    action: EacAction,
    active_ppm: u32,
    depth: u8,
    selected_pages: usize,
    payload_bytes: u64,
}

#[derive(Debug, Clone)]
struct Summary {
    cycles: usize,
    max_active_ppm: u32,
    max_depth: u8,
    contractions: usize,
    expansions: usize,
    stale_error: String,
}

fn stable_evidence() -> EacEvidence {
    EacEvidence {
        route_margin_ppm: 900_000,
        structural_disagreement_ppm: 50_000,
        verification_failed: false,
        stable: true,
        memory_pressure_ppm: 100_000,
    }
}

fn ambiguous_evidence() -> EacEvidence {
    EacEvidence {
        route_margin_ppm: 50_000,
        structural_disagreement_ppm: 800_000,
        verification_failed: false,
        stable: false,
        memory_pressure_ppm: 100_000,
    }
}

fn verification_failure_evidence() -> EacEvidence {
    EacEvidence {
        route_margin_ppm: 600_000,
        structural_disagreement_ppm: 100_000,
        verification_failed: true,
        stable: false,
        memory_pressure_ppm: 100_000,
    }
}

fn pressure_evidence() -> EacEvidence {
    EacEvidence {
        route_margin_ppm: 900_000,
        structural_disagreement_ppm: 0,
        verification_failed: false,
        stable: false,
        memory_pressure_ppm: 950_000,
    }
}

/// Cycles 1-3 stable; 4-13 ambiguity burst (width 25->50->75->100, then depth
/// 1->2); 14 verification failure (depth 3->4); 15 memory pressure; 16-25
/// stable (depth 3->1, then width 100->25).
fn schedule() -> Vec<EacEvidence> {
    let mut cycles = Vec::new();
    cycles.extend(std::iter::repeat_n(stable_evidence(), 3));
    cycles.extend(std::iter::repeat_n(ambiguous_evidence(), 10));
    cycles.push(verification_failure_evidence());
    cycles.push(pressure_evidence());
    cycles.extend(std::iter::repeat_n(stable_evidence(), 10));
    cycles
}

fn eac_policy() -> EacPolicy {
    EacPolicy {
        initial_active_ppm: 250_000,
        min_active_ppm: 250_000,
        max_active_ppm: EAC_PPM,
        width_step_ppm: 250_000,
        min_depth: 1,
        max_depth: 4,
        ambiguous_margin_ppm: 100_000,
        disagreement_threshold_ppm: 500_000,
        pressure_threshold_ppm: 900_000,
        stable_cycles_to_contract: 2,
        cooldown_cycles: 1,
        ram_ceiling_bytes: 400,
        vram_ceiling_bytes: 0,
        ram_reserved_bytes: 100,
        vram_reserved_bytes: 0,
    }
}

fn weight_planner() -> Result<ElasticWeightPlanner, String> {
    let pages = (0..PAGE_COUNT)
        .map(|id| {
            // All importances stay below the precision thresholds, so no
            // precision transition is ever planned.
            let importance = 900_000 - id * 50_000;
            ElasticWeightPage::new(
                PageId(id),
                PAGE_PARAMETERS,
                WeightPrecision::Boolean,
                ResidencyTier::Disk,
                importance,
            )
            .map_err(|e| format!("page {id}: {e}"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    ElasticWeightPlanner::new(
        pages,
        ElasticWeightPolicy {
            ram_limit_bytes: 400,
            vram_limit_bytes: 0,
            max_active_parameters: PAGE_COUNT as u64 * PAGE_PARAMETERS,
            ternary_threshold_ppm: EAC_PPM,
            residual4_threshold_ppm: EAC_PPM,
            vram_threshold_ppm: EAC_PPM,
        },
    )
    .map_err(|e| format!("planner: {e}"))
}

fn check_invariants(
    policy: &EacPolicy,
    row: &Row,
    active_before: u32,
    depth_before: u8,
) -> Result<(), String> {
    let c = row.cycle;
    if row.active_ppm < policy.min_active_ppm || row.active_ppm > policy.max_active_ppm {
        return Err(format!(
            "cycle {c}: active_ppm {} outside [{}, {}]",
            row.active_ppm, policy.min_active_ppm, policy.max_active_ppm
        ));
    }
    if row.action == EacAction::ExpandDepth && row.active_ppm != policy.max_active_ppm {
        return Err(format!(
            "cycle {c}: recurrence depth grew before width reached its maximum"
        ));
    }
    if row.evidence.memory_pressure_ppm >= policy.pressure_threshold_ppm {
        let contracted = row.depth < depth_before || row.active_ppm < active_before;
        if row.action != EacAction::ContractForPressure || !contracted {
            return Err(format!(
                "cycle {c}: memory pressure did not contract in this cycle (action {:?})",
                row.action
            ));
        }
    }
    Ok(())
}

fn run_schedule() -> Result<(Vec<Row>, Summary), String> {
    let policy = eac_policy();
    let mut controller =
        ElasticActivationController::new(policy).map_err(|e| format!("policy: {e}"))?;
    let mut weights = weight_planner()?;
    // MOR-ranked shortlist: every page is eligible, in rank order.
    let candidates: Vec<PageId> = (0..PAGE_COUNT).map(PageId).collect();

    let mut rows = Vec::new();
    let mut first: Option<EacProposal> = None;
    for (index, evidence) in schedule().into_iter().enumerate() {
        let cycle = (index + 1) as u64;
        let active_before = controller.active_ppm();
        let depth_before = controller.recurrent_depth();
        let proposal = controller
            .propose(&weights, &candidates, evidence, cycle)
            .map_err(|e| format!("cycle {cycle}: propose: {e}"))?;
        controller
            .commit(&mut weights, &proposal)
            .map_err(|e| format!("cycle {cycle}: commit: {e}"))?;
        let plan = proposal.weight_plan();
        let row = Row {
            cycle,
            evidence,
            action: proposal.action(),
            active_ppm: controller.active_ppm(),
            depth: controller.recurrent_depth(),
            selected_pages: proposal.selected_pages().len(),
            payload_bytes: plan.ram_bytes.saturating_add(plan.vram_bytes),
        };
        check_invariants(&policy, &row, active_before, depth_before)?;
        if first.is_none() {
            first = Some(proposal);
        }
        rows.push(row);
    }

    // Stale replay: the cycle-1 proposal is bound to generation 0.
    let stale = first.ok_or("empty schedule")?;
    let generation_before = controller.generation();
    let stale_error = match controller.commit(&mut weights, &stale) {
        Ok(()) => return Err("stale replay of cycle 1 was accepted".to_string()),
        Err(e) => e.to_string(),
    };
    if controller.generation() != generation_before {
        return Err("rejected stale replay mutated controller state".to_string());
    }

    let summary = Summary {
        cycles: rows.len(),
        max_active_ppm: rows.iter().map(|r| r.active_ppm).max().unwrap_or(0),
        max_depth: rows.iter().map(|r| r.depth).max().unwrap_or(0),
        contractions: rows
            .iter()
            .filter(|r| {
                matches!(
                    r.action,
                    EacAction::ContractWidth
                        | EacAction::ContractDepth
                        | EacAction::ContractForPressure
                )
            })
            .count(),
        expansions: rows
            .iter()
            .filter(|r| matches!(r.action, EacAction::ExpandWidth | EacAction::ExpandDepth))
            .count(),
        stale_error,
    };
    Ok((rows, summary))
}

fn render(rows: &[Row], summary: &Summary, out: &mut impl Write) -> io::Result<()> {
    writeln!(
        out,
        "cycle\tmargin_ppm\tdisagreement_ppm\tverification_failed\tpressure_ppm\taction\tactive_ppm\tdepth\tselected_pages\tpayload_bytes"
    )?;
    for r in rows {
        writeln!(
            out,
            "{}\t{}\t{}\t{}\t{}\t{:?}\t{}\t{}\t{}\t{}",
            r.cycle,
            r.evidence.route_margin_ppm,
            r.evidence.structural_disagreement_ppm,
            r.evidence.verification_failed,
            r.evidence.memory_pressure_ppm,
            r.action,
            r.active_ppm,
            r.depth,
            r.selected_pages,
            r.payload_bytes
        )?;
    }
    writeln!(
        out,
        "stale_replay cycle=1 result=rejected error={}",
        summary.stale_error
    )?;
    writeln!(
        out,
        "SML_EAC_TRACE_PASS cycles={} max_active_ppm={} max_depth={} contractions={} expansions={}",
        summary.cycles,
        summary.max_active_ppm,
        summary.max_depth,
        summary.contractions,
        summary.expansions
    )?;
    writeln!(out, "{CAVEAT}")?;
    Ok(())
}

fn main() -> ExitCode {
    match run_schedule() {
        Ok((rows, summary)) => {
            let stdout = io::stdout();
            let mut lock = stdout.lock();
            if let Err(e) = render(&rows, &summary, &mut lock) {
                eprintln!("sml-eac-trace: write failed: {e}");
                return ExitCode::FAILURE;
            }
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("sml-eac-trace: {message}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trace_prints_pass_line_and_caveat() {
        let (rows, summary) = run_schedule().expect("trace must pass");
        let mut buf = Vec::new();
        render(&rows, &summary, &mut buf).expect("render");
        let text = String::from_utf8(buf).expect("utf8");
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.last().copied(), Some(CAVEAT));
        let pass = lines[lines.len() - 2];
        assert_eq!(
            pass,
            "SML_EAC_TRACE_PASS cycles=25 max_active_ppm=1000000 max_depth=4 contractions=6 expansions=6"
        );
    }

    #[test]
    fn pressure_cycle_contracts_despite_cooldown() {
        let (rows, _) = run_schedule().expect("trace must pass");
        let index = (PRESSURE_CYCLE - 1) as usize;
        let previous = rows[index - 1];
        let pressured = rows[index];
        // The preceding cycle expanded depth, so the cooldown is active here.
        assert_eq!(previous.action, EacAction::ExpandDepth);
        assert_eq!(pressured.action, EacAction::ContractForPressure);
        assert_eq!(pressured.depth, previous.depth - 1);
        assert_eq!(pressured.active_ppm, previous.active_ppm);
    }
}

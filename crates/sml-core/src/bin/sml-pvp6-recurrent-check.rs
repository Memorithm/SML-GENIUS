//! Staged functional integration check for `pvp6_recurrent` (A4 bounded recurrent
//! ANF-bank substitution).
//!
//! For each case of a fixed deterministic sweep, a literal ANF reference (per gate and
//! query, the parity of monomial subset membership, with the same bank-replacement
//! semantics) and the substituted `pvp6_recurrent::execute` path (bit-packed
//! `Pvp6Bank` evaluation) run the same trajectory. Every per-step query-major output
//! and the final state must be bit-identical.
//!
//! Staged functional integration check, not model promotion; timings are observational only.
//!
//! Output: one TSV row per case, then `SML_PVP6_RECURRENT_CHECK_PASS cases=.. steps=..`.
//! The first mismatch prints its row, a message on stderr and exits with status 1.

use std::hint::black_box;
use std::io::Write;
use std::process::ExitCode;
use std::time::Instant;

use sml_core::pascal_vector_projection::{Pvp6PopulationProfile, Pvp6Workload};
use sml_core::pvp6_executor::{Pvp6Bank, Pvp6Gate};
use sml_core::pvp6_recurrent::{self, Pvp6RecurrentError, RecurrentStep, RecurrentTrace};
use sml_core::toy_tasks::SplitMix64;

/// Timing repetitions per path; the minimum is reported (observational only).
const TIMING_REPEATS: usize = 3;

const PROFILES: [Pvp6PopulationProfile; 3] = [
    Pvp6PopulationProfile::AffineUniform,
    Pvp6PopulationProfile::LowPopcount,
    Pvp6PopulationProfile::HighPopcount,
];

#[derive(Clone, Copy, Debug)]
struct CaseSpec {
    id: &'static str,
    bits: usize,
    gates: usize,
    density: usize,
    queries: usize,
    reuse: usize,
    steps: usize,
    seed: u64,
}

const SWEEP: [CaseSpec; 8] = [
    CaseSpec {
        id: "b64-g1-d4-q32-r1-s8",
        bits: 64,
        gates: 1,
        density: 4,
        queries: 32,
        reuse: 1,
        steps: 8,
        seed: 0x9001,
    },
    CaseSpec {
        id: "b64-g4-d3-q16-r2-s6",
        bits: 64,
        gates: 4,
        density: 3,
        queries: 16,
        reuse: 2,
        steps: 6,
        seed: 0x9002,
    },
    CaseSpec {
        id: "b64-g16-d6-q64-r1-s8",
        bits: 64,
        gates: 16,
        density: 6,
        queries: 64,
        reuse: 1,
        steps: 8,
        seed: 0x9003,
    },
    CaseSpec {
        id: "b64-g65-d5-q17-r3-s6",
        bits: 64,
        gates: 65,
        density: 5,
        queries: 17,
        reuse: 3,
        steps: 6,
        seed: 0x9004,
    },
    CaseSpec {
        id: "b64-g2-d63-q64-r1-s4",
        bits: 64,
        gates: 2,
        density: 63,
        queries: 64,
        reuse: 1,
        steps: 4,
        seed: 0x9005,
    },
    CaseSpec {
        id: "b256-g8-d9-q96-r2-s8",
        bits: 256,
        gates: 8,
        density: 9,
        queries: 96,
        reuse: 2,
        steps: 8,
        seed: 0x9006,
    },
    CaseSpec {
        id: "b256-g70-d12-q40-r1-s5",
        bits: 256,
        gates: 70,
        density: 12,
        queries: 40,
        reuse: 1,
        steps: 5,
        seed: 0x9007,
    },
    CaseSpec {
        id: "b64-g3-d1-q128-r1-s16",
        bits: 64,
        gates: 3,
        density: 1,
        queries: 128,
        reuse: 1,
        steps: 16,
        seed: 0x9008,
    },
];

struct CaseReport {
    identical: bool,
    reference_ns: u128,
    substituted_ns: u128,
    mismatch: Option<String>,
}

/// Random bank of `gates` gates, each with exactly `density` distinct non-zero monomials.
fn random_bank<const BITS: usize>(
    rng: &mut SplitMix64,
    gates: usize,
    density: usize,
) -> Result<Pvp6Bank<BITS>, String> {
    let mut built = Vec::with_capacity(gates);
    for _ in 0..gates {
        let mut seen = vec![false; BITS];
        let mut monomials: Vec<u16> = Vec::with_capacity(density);
        while monomials.len() < density {
            let mask = 1 + rng.below(BITS - 1);
            if !seen[mask] {
                seen[mask] = true;
                monomials.push(mask as u16);
            }
        }
        built.push(Pvp6Gate::<BITS>::from_monomials(&monomials).map_err(|e| format!("{e:?}"))?);
    }
    Pvp6Bank::new(built).map_err(|e| format!("{e:?}"))
}

/// Deterministic trajectory: step 0 retains the initial bank; later steps randomly
/// replace it (with a density that the workload then declares) or retain it.
fn random_steps<const BITS: usize>(
    rng: &mut SplitMix64,
    spec: &CaseSpec,
) -> Result<Vec<RecurrentStep<BITS>>, String> {
    let mut density = spec.density;
    let mut steps = Vec::with_capacity(spec.steps);
    for t in 0..spec.steps {
        let replacement = if t > 0 && rng.below(3) != 0 {
            let cap = (BITS - 1).min(2 * spec.density);
            density = if rng.next_bool() {
                spec.density
            } else {
                1 + rng.below(cap)
            };
            Some(random_bank::<BITS>(rng, spec.gates, density)?)
        } else {
            None
        };
        let profile = PROFILES[rng.below(PROFILES.len())];
        let workload = Pvp6Workload::new(
            density as u32,
            spec.queries as u32,
            spec.reuse as u32,
            profile,
        );
        let queries: Vec<usize> = (0..spec.queries).map(|_| rng.below(BITS)).collect();
        steps.push(RecurrentStep {
            workload,
            queries,
            replacement,
        });
    }
    Ok(steps)
}

/// Literal ANF reference. Output per step is query-major with ceil(gates / 64) words
/// per query row; row `repeat * queries + position` holds that query's gate bits.
fn reference_trajectory<const BITS: usize>(
    initial: &Pvp6Bank<BITS>,
    steps: &[RecurrentStep<BITS>],
) -> Vec<Vec<u64>> {
    let mut monomials: Vec<Vec<u16>> = initial
        .gates()
        .iter()
        .map(|gate| gate.monomials().to_vec())
        .collect();
    let mut outputs = Vec::with_capacity(steps.len());
    for step in steps {
        if let Some(bank) = &step.replacement {
            monomials = bank
                .gates()
                .iter()
                .map(|gate| gate.monomials().to_vec())
                .collect();
        }
        let reuse = step.workload.reuse as usize;
        let words_per_query = monomials.len().div_ceil(64);
        let rows = step.queries.len() * reuse;
        let mut words = vec![0_u64; rows * words_per_query];
        for (gate, masks) in monomials.iter().enumerate() {
            for row in 0..rows {
                let query = step.queries[row % step.queries.len()];
                let value = masks.iter().fold(false, |acc, &mask| {
                    acc ^ ((usize::from(mask) & query) == usize::from(mask))
                });
                if value {
                    words[row * words_per_query + gate / 64] |= 1_u64 << (gate % 64);
                }
            }
        }
        outputs.push(words);
    }
    outputs
}

/// Runs `run` `TIMING_REPEATS` times; returns the last value and the fastest time.
fn best_of<T>(mut run: impl FnMut() -> T) -> (T, u128) {
    let mut best = u128::MAX;
    let mut last = None;
    for _ in 0..TIMING_REPEATS {
        let start = Instant::now();
        let value = black_box(run());
        best = best.min(start.elapsed().as_nanos());
        last = Some(value);
    }
    (last.expect("TIMING_REPEATS is nonzero"), best)
}

/// Returns a mismatch description, or None when the substituted trajectory is identical.
fn compare(
    case: &CaseSpec,
    reference: &[Vec<u64>],
    substituted: &Result<RecurrentTrace, Pvp6RecurrentError>,
) -> Option<String> {
    let trace = match substituted {
        Ok(trace) => trace,
        Err(error) => {
            return Some(format!(
                "case={} step=none kind=substituted_error detail={error:?}",
                case.id
            ))
        }
    };
    if trace.outputs.len() != reference.len() {
        return Some(format!(
            "case={} kind=length reference_steps={} substituted_steps={}",
            case.id,
            reference.len(),
            trace.outputs.len()
        ));
    }
    for (step, (want, got)) in reference.iter().zip(&trace.outputs).enumerate() {
        if want != got {
            let first = want.iter().zip(got).position(|(a, b)| a != b);
            return Some(format!(
                "case={} step={step} kind=state_output reference_words={} substituted_words={} first_differing_word={first:?}",
                case.id,
                want.len(),
                got.len()
            ));
        }
    }
    if reference.last().map(Vec::as_slice) != Some(trace.final_state.as_slice()) {
        return Some(format!("case={} kind=final_state", case.id));
    }
    None
}

fn run_typed<const BITS: usize>(spec: &CaseSpec) -> Result<CaseReport, String> {
    let mut rng = SplitMix64::new(spec.seed);
    let initial = random_bank::<BITS>(&mut rng, spec.gates, spec.density)?;
    let steps = random_steps::<BITS>(&mut rng, spec)?;
    let (reference, reference_ns) = best_of(|| reference_trajectory(&initial, &steps));
    let (substituted, substituted_ns) =
        best_of(|| pvp6_recurrent::execute(&initial, &steps, spec.steps));
    let mismatch = compare(spec, &reference, &substituted);
    Ok(CaseReport {
        identical: mismatch.is_none(),
        reference_ns,
        substituted_ns,
        mismatch,
    })
}

/// Runs every case, writing a TSV row per case. Returns the PASS line, or the
/// message for the first mismatch (its row is written first with identical=false).
fn run_sweep(cases: &[CaseSpec], out: &mut impl Write) -> Result<String, String> {
    let io = |e: std::io::Error| e.to_string();
    writeln!(
        out,
        "case\tbits\tgates\tdensity\tqueries\treuse\tsteps\tidentical\treference_ns\tsubstituted_ns"
    )
    .map_err(io)?;
    let mut total_steps = 0;
    for case in cases {
        let report = match case.bits {
            64 => run_typed::<64>(case),
            256 => run_typed::<256>(case),
            other => Err(format!("unsupported bits={other}")),
        }
        .map_err(|e| format!("case={} {e}", case.id))?;
        writeln!(
            out,
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            case.id,
            case.bits,
            case.gates,
            case.density,
            case.queries,
            case.reuse,
            case.steps,
            report.identical,
            report.reference_ns,
            report.substituted_ns
        )
        .map_err(io)?;
        if let Some(message) = report.mismatch {
            return Err(message);
        }
        total_steps += case.steps;
    }
    let pass = format!(
        "SML_PVP6_RECURRENT_CHECK_PASS cases={} steps={total_steps}",
        cases.len()
    );
    writeln!(out, "{pass}").map_err(io)?;
    Ok(pass)
}

fn main() -> ExitCode {
    let stdout = std::io::stdout();
    let mut lock = stdout.lock();
    match run_sweep(&SWEEP, &mut lock) {
        Ok(_) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("SML_PVP6_RECURRENT_CHECK_MISMATCH {message}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_sweep_is_identical_and_reports_pass() {
        // Covers 64-bit single-word, 65-gate multi-word and 256-bit domains.
        let small = [SWEEP[0], SWEEP[3], SWEEP[5]];
        let mut out = Vec::new();
        let pass = run_sweep(&small, &mut out).expect("small sweep must match");
        assert_eq!(pass, "SML_PVP6_RECURRENT_CHECK_PASS cases=3 steps=22");
        let text = String::from_utf8(out).expect("TSV is UTF-8");
        assert!(text.contains(&format!("{pass}\n")));
        assert!(text.contains("\ttrue\t"));
        assert!(!text.contains("\tfalse\t"));
    }
}

//! BDE-1 affine Boolean readout measurement, run outside the test harness.
//!
//! Reproduces the measurement that the library test
//! `boolean_delta_affine::tests::measured_affine_generalization_against_truth_table`
//! prints as `BDE1_AFFINE_MEASURE_V1`, using the same frozen TRAIN/HELDOUT
//! signatures, the same 20,000 inference calls and the same BDE-0 baseline.
//! Protocol: docs/research/BDE1_AFFINE_GENERALIZATION_PROTOCOL.md.
//!
//! Research-only. It evaluates one frozen synthetic affine family. It makes no
//! model-quality, superiority or speedup claim, and the timings are
//! observational on the machine that runs it. The protocol defines no sweep, so
//! the binary takes no arguments.
//!
//! Output: a `BDE1_AFFINE_PROTOCOL_V1` line, the `BDE1_AFFINE_MEASURE_V1` line,
//! and a `BDE1_AFFINE_WALL_V1` line with the wall time of the measurement in
//! nanoseconds. Errors go to stderr with exit code 1.

#![forbid(unsafe_code)]

use std::hint::black_box;
use std::process::ExitCode;
use std::time::Instant;

use sml_core::boolean_delta_affine::BooleanDeltaAffineLearner;
use sml_core::boolean_delta_engine::{BooleanDeltaBudget, BooleanDeltaEngine, BooleanDeltaLearner};
use sml_core::Wire;

const TRAIN: [usize; 5] = [0, 1, 2, 4, 8];
const HELDOUT: [usize; 11] = [3, 5, 6, 7, 9, 10, 11, 12, 13, 14, 15];
/// Protocol value: 20,000 inference calls per candidate.
const PROTOCOL_INFER_CALLS: usize = 20_000;

#[derive(Debug)]
struct Measurement {
    train_samples: usize,
    heldout_unseen_signatures: usize,
    heldout_covered: usize,
    heldout_errors: usize,
    vote_baseline_errors: usize,
    rank: usize,
    train_ns: u128,
    infer_samples: usize,
    infer_abstentions: usize,
    affine_ns: u128,
    vote_ns: u128,
    gate_evaluations: usize,
    pivot_capacity_bytes: usize,
}

fn inputs(bits: usize) -> [bool; 4] {
    [bits & 1 != 0, bits & 2 != 0, bits & 4 != 0, bits & 8 != 0]
}

fn label(bits: usize) -> bool {
    !((bits & 1 != 0) ^ (bits & 4 != 0))
}

fn engine() -> Result<BooleanDeltaEngine, String> {
    BooleanDeltaEngine::new(
        4,
        vec![],
        (0..4).map(Wire::Input).collect(),
        BooleanDeltaBudget {
            max_inputs: 4,
            max_gates: 0,
            max_edges: 0,
            max_outputs: 4,
        },
    )
    .map_err(|error| format!("BDE-0 engine construction failed: {error:?}"))
}

fn check(condition: bool, message: &str) -> Result<(), String> {
    if condition {
        Ok(())
    } else {
        Err(format!("measurement expectation failed: {message}"))
    }
}

/// Runs the library test's measurement with `infer_calls` inference calls per
/// candidate. The protocol value is `PROTOCOL_INFER_CALLS`.
fn measure(infer_calls: usize) -> Result<Measurement, String> {
    let mut affine = BooleanDeltaAffineLearner::new(engine()?, 4, 5)
        .map_err(|error| format!("affine learner construction failed: {error:?}"))?;
    let mut votes = BooleanDeltaLearner::new(engine()?, 4, 5)
        .map_err(|error| format!("baseline learner construction failed: {error:?}"))?;

    let start = Instant::now();
    for bits in TRAIN {
        affine
            .train(&inputs(bits), label(bits))
            .map_err(|error| format!("affine train failed for signature {bits}: {error:?}"))?;
    }
    let train_ns = start.elapsed().as_nanos();
    for bits in TRAIN {
        votes
            .train(&inputs(bits), label(bits))
            .map_err(|error| format!("baseline train failed for signature {bits}: {error:?}"))?;
    }

    let mut covered = 0;
    let mut errors = 0;
    let mut vote_errors = 0;
    for bits in HELDOUT {
        let (prediction, _) = affine
            .predict(&inputs(bits))
            .map_err(|error| format!("affine predict failed for signature {bits}: {error:?}"))?;
        covered += usize::from(prediction.is_some());
        errors += usize::from(prediction != Some(label(bits)));
        let (vote_prediction, _) = votes
            .predict(&inputs(bits))
            .map_err(|error| format!("baseline predict failed for signature {bits}: {error:?}"))?;
        vote_errors += usize::from(vote_prediction != label(bits));
    }
    check(
        covered == HELDOUT.len(),
        "every heldout signature is covered",
    )?;
    check(errors == 0, "affine learner has no heldout errors")?;
    check(vote_errors > 0, "vote baseline is imperfect on heldout")?;

    let mut abstentions = 0;
    let mut work = 0;
    let start = Instant::now();
    for index in 0..infer_calls {
        let bits = HELDOUT[index % HELDOUT.len()];
        let (prediction, delta) = affine
            .predict(&inputs(bits))
            .map_err(|error| format!("affine inference failed for signature {bits}: {error:?}"))?;
        abstentions += usize::from(black_box(prediction).is_none());
        work += delta.evaluated_gates;
    }
    let affine_ns = start.elapsed().as_nanos();

    let start = Instant::now();
    for index in 0..infer_calls {
        let bits = HELDOUT[index % HELDOUT.len()];
        let (prediction, _) = votes.predict(&inputs(bits)).map_err(|error| {
            format!("baseline inference failed for signature {bits}: {error:?}")
        })?;
        black_box(prediction);
    }
    let vote_ns = start.elapsed().as_nanos();
    check(
        abstentions == 0,
        "affine learner abstains on no heldout query",
    )?;

    Ok(Measurement {
        train_samples: TRAIN.len(),
        heldout_unseen_signatures: HELDOUT.len(),
        heldout_covered: covered,
        heldout_errors: errors,
        vote_baseline_errors: vote_errors,
        rank: affine.rank(),
        train_ns,
        infer_samples: infer_calls,
        infer_abstentions: abstentions,
        affine_ns,
        vote_ns,
        gate_evaluations: work,
        pivot_capacity_bytes: affine.pivot_capacity_bytes(),
    })
}

fn protocol_line() -> String {
    format!(
        "BDE1_AFFINE_PROTOCOL_V1 doc=docs/research/BDE1_AFFINE_GENERALIZATION_PROTOCOL.md \
         status=experimental_research_candidate hypothesis=affine_gf2_label_rule \
         max_feature_bits=4 max_examples=5 target=NOT(feature_0_XOR_feature_2) \
         train_signatures={} heldout_signatures={} baseline=BDE0_BooleanDeltaLearner \
         inference_calls={PROTOCOL_INFER_CALLS} randomness=none external_data=none \
         default_route_promotion=none model_quality=NOT_EVALUATED superiority_claim=none \
         timing=observational_not_speedup process_rss=not_measured \
         pkg_version={} arch={} os={} build={}",
        join(&TRAIN),
        join(&HELDOUT),
        env!("CARGO_PKG_VERSION"),
        std::env::consts::ARCH,
        std::env::consts::OS,
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        },
    )
}

fn join(values: &[usize]) -> String {
    values
        .iter()
        .map(usize::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

fn measure_line(m: &Measurement) -> String {
    format!(
        "BDE1_AFFINE_MEASURE_V1 train_samples={} heldout_unseen_signatures={} heldout_covered={} heldout_errors={} vote_baseline_errors={} rank={} train_ns={} infer_samples={} infer_abstentions={} affine_ns={} vote_ns={} gate_evaluations={} pivot_capacity_bytes={}",
        m.train_samples,
        m.heldout_unseen_signatures,
        m.heldout_covered,
        m.heldout_errors,
        m.vote_baseline_errors,
        m.rank,
        m.train_ns,
        m.infer_samples,
        m.infer_abstentions,
        m.affine_ns,
        m.vote_ns,
        m.gate_evaluations,
        m.pivot_capacity_bytes,
    )
}

fn main() -> ExitCode {
    if std::env::args_os().len() > 1 {
        eprintln!(
            "sml-bde1-affine-measure: takes no arguments (the BDE-1 protocol defines no sweep)"
        );
        return ExitCode::from(1);
    }
    println!("{}", protocol_line());
    let start = Instant::now();
    let result = measure(PROTOCOL_INFER_CALLS);
    let wall_ns = start.elapsed().as_nanos();
    match result {
        Ok(measurement) => {
            println!("{}", measure_line(&measurement));
            println!("BDE1_AFFINE_WALL_V1 wall_ns={wall_ns}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("sml-bde1-affine-measure: {message}");
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_run_matches_library_expectations() {
        // 110 = 10 full passes over the 11 heldout signatures; the protocol
        // count is only needed for the real run, and the expectations below
        // hold at any call count.
        let m = measure(110).expect("measurement succeeds");
        assert_eq!(m.train_samples, 5);
        assert_eq!(m.heldout_unseen_signatures, 11);
        assert_eq!(m.heldout_covered, 11);
        assert_eq!(m.heldout_errors, 0);
        assert!(m.vote_baseline_errors > 0);
        assert_eq!(m.rank, 5);
        assert_eq!(m.infer_samples, 110);
        assert_eq!(m.infer_abstentions, 0);
        assert!(m.pivot_capacity_bytes > 0);
    }

    #[test]
    fn measure_line_has_library_prefix_and_fields() {
        let m = measure(11).expect("measurement succeeds");
        let line = measure_line(&m);
        assert!(line.starts_with("BDE1_AFFINE_MEASURE_V1 train_samples=5 heldout_unseen_signatures=11 heldout_covered=11 heldout_errors=0 "));
        assert!(line.contains(" rank=5 "));
        assert!(line.contains(" infer_abstentions=0 "));
    }

    #[test]
    fn protocol_line_carries_caveats() {
        let line = protocol_line();
        assert!(line.starts_with("BDE1_AFFINE_PROTOCOL_V1 "));
        assert!(line.contains("train_signatures=0,1,2,4,8 "));
        assert!(line.contains("heldout_signatures=3,5,6,7,9,10,11,12,13,14,15 "));
        assert!(line.contains("inference_calls=20000 "));
        assert!(line.contains("model_quality=NOT_EVALUATED "));
        assert!(line.contains("superiority_claim=none "));
    }
}

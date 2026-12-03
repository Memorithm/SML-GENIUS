//! SML-BCD/14: offline study of topology-signature transfer.
//! Deliberately does not select a runtime backend: aggregate signatures can
//! collide, and even matched shapes can have different physical costs.

use crate::anf_local::{LocalAnfNetwork, LOCAL_ANF_MAX_FAN_IN};
use crate::boolean_causal_dispatch::{TimingPair, REPEATS};
use crate::boolean_causal_intervention::{validate, InterventionError};
use crate::boolean_causal_packed::SOURCES_PER_BATCH;
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_SAMPLES: usize = 4096;
const BINS: usize = LOCAL_ANF_MAX_FAN_IN + 1;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Signature {
    pub width: usize,
    pub horizon: usize,
    pub sources: usize,
    pub batches: usize,
    pub fan_in_histogram: [usize; BINS],
    pub monomial_degree_histogram: [usize; BINS],
    pub readout_fan_in: usize,
    pub readout_terms: usize,
    pub functional_state_edges: usize,
    pub functional_input_edges: usize,
    pub recurrent_self_edges: usize,
    pub recurrent_index_distance: usize,
}

pub fn signature(
    network: &LocalAnfNetwork,
    initial: &[bool],
    inputs: &[bool],
    sources: &[usize],
    logical_budget: u64,
) -> Result<Signature, InterventionError> {
    validate(network, initial, inputs, sources, logical_budget)?;
    let width = network.state_bits();
    let mut result = Signature {
        width,
        horizon: inputs.len(),
        sources: sources.len(),
        batches: sources.len().div_ceil(SOURCES_PER_BATCH),
        fan_in_histogram: [0; BINS],
        monomial_degree_histogram: [0; BINS],
        readout_fan_in: network.readout().fan_in(),
        readout_terms: network.readout().nonzero_monomials(),
        functional_state_edges: 0,
        functional_input_edges: 0,
        recurrent_self_edges: 0,
        recurrent_index_distance: 0,
    };
    for (target, gate) in network
        .gates()
        .iter()
        .chain(core::iter::once(network.readout()))
        .enumerate()
    {
        result.fan_in_histogram[gate.fan_in()] += 1;
        let mut support = 0;
        for mask in 0..gate.monomial_count() {
            if gate.coefficient(mask) {
                result.monomial_degree_histogram[mask.count_ones() as usize] += 1;
                support |= mask;
            }
        }
        for (i, &source) in gate.inputs().iter().enumerate() {
            if support & (1 << i) == 0 {
                continue;
            }
            if source < width {
                result.functional_state_edges += 1;
                // The readout is not a recurrent state gate.
                if target < width {
                    result.recurrent_self_edges += usize::from(source == target);
                    result.recurrent_index_distance += source.abs_diff(target);
                }
            } else {
                result.functional_input_edges += 1;
            }
        }
    }
    Ok(result)
}

/// Family identifies a complete topology family, not a row or context.
/// Caller owns the independent-family split and the host/timing provenance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sample {
    pub family: u64,
    pub signature: Signature,
    pub pairs: [TimingPair; REPEATS],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuditError {
    PanelSize,
    FamilyLeakage { family: u64 },
    InvalidTiming,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct TransferReport {
    pub held_out: usize,
    pub eligible: usize,
    pub packed_recommended: usize,
    pub false_admissions: usize,
    pub missed_opportunities: usize,
    pub abstentions: usize,
}

fn passes(pairs: &[TimingPair; REPEATS]) -> Result<bool, AuditError> {
    let mut wins = 0;
    for pair in pairs {
        if pair.scalar_ns == 0 || pair.packed_ns == 0 {
            return Err(AuditError::InvalidTiming);
        }
        if u128::from(pair.packed_ns) * 10 <= u128::from(pair.scalar_ns) * 9 {
            wins += 1;
        }
    }
    Ok(wins >= 6)
}

#[derive(Default)]
struct Evidence {
    families: BTreeSet<u64>,
    failures: usize,
}

/// Freeze a conservative recommendation from TRAIN only. A matching
/// signature needs at least two training families and no margin failure.
/// Evaluate the rule on entirely different held-out families. A false
/// admission is a recommendation whose held-out timing fails the margin,
/// not a functional error. Do not deploy the resulting rule automatically.
pub fn audit_transfer(
    train: &[Sample],
    held_out: &[Sample],
) -> Result<TransferReport, AuditError> {
    if train.is_empty()
        || held_out.is_empty()
        || train.len() > MAX_SAMPLES
        || held_out.len() > MAX_SAMPLES
    {
        return Err(AuditError::PanelSize);
    }
    let train_families: BTreeSet<_> = train.iter().map(|sample| sample.family).collect();
    for sample in held_out {
        if train_families.contains(&sample.family) {
            return Err(AuditError::FamilyLeakage {
                family: sample.family,
            });
        }
    }
    let mut evidence = BTreeMap::<&Signature, Evidence>::new();
    for sample in train {
        let entry = evidence.entry(&sample.signature).or_default();
        entry.families.insert(sample.family);
        entry.failures += usize::from(!passes(&sample.pairs)?);
    }

    let mut report = TransferReport {
        held_out: held_out.len(),
        ..TransferReport::default()
    };
    for sample in held_out {
        let actual = passes(&sample.pairs)?;
        let matching = evidence.get(&sample.signature);
        if matching.is_some_and(|entry| entry.families.len() >= 2) {
            report.eligible += 1;
        }
        let recommended =
            matching.is_some_and(|entry| entry.families.len() >= 2 && entry.failures == 0);
        if recommended {
            report.packed_recommended += 1;
            report.false_admissions += usize::from(!actual);
        } else {
            report.abstentions += 1;
            report.missed_opportunities += usize::from(actual);
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anf_local::LocalAnfGate;

    fn fixture() -> LocalAnfNetwork {
        // State 0 depends on itself, not its wired input.
        // State 1 depends on state 0 and the external input.
        let a =
            LocalAnfGate::from_truth_table(vec![0, 2], &[false, true, false, true], 3).unwrap();
        let b =
            LocalAnfGate::from_truth_table(vec![0, 2], &[false, false, false, true], 3).unwrap();
        let readout = LocalAnfGate::from_truth_table(vec![1], &[false, true], 3).unwrap();
        LocalAnfNetwork::new(2, vec![a, b], readout).unwrap()
    }

    fn key() -> Signature {
        signature(&fixture(), &[false; 2], &[true; 3], &[0, 1], 27).unwrap()
    }

    fn sample(family: u64, fast: bool) -> Sample {
        Sample {
            family,
            signature: key(),
            pairs: [TimingPair {
                scalar_ns: 100,
                packed_ns: if fast { 90 } else { 100 },
            }; REPEATS],
        }
    }

    #[test]
    fn exact_feature_counts_and_workload_shape() {
        let key = key();
        assert_eq!(key.width, 2);
        assert_eq!(key.horizon, 3);
        assert_eq!(key.sources, 2);
        assert_eq!(key.batches, 1);
        assert_eq!(key.fan_in_histogram[1], 1);
        assert_eq!(key.fan_in_histogram[2], 2);
        assert_eq!(key.monomial_degree_histogram[1], 2);
        assert_eq!(key.monomial_degree_histogram[2], 1);
        assert_eq!(key.functional_state_edges, 3);
        assert_eq!(key.functional_input_edges, 1);
        assert_eq!(key.recurrent_self_edges, 1);
        assert_eq!(key.recurrent_index_distance, 1);
    }

    #[test]
    fn audit_detects_transfer_failure_without_hiding_abstention() {
        let train = [sample(1, true), sample(2, true)];
        let mut novel = sample(5, true);
        novel.signature.horizon = 4;
        let report =
            audit_transfer(&train, &[sample(3, true), sample(4, false), novel]).unwrap();
        assert_eq!(report.held_out, 3);
        assert_eq!(report.eligible, 2);
        assert_eq!(report.packed_recommended, 2);
        assert_eq!(report.false_admissions, 1);
        assert_eq!(report.abstentions, 1);
        assert_eq!(report.missed_opportunities, 1);
    }

    #[test]
    fn repeated_family_is_not_independent_and_leakage_fails() {
        let repeated = [sample(1, true), sample(1, true)];
        let report = audit_transfer(&repeated, &[sample(3, true)]).unwrap();
        assert_eq!(report.packed_recommended, 0);
        let contradictory = [sample(1, true), sample(2, false)];
        let report = audit_transfer(&contradictory, &[sample(3, true)]).unwrap();
        assert_eq!(report.eligible, 1);
        assert_eq!(report.abstentions, 1);
        assert_eq!(
            audit_transfer(&repeated, &[sample(1, true)]),
            Err(AuditError::FamilyLeakage { family: 1 })
        );
    }
}

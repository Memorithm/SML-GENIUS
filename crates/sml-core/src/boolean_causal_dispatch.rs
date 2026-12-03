//! SML-BCD/13: explicit measured-cost dispatch for frozen native circuits.
//! Calibration is offline and paired; runtime never times both backends.
//! No calibrated profile means scalar fallback, not an extrapolated speedup.

use crate::anf_local::LocalAnfNetwork;
use crate::boolean_causal_intervention::{
    intervene, validate, InterventionError, InterventionReport,
};
use crate::boolean_causal_packed::intervene_packed;

pub const REPEATS: usize = 7;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    Scalar,
    Packed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    NoProfile,
    ProfileMismatch,
    InsufficientMargin,
    MeasuredPackedAdvantage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimingPair {
    pub scalar_ns: u64,
    pub packed_ns: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalibrationError {
    Intervention(InterventionError),
    InvalidTiming { index: usize },
}

impl From<InterventionError> for CalibrationError {
    fn from(error: InterventionError) -> Self {
        Self::Intervention(error)
    }
}

/// A host-local profile, bound to the exact frozen circuit and workload.
/// Timing evidence is supplied by the offline paired measurement caller;
/// this type does not establish its provenance or freshness.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    network: LocalAnfNetwork,
    initial: Vec<bool>,
    inputs: Vec<bool>,
    sources: Vec<usize>,
    margin_wins: usize,
}

impl Profile {
    /// Require six of seven paired observations to show at least ten
    /// percent less packed elapsed time. The margin is a conservative
    /// engineering policy, not a statistical confidence interval.
    pub fn from_pairs(
        network: &LocalAnfNetwork,
        initial: &[bool],
        inputs: &[bool],
        sources: &[usize],
        logical_budget: u64,
        pairs: &[TimingPair; REPEATS],
    ) -> Result<Self, CalibrationError> {
        validate(network, initial, inputs, sources, logical_budget)?;
        let mut margin_wins = 0;
        for (index, pair) in pairs.iter().enumerate() {
            if pair.scalar_ns == 0 || pair.packed_ns == 0 {
                return Err(CalibrationError::InvalidTiming { index });
            }
            if u128::from(pair.packed_ns) * 10 <= u128::from(pair.scalar_ns) * 9 {
                margin_wins += 1;
            }
        }
        Ok(Self {
            network: network.clone(),
            initial: initial.to_vec(),
            inputs: inputs.to_vec(),
            sources: sources.to_vec(),
            margin_wins,
        })
    }

    pub fn margin_wins(&self) -> usize {
        self.margin_wins
    }

    fn matches(
        &self,
        network: &LocalAnfNetwork,
        initial: &[bool],
        inputs: &[bool],
        sources: &[usize],
    ) -> bool {
        &self.network == network
            && self.initial == initial
            && self.inputs == inputs
            && self.sources == sources
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DispatchReport {
    pub backend: Backend,
    pub reason: Reason,
    pub logical: InterventionReport,
    /// Backend gate invocations, not comparable CPU instruction counts.
    pub backend_gate_calls: u64,
}

pub fn intervene_adaptive(
    network: &LocalAnfNetwork,
    initial: &[bool],
    inputs: &[bool],
    sources: &[usize],
    logical_budget: u64,
    profile: Option<&Profile>,
) -> Result<DispatchReport, InterventionError> {
    let (backend, reason) = match profile {
        None => (Backend::Scalar, Reason::NoProfile),
        Some(p) if !p.matches(network, initial, inputs, sources) => {
            (Backend::Scalar, Reason::ProfileMismatch)
        }
        Some(p) if p.margin_wins < 6 => (Backend::Scalar, Reason::InsufficientMargin),
        Some(_) => (Backend::Packed, Reason::MeasuredPackedAdvantage),
    };
    let (logical, backend_gate_calls) = match backend {
        Backend::Scalar => {
            let report = intervene(network, initial, inputs, sources, logical_budget)?;
            let calls = report.gate_evaluations;
            (report, calls)
        }
        Backend::Packed => {
            let report = intervene_packed(network, initial, inputs, sources, logical_budget)?;
            (report.logical, report.word_gate_evaluations)
        }
    };
    Ok(DispatchReport {
        backend,
        reason,
        logical,
        backend_gate_calls,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anf_local::LocalAnfGate;

    fn fixture() -> LocalAnfNetwork {
        let gate =
            LocalAnfGate::from_truth_table(vec![0, 1], &[false, true, true, false], 2).unwrap();
        let readout = LocalAnfGate::from_truth_table(vec![0], &[false, true], 2).unwrap();
        LocalAnfNetwork::new(1, vec![gate], readout).unwrap()
    }

    const FAST: TimingPair = TimingPair {
        scalar_ns: 100,
        packed_ns: 90,
    };
    const SLOW: TimingPair = TimingPair {
        scalar_ns: 100,
        packed_ns: 91,
    };

    #[test]
    fn exact_report_and_conservative_fallbacks() {
        let network = fixture();
        let initial = [false];
        let inputs = [true, false, true];
        let sources = [0];
        let mut pairs = [FAST; REPEATS];
        pairs[0] = SLOW;
        let profile =
            Profile::from_pairs(&network, &initial, &inputs, &sources, 12, &pairs).unwrap();
        assert_eq!(profile.margin_wins(), 6);
        let packed =
            intervene_adaptive(&network, &initial, &inputs, &sources, 12, Some(&profile))
                .unwrap();
        let scalar =
            intervene_adaptive(&network, &initial, &inputs, &sources, 12, None).unwrap();
        assert_eq!(packed.backend, Backend::Packed);
        assert_eq!(packed.reason, Reason::MeasuredPackedAdvantage);
        assert_eq!(scalar.reason, Reason::NoProfile);
        assert_eq!(packed.logical, scalar.logical);
        assert_eq!(packed.backend_gate_calls, 6);
        assert_eq!(scalar.backend_gate_calls, 12);

        pairs[1] = SLOW;
        let weak =
            Profile::from_pairs(&network, &initial, &inputs, &sources, 12, &pairs).unwrap();
        let rejected =
            intervene_adaptive(&network, &initial, &inputs, &sources, 12, Some(&weak)).unwrap();
        assert_eq!(rejected.backend, Backend::Scalar);
        assert_eq!(rejected.reason, Reason::InsufficientMargin);
        assert_eq!(rejected.logical, scalar.logical);
    }

    #[test]
    fn profile_cannot_transfer_to_a_changed_workload_or_circuit() {
        let network = fixture();
        let profile =
            Profile::from_pairs(&network, &[false], &[true], &[0], 4, &[FAST; REPEATS])
                .unwrap();
        let mut modified = network.clone();
        modified.gates_mut()[0].flip(0);
        for (candidate, initial, inputs) in [
            (&modified, &[false][..], &[true][..]),
            (&network, &[true][..], &[true][..]),
            (&network, &[false][..], &[false][..]),
        ] {
            let report =
                intervene_adaptive(candidate, initial, inputs, &[0], 4, Some(&profile))
                    .unwrap();
            assert_eq!(report.reason, Reason::ProfileMismatch);
            assert_eq!(
                report.logical,
                intervene(candidate, initial, inputs, &[0], 4).unwrap()
            );
        }
        assert_eq!(
            intervene_adaptive(&network, &[false], &[true], &[0], 3, Some(&profile)),
            Err(InterventionError::Budget)
        );
    }

    #[test]
    fn invalid_timing_is_rejected() {
        let mut pairs = [FAST; REPEATS];
        pairs[2].packed_ns = 0;
        assert_eq!(
            Profile::from_pairs(&fixture(), &[false], &[true], &[0], 4, &pairs),
            Err(CalibrationError::InvalidTiming { index: 2 })
        );
    }
}

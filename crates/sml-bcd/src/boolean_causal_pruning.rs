//! SML-BCD/5: certified reduction of globally irrelevant local gate inputs.
//! The returned network is a separate frozen artifact, never a live mutation.
//! Constant gates retain one dummy input because the native ABI requires it.

use crate::boolean_causal_intervention::MAX_STATE_BITS;
use sml_core::anf_local::{LocalAnfError, LocalAnfGate, LocalAnfNetwork};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PruningError {
    Width,
    Native(LocalAnfError),
    Equivalence { address: usize },
}

impl From<LocalAnfError> for PruningError {
    fn from(error: LocalAnfError) -> Self {
        Self::Native(error)
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Cost {
    pub input_reads: usize,
    pub coefficient_bits: usize,
    /// Packed u64 coefficient payload, excluding Vec metadata and wiring.
    pub coefficient_words: usize,
}

impl Cost {
    fn add_gate(&mut self, gate: &LocalAnfGate) {
        self.input_reads += gate.fan_in();
        self.coefficient_bits += gate.monomial_count();
        self.coefficient_words += gate.monomial_count().div_ceil(64);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PruningReport {
    pub network: LocalAnfNetwork,
    pub before: Cost,
    pub after: Cost,
    pub checked_addresses: usize,
    pub reduced_gates: usize,
    pub constant_gates: usize,
}

fn project(address: usize, kept: &[usize]) -> usize {
    kept.iter().enumerate().fold(0, |result, (i, &old)| {
        result | (((address >> old) & 1) << i)
    })
}

fn expand(address: usize, kept: &[usize]) -> usize {
    kept.iter().enumerate().fold(0, |result, (i, &old)| {
        result | (((address >> i) & 1) << old)
    })
}

fn reduce(gate: &LocalAnfGate, width: usize) -> Result<(LocalAnfGate, usize, bool), PruningError> {
    let old = gate.truth_table();
    let mut support = 0;
    for m in 1..gate.monomial_count() {
        if gate.coefficient(m) {
            support |= m;
        }
    }
    let constant = support == 0;
    let mut kept: Vec<_> = (0..gate.fan_in())
        .filter(|&i| support & (1 << i) != 0)
        .collect();
    if constant {
        kept.push(0);
    }
    let inputs = kept.iter().map(|&i| gate.inputs()[i]).collect();
    let reduced_table: Vec<_> = (0..1 << kept.len())
        .map(|address| old[expand(address, &kept)])
        .collect();
    let reduced = LocalAnfGate::from_truth_table(inputs, &reduced_table, width)?;

    // Verify the actual reconstructed native gate, not just projected labels.
    let actual = reduced.truth_table();
    for (address, &expected) in old.iter().enumerate() {
        if actual[project(address, &kept)] != expected {
            return Err(PruningError::Equivalence { address });
        }
    }
    Ok((reduced, old.len(), constant))
}

/// Certify all state gates and the readout, preserving source indices,
/// state dimensions, and synchronous transition semantics.
pub fn prune(network: &LocalAnfNetwork) -> Result<PruningReport, PruningError> {
    if network.state_bits() > MAX_STATE_BITS || network.input_bits() > MAX_STATE_BITS {
        return Err(PruningError::Width);
    }
    let width = network.source_width();
    let mut before = Cost::default();
    let mut after = Cost::default();
    let mut checked_addresses = 0;
    let mut reduced_gates = 0;
    let mut constant_gates = 0;
    let mut gates = Vec::with_capacity(network.state_bits() + 1);
    for gate in network
        .gates()
        .iter()
        .chain(core::iter::once(network.readout()))
    {
        let (reduced, checked, constant) = reduce(gate, width)?;
        before.add_gate(gate);
        after.add_gate(&reduced);
        checked_addresses += checked;
        reduced_gates += usize::from(reduced.fan_in() < gate.fan_in());
        constant_gates += usize::from(constant);
        gates.push(reduced);
    }
    let readout = gates.pop().ok_or(PruningError::Width)?;
    let network = LocalAnfNetwork::with_input_bits(
        network.state_bits(),
        network.input_bits(),
        gates,
        readout,
    )?;
    Ok(PruningReport {
        network,
        before,
        after,
        checked_addresses,
        reduced_gates,
        constant_gates,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exhaustive_three_input_reduction_preserves_native_evaluation() {
        for truth in 0_u16..256 {
            let table: Vec<_> = (0..8).map(|a| truth & (1 << a) != 0).collect();
            // Non-canonical global coordinate order exercises local remapping.
            let gate = LocalAnfGate::from_truth_table(vec![2, 0, 1], &table, 3).unwrap();
            let (reduced, checked, _) = reduce(&gate, 3).unwrap();
            assert_eq!(checked, 8);
            for address in 0..8 {
                let source: Vec<_> = (0..3).map(|i| address & (1 << i) != 0).collect();
                assert_eq!(gate.evaluate(&source), reduced.evaluate(&source));
            }
        }
    }

    #[test]
    fn packed_storage_and_recurrent_equivalence() {
        // Seven recurrent bits and one input. All eight coordinates wired.
        // Each gate actually depends on a single state bit and the input.
        let table: Vec<_> = (0..256).map(|a| (a & 1 != 0) ^ (a & 128 != 0)).collect();
        let gate = LocalAnfGate::from_truth_table((0..8).collect(), &table, 8).unwrap();
        let readout = LocalAnfGate::from_truth_table(vec![0, 1], &[true; 4], 8).unwrap();
        let network = LocalAnfNetwork::new(7, vec![gate; 7], readout).unwrap();
        let report = prune(&network).unwrap();
        assert_eq!(report.reduced_gates, 8);
        assert_eq!(report.constant_gates, 1);
        assert_eq!(report.checked_addresses, 7 * 256 + 4);
        assert_eq!(report.before.coefficient_bits, 7 * 256 + 4);
        assert_eq!(report.after.coefficient_bits, 7 * 4 + 2);
        assert_eq!(report.before.coefficient_words, 29);
        assert_eq!(report.after.coefficient_words, 8);
        assert_eq!(report.before.input_reads, 58);
        assert_eq!(report.after.input_reads, 15);
        for address in 0..128 {
            let initial: Vec<_> = (0..7).map(|i| address & (1 << i) != 0).collect();
            let mut a = initial.clone();
            let mut b = initial;
            for x in [false, true, true, false] {
                let (next_a, y_a) = network.step(&a, x);
                let (next_b, y_b) = report.network.step(&b, x);
                assert_eq!(next_a, next_b);
                assert_eq!(y_a, y_b);
                a = next_a;
                b = next_b;
            }
        }
        let second = prune(&report.network).unwrap();
        assert_eq!(second.network, report.network);
        assert_eq!(second.reduced_gates, 0);
    }

    #[test]
    fn multi_input_native_lane_parity() {
        let gate = LocalAnfGate::from_truth_table(
            vec![0, 1, 2],
            &[false, false, false, false, true, true, true, true],
            3,
        )
        .unwrap();
        let network = LocalAnfNetwork::with_input_bits(1, 2, vec![gate.clone()], gate).unwrap();
        let reduced = prune(&network).unwrap().network;
        let mut a = [
            0x5555_5555_5555_5555,
            0x3333_3333_3333_3333,
            0xf0f0_f0f0_f0f0_f0f0,
        ];
        let mut b = a;
        let mut next = [0];
        let mut scratch = [0; 8];
        network.step_lanes(&mut a, &mut next, &mut scratch);
        reduced.step_lanes(&mut b, &mut next, &mut scratch);
        assert_eq!(a, b);
        assert_eq!(reduced.gates()[0].inputs(), &[2]);
    }
}

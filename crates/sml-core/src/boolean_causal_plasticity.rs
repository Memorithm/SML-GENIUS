//! SML-BCD/6: separate full training capacity from frozen serving topology.
//! Coefficient updates are staged and explicitly committed, never learned
//! from validation labels here. Pruning must not erase future trainability.

use crate::anf_local::LocalAnfNetwork;
use crate::boolean_causal_pruning::{prune, Cost, PruningError, PruningReport};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlasticityError {
    Pruning(PruningError),
    GenerationOverflow,
    Stale,
    WiringChanged,
}

impl From<PruningError> for PlasticityError {
    fn from(error: PruningError) -> Self {
        Self::Pruning(error)
    }
}

/// A complete original training network and its separately certified serving
/// artifact. No coefficient or wiring is removed from the training network.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlasticityState {
    generation: u64,
    training: LocalAnfNetwork,
    serving: PruningReport,
}

/// Private fields prevent bypassing the certificate or base identity checks.
#[derive(Debug, Clone)]
pub struct Proposal {
    generation: u64,
    base: LocalAnfNetwork,
    candidate: LocalAnfNetwork,
    serving: PruningReport,
}

fn same_wiring(a: &LocalAnfNetwork, b: &LocalAnfNetwork) -> bool {
    a.state_bits() == b.state_bits()
        && a.input_bits() == b.input_bits()
        && a.gates()
            .iter()
            .zip(b.gates())
            .all(|(x, y)| x.inputs() == y.inputs())
        && a.readout().inputs() == b.readout().inputs()
}

impl PlasticityState {
    pub fn new(training: LocalAnfNetwork) -> Result<Self, PlasticityError> {
        let serving = prune(&training)?;
        Ok(Self {
            generation: 0,
            training,
            serving,
        })
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn training(&self) -> &LocalAnfNetwork {
        &self.training
    }

    pub fn serving(&self) -> &LocalAnfNetwork {
        &self.serving.network
    }

    pub fn costs(&self) -> (Cost, Cost) {
        (self.serving.before, self.serving.after)
    }

    /// The caller supplies a coefficient-only training candidate. This is
    /// mechanical qualification, not evidence that learning improved quality.
    pub fn stage(&self, candidate: LocalAnfNetwork) -> Result<Proposal, PlasticityError> {
        if !same_wiring(&self.training, &candidate) {
            return Err(PlasticityError::WiringChanged);
        }
        let serving = prune(&candidate)?;
        Ok(Proposal {
            generation: self.generation,
            base: self.training.clone(),
            candidate,
            serving,
        })
    }

    /// Commit only a proposal for the exact current training artifact and
    /// generation. Caller owns independent quality acceptance. An error
    /// leaves both original networks and generation unchanged.
    pub fn commit(&mut self, proposal: Proposal) -> Result<(), PlasticityError> {
        if proposal.generation != self.generation || proposal.base != self.training {
            return Err(PlasticityError::Stale);
        }
        let generation = self
            .generation
            .checked_add(1)
            .ok_or(PlasticityError::GenerationOverflow)?;
        self.training = proposal.candidate;
        self.serving = proposal.serving;
        self.generation = generation;
        Ok(())
    }
}

impl Proposal {
    pub fn training(&self) -> &LocalAnfNetwork {
        &self.candidate
    }

    pub fn serving(&self) -> &LocalAnfNetwork {
        &self.serving.network
    }

    pub fn costs(&self) -> (Cost, Cost) {
        (self.serving.before, self.serving.after)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anf_local::LocalAnfGate;

    fn original() -> LocalAnfNetwork {
        // s'=s, x is wired but currently absent from the ANF.
        let gate = LocalAnfGate::from_truth_table(
            vec![0, 1],
            &[false, true, false, true],
            2,
        )
        .unwrap();
        let readout = LocalAnfGate::from_truth_table(vec![0], &[false, true], 2).unwrap();
        LocalAnfNetwork::new(1, vec![gate], readout).unwrap()
    }

    #[test]
    fn dormant_input_can_be_reactivated_and_removed_again() {
        let mut state = PlasticityState::new(original()).unwrap();
        assert_eq!(state.training().gates()[0].inputs(), &[0, 1]);
        assert_eq!(state.serving().gates()[0].inputs(), &[0]);
        let mut candidate = state.training().clone();
        candidate.gates_mut()[0].flip(2);
        let proposal = state.stage(candidate).unwrap();
        assert_eq!(state.generation(), 0);
        assert_eq!(state.serving().gates()[0].inputs(), &[0]);
        assert_eq!(proposal.serving().gates()[0].inputs(), &[0, 1]);
        state.commit(proposal).unwrap();
        assert_eq!(state.generation(), 1);
        assert_eq!(state.serving().step(&[false], true), (vec![true], true));
        assert_eq!(
            state.training().step(&[false], true),
            state.serving().step(&[false], true)
        );
        let mut candidate = state.training().clone();
        candidate.gates_mut()[0].flip(2);
        let proposal = state.stage(candidate).unwrap();
        state.commit(proposal).unwrap();
        assert_eq!(state.generation(), 2);
        assert_eq!(state.training(), &original());
        assert_eq!(state.serving().gates()[0].inputs(), &[0]);
    }

    #[test]
    fn stale_and_rewired_proposals_fail_without_mutation() {
        let mut state = PlasticityState::new(original()).unwrap();
        let stale = state.stage(original()).unwrap();
        let mut candidate = original();
        candidate.gates_mut()[0].flip(2);
        let update = state.stage(candidate).unwrap();
        state.commit(update).unwrap();
        let snapshot = state.clone();
        assert_eq!(state.commit(stale), Err(PlasticityError::Stale));
        assert_eq!(state, snapshot);
        let reduced = prune(&original()).unwrap().network;
        assert!(matches!(
            state.stage(reduced),
            Err(PlasticityError::WiringChanged)
        ));
        assert_eq!(state, snapshot);
    }

    #[test]
    fn equal_generation_different_base_cannot_commit() {
        let first = PlasticityState::new(original()).unwrap();
        let proposal = first.stage(original()).unwrap();
        let mut different = original();
        different.gates_mut()[0].flip(2);
        let mut second = PlasticityState::new(different).unwrap();
        let before = second.clone();
        assert_eq!(second.commit(proposal), Err(PlasticityError::Stale));
        assert_eq!(second, before);
    }
}

//! QWL-07B4 — selection of *additional* mechanisms with the native SML
//! Mixture-of-Routers (`sml_core::mor::MixtureOfRouters`) driven by SBG
//! features of the hidden state.
//!
//! The Qwen4 MoE router is never replaced or modified: the selector only
//! decides which of the caller's additive residual modules (or none) to
//! apply. Page 0 is reserved for "no correction" and is always proposed, so
//! the selector can abstain.
//!
//! Two routers feed MOR:
//!
//! * `ambiguity` — confidence = 1 − ambiguous fraction of the SBG state; it
//!   proposes page 0 strongly when the state is ambiguous;
//! * `route-table` — a per-bucket (SBG route prefix) table of mechanism
//!   scores fitted on development examples only.

use std::collections::BTreeMap;

use sml_core::{
    mor::{ExpertProposal, MixtureOfRouters, MorPolicy, PreviousRoute, RouterId, RouterInput},
    semantic::SemanticState,
    PageId,
};

/// Page id reserved for "apply nothing".
pub const ABSTAIN: PageId = PageId(0);

/// MOR-driven selector of additional mechanisms.
#[derive(Debug, Clone)]
pub struct MechanismSelector<const BITS: usize> {
    mechanisms: u32,
    route_bits: usize,
    mor: MixtureOfRouters,
    /// bucket -> per-page win counts (index 0 = abstain).
    table: BTreeMap<u16, Vec<u32>>,
    previous: PreviousRoute,
}

impl<const BITS: usize> MechanismSelector<BITS> {
    /// `mechanisms` additional modules are pages `1..=mechanisms`.
    pub fn new(mechanisms: u32, route_bits: usize) -> Result<Self, SelectorError> {
        if mechanisms == 0 || route_bits == 0 || route_bits > 16 || route_bits > BITS {
            return Err(SelectorError::Geometry);
        }
        let policy = MorPolicy {
            max_experts: 1,
            ..MorPolicy::default()
        };
        Ok(Self {
            mechanisms,
            route_bits,
            mor: MixtureOfRouters::new(policy).map_err(|_| SelectorError::Mor)?,
            table: BTreeMap::new(),
            previous: PreviousRoute::default(),
        })
    }

    fn bucket(&self, state: &SemanticState<BITS>) -> u16 {
        let mask = if self.route_bits == 16 {
            u16::MAX
        } else {
            (1_u16 << self.route_bits) - 1
        };
        (state.routing.words()[0] as u16) & mask
    }

    /// Records that `best` (0 = abstain) was the best page for this state.
    /// Development data only.
    pub fn observe(
        &mut self,
        state: &SemanticState<BITS>,
        best: PageId,
    ) -> Result<(), SelectorError> {
        if best.0 > self.mechanisms {
            return Err(SelectorError::UnknownPage);
        }
        let b = self.bucket(state);
        let n = self.mechanisms as usize + 1;
        self.table.entry(b).or_insert_with(|| vec![0; n])[best.0 as usize] += 1;
        Ok(())
    }

    /// Selects one page (possibly [`ABSTAIN`]) for this state.
    pub fn select(&mut self, state: &SemanticState<BITS>) -> Result<PageId, SelectorError> {
        let ambiguous = state.ambiguity.count_ones();
        let resolved_ppm =
            ((BITS as u64 - ambiguous.min(BITS as u64)) * 1_000_000 / BITS as u64) as u32;
        let ambiguity_router = RouterInput {
            router_id: RouterId(1),
            affinity_ppm: 1_000_000 - resolved_ppm / 2,
            reliability_ppm: 800_000,
            confidence_ppm: 1_000_000 - resolved_ppm,
            balance_bias_ppm: 0,
            proposals: vec![ExpertProposal {
                page_id: ABSTAIN,
                score_ppm: 1_000_000 - resolved_ppm,
            }],
        };
        let n = self.mechanisms as usize + 1;
        let counts = self
            .table
            .get(&self.bucket(state))
            .cloned()
            .unwrap_or_else(|| {
                let mut v = vec![0; n];
                v[0] = 1; // unseen bucket: abstain
                v
            });
        let total: u64 = counts.iter().map(|&c| u64::from(c)).sum::<u64>().max(1);
        let proposals = counts
            .iter()
            .enumerate()
            .map(|(page, &c)| ExpertProposal {
                page_id: PageId(page as u32),
                score_ppm: (u64::from(c) * 1_000_000 / total) as u32,
            })
            .collect();
        let table_router = RouterInput {
            router_id: RouterId(2),
            affinity_ppm: resolved_ppm,
            reliability_ppm: 900_000,
            confidence_ppm: resolved_ppm,
            balance_bias_ppm: 0,
            proposals,
        };
        let decision = self
            .mor
            .route(&[ambiguity_router, table_router], &[], &self.previous)
            .map_err(|_| SelectorError::Mor)?;
        let page = decision
            .selected_experts
            .first()
            .copied()
            .unwrap_or(ABSTAIN);
        self.previous = PreviousRoute {
            primary: Some(page),
            selected: vec![page],
        };
        Ok(page)
    }

    // Frozen calibration table only; transient route history is excluded.
    pub(super) fn calibration_table(&self) -> &BTreeMap<u16, Vec<u32>> {
        &self.table
    }

    pub(super) fn restore_calibration(
        mechanisms: u32,
        route_bits: usize,
        table: BTreeMap<u16, Vec<u32>>,
    ) -> Result<Self, SelectorError> {
        let mut selector = Self::new(mechanisms, route_bits)?;
        if table.iter().any(|(&bucket, counts)| {
            u32::from(bucket) >= (1_u32 << route_bits)
                || counts.len() != mechanisms as usize + 1
                || counts.iter().all(|&count| count == 0)
        }) {
            return Err(SelectorError::Geometry);
        }
        selector.table = table;
        Ok(selector)
    }

    /// Forgets the recurrent hysteresis state (e.g. between sequences).
    pub fn reset_sequence(&mut self) {
        self.previous = PreviousRoute::default();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectorError {
    Geometry,
    Mor,
    UnknownPage,
}

impl core::fmt::Display for SelectorError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for SelectorError {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assoc::sbg_index::{ProjectionKind, SbgProjector};
    use crate::codec::SplitMix64;

    const BITS: usize = 128;

    fn state(p: &SbgProjector<BITS>, seed: u64) -> SemanticState<BITS> {
        let mut rng = SplitMix64::new(seed);
        let x: Vec<f32> = (0..64).map(|_| rng.normal() as f32).collect();
        p.project(&x).unwrap()
    }

    #[test]
    fn unseen_states_abstain_and_learned_buckets_select_their_mechanism() {
        let p = SbgProjector::<BITS>::new(ProjectionKind::RandomGaussian { seed: 1 }, 64, 0.1, 4)
            .unwrap();
        let mut sel = MechanismSelector::<BITS>::new(2, 4).unwrap();
        let s = state(&p, 3);
        assert_eq!(sel.select(&s).unwrap(), ABSTAIN);
        for _ in 0..10 {
            sel.observe(&s, PageId(2)).unwrap();
        }
        sel.reset_sequence();
        assert_eq!(sel.select(&s).unwrap(), PageId(2));
        assert_eq!(sel.observe(&s, PageId(3)), Err(SelectorError::UnknownPage));
    }

    #[test]
    fn fully_ambiguous_states_abstain_even_when_table_disagrees() {
        let mut sel = MechanismSelector::<BITS>::new(1, 4).unwrap();
        let mut s = SemanticState::<BITS>::zeroed().unwrap();
        s.ambiguity.not_assign();
        assert_eq!(s.ambiguity.count_ones(), BITS as u64);
        for _ in 0..10 {
            sel.observe(&s, PageId(1)).unwrap();
        }
        assert_eq!(sel.select(&s).unwrap(), ABSTAIN);
        assert!(MechanismSelector::<BITS>::new(0, 4).is_err());
    }
}

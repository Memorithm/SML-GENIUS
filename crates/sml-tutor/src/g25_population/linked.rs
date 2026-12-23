//! Optional CCOS admission inside the existing native POSIT rewrite,
//! before Delta-KV. Optional bounded active-connection priors are applied
//! before proposal truncation only in a freshly constructed routing context.
//! No second routing pass or out-of-selection dispatch.
use super::{Error, Population, Slot, VectorStep, UNITS};
use crate::hash::Digest;
use ccos_enterprise_qpages::{connections as k, policy::VariantPolicy, QPageRegistry};
use sml_core::{
    mor::MorDecision,
    posit::{
        coupled::{PositLoop, Receipt, Source},
        Vector,
    },
    pvp6_sbg_routing::SbgRoutingContext,
    PageId,
};

/// A link body references a pinned object, never the dense bytes themselves.
/// The latter exceed CCOS MAX_BODY_BYTES and belong to PinnedKnowledge.
pub fn descriptor(slot: &Slot) -> Vec<u8> {
    let mut bytes = b"SML_G25_SLOT_V1".to_vec();
    bytes.extend(slot.unit.to_le_bytes());
    for d in [
        slot.entry.key,
        slot.entry.lesson,
        slot.entry.certificate,
        slot.entry.object,
    ] {
        bytes.extend(d.0)
    }
    bytes
}

/// One caller-admitted snapshot, authority and cue per trajectory.
/// New authority or generation requires rebinding. The source address comes
/// from the upstream cue, not from a destination predicted by the model.
pub struct Linked<'a> {
    pub population: &'a Population<'a>,
    pub registry: &'a QPageRegistry,
    pub policy: &'a VariantPolicy,
    pub links: &'a k::ConnectionIndex,
    pub authority: k::Authority<'a>,
    pub query: k::Query,
    pub wake: Option<Digest>,
}
pub type LinkedLoop<'a, K, const D: usize, const Q: usize> = PositLoop<'a, K, D, Q, Linked<'a>>;
#[derive(Clone, Debug)]
pub struct Step {
    pub vectors: VectorStep,
    pub admitted: Vec<k::Version>,
}
impl Receipt for Step {
    fn outputs(&self) -> impl Iterator<Item = (u32, Vector)> {
        self.vectors.outputs()
    }
}
#[derive(Debug)]
pub enum Refusal {
    Scope,
    Missing,
    Descriptor,
    Links(k::Error),
    Population(Error),
    Routing(sml_core::semantic::SemanticMorError),
}
impl Linked<'_> {
    /// Build a fresh experimental context from the current admitted ACTIVE
    /// connections, BEFORE the native SBG bridge truncates its proposals.
    /// Dormant links remain absent until a separately reviewed wake is committed.
    /// A valid but unregistered destination has no effect; the actual router,
    /// expert budget, population and descriptor gates remain authoritative.
    pub fn candidate_routing_context<const S: usize>(
        &self,
        base: &SbgRoutingContext<S>,
        bias_ppm: u32,
    ) -> Result<SbgRoutingContext<S>, Refusal> {
        if self.query.scope.checkpoint != self.population.catalog.0
            || self.query.scope.expert_count != UNITS
            || base.registry.policy().expert_count != UNITS
            || !(1..=100_000).contains(&bias_ppm)
        {
            return Err(Refusal::Scope);
        }
        let plan = self
            .links
            .active_plan(self.registry, self.policy, self.query, &self.authority)
            .map_err(Refusal::Links)?;
        let registered: std::collections::BTreeSet<_> = base
            .registry
            .specializations()
            .iter()
            .flat_map(|r| r.experts.iter().map(|p| p.0))
            .collect();
        let mut destinations = std::collections::BTreeSet::new();
        for link in plan.links {
            if link.key.relation != k::Relation::Cooperates {
                continue;
            }
            let slot = self
                .population
                .slots
                .get(link.key.to as usize)
                .ok_or(Refusal::Missing)?;
            let bytes = descriptor(slot);
            if link.body_bytes as usize != bytes.len() || link.body_sha256 != Digest::of(&bytes).0 {
                return Err(Refusal::Descriptor);
            }
            let page = link.key.to;
            if registered.contains(&page) {
                destinations.insert(page);
            }
        }
        let priors: Vec<_> = destinations
            .into_iter()
            .map(|page| (PageId(page), bias_ppm))
            .collect();
        let mut next = base.clone();
        next.bridge = base
            .bridge
            .with_connection_priors(&priors)
            .map_err(Refusal::Routing)?;
        Ok(next)
    }
}
impl Source for Linked<'_> {
    type Receipt = Step;
    type Error = Refusal;
    fn evaluate(&self, decision: &MorDecision, input: Vector) -> Result<Step, Refusal> {
        let q = self.query;
        if q.scope.checkpoint != self.population.catalog.0 || q.scope.expert_count != UNITS {
            return Err(Refusal::Scope);
        }
        let (r, p, a) = (self.registry, self.policy, &self.authority);
        let mut plan = self.links.active_plan(r, p, q, a).map_err(Refusal::Links)?;
        if let Some(cue) = self.wake {
            let cold = self
                .links
                .dormant_preview(r, p, q, a)
                .map_err(Refusal::Links)?;
            if plan.inspected + cold.inspected > q.limits.max_candidates
                || plan.links.len() + cold.links.len() > q.limits.max_returned
                || plan.body_bytes + cold.body_bytes > q.limits.max_body_bytes
            {
                return Err(Refusal::Links(k::Error::BudgetExhausted));
            }
            for v in cold.links {
                if decision.selected_experts.iter().any(|id| id.0 == v.key.to) {
                    let t = self
                        .links
                        .stage_wake(r, p, q, a, v.key.id, cue.0)
                        .map_err(Refusal::Links)?;
                    plan.links.push(t.version());
                }
            }
        }
        let mut admitted = vec![];
        for id in &decision.selected_experts {
            let link = plan
                .links
                .iter()
                .find(|v| v.key.to == id.0 && v.key.relation == k::Relation::Cooperates)
                .ok_or(Refusal::Missing)?;
            let slot = self
                .population
                .slots
                .get(id.0 as usize)
                .ok_or(Refusal::Missing)?;
            let bytes = descriptor(slot);
            if link.body_bytes as usize != bytes.len() || link.body_sha256 != Digest::of(&bytes).0 {
                return Err(Refusal::Descriptor);
            }
            admitted.push(*link);
        }
        let vectors = self
            .population
            .evaluate(decision, input)
            .map_err(Refusal::Population)?;
        Ok(Step { vectors, admitted })
    }
}

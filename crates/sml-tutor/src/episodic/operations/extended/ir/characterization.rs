//! ASTRA research path. No access to answers or persistent bank writes.
//! Learn the missing edge and then the missing formalism on a quotient of
//! the graph. The independent contract checker has veto power only.
use super::{Source, Span};
use serde::{Deserialize, Serialize};
use sml_core::tutor::hash::Digest;
use std::time::Instant;

#[path = "characterization/affine_projection.rs"]
pub mod affine_projection;
#[path = "characterization/ambiguity.rs"]
pub mod ambiguity;
#[path = "characterization/analogy.rs"]
pub mod analogy;
#[path = "characterization/arbitration.rs"]
pub mod arbitration;
#[path = "characterization/bridge.rs"]
pub mod bridge;
#[path = "characterization/comparison.rs"]
pub mod comparison;
#[path = "characterization/comparison_ledger.rs"]
pub mod comparison_ledger;
#[path = "characterization/comparison_witness.rs"]
pub mod comparison_witness;
#[path = "characterization/contrast.rs"]
pub mod contrast;
#[path = "characterization/coupled_witness.rs"]
pub mod coupled_witness;
#[path = "characterization/dependencies.rs"]
pub mod dependencies;
#[path = "characterization/event_ledger.rs"]
pub mod event_ledger;
#[path = "characterization/execute.rs"]
mod execute;
#[path = "characterization/goal_binding.rs"]
pub mod goal_binding;
#[path = "characterization/goal_contract.rs"]
pub mod goal_contract;
#[path = "characterization/goal_dimension.rs"]
pub mod goal_dimension;
#[path = "characterization/goal_inventory.rs"]
pub mod goal_inventory;
#[path = "characterization/goal_join.rs"]
pub mod goal_join;
#[path = "characterization/goal_type_experts.rs"]
pub mod goal_type_experts;
#[path = "characterization/grounded_problem.rs"]
pub mod grounded_problem;
#[path = "characterization/grounded_program.rs"]
pub mod grounded_program;
#[path = "characterization/implicit_units.rs"]
pub mod implicit_units;
#[path = "characterization/learn.rs"]
mod learn;
#[path = "characterization/learned_antecedent.rs"]
pub mod learned_antecedent;
#[path = "characterization/learned_fact_frame.rs"]
pub mod learned_fact_frame;
#[path = "characterization/learned_joint.rs"]
pub mod learned_joint;
#[path = "characterization/learned_relation.rs"]
pub mod learned_relation;
#[path = "characterization/learned_relation_witness.rs"]
pub mod learned_relation_witness;
#[path = "characterization/learned_span.rs"]
pub mod learned_span;
#[path = "characterization/linear_relations.rs"]
pub mod linear_relations;
#[path = "characterization/local_role_audit.rs"]
pub mod local_role_audit;
#[path = "characterization/necessity.rs"]
pub mod necessity;
#[path = "characterization/obligation_budget.rs"]
pub mod obligation_budget;
#[path = "characterization/obligation_reader.rs"]
pub mod obligation_reader;
#[path = "characterization/obligation_state.rs"]
pub mod obligation_state;
#[path = "characterization/observe.rs"]
mod observe;
#[path = "characterization/output_unit.rs"]
pub mod output_unit;
#[path = "characterization/partitive_witness.rs"]
mod partitive_witness;
#[path = "characterization/pipeline.rs"]
pub mod pipeline;
#[path = "characterization/predicate_ledger.rs"]
pub mod predicate_ledger;
#[path = "characterization/problem.rs"]
pub mod problem;
#[path = "characterization/rate_inventory.rs"]
pub mod rate_inventory;
#[path = "characterization/referent_proposal.rs"]
pub mod referent_proposal;
#[path = "characterization/relation_algebra.rs"]
pub mod relation_algebra;
#[path = "characterization/relation_algebra_exact.rs"]
pub mod relation_algebra_exact;
#[path = "characterization/relation_closure_examiner.rs"]
pub mod relation_closure_examiner;
#[path = "characterization/relation_frames.rs"]
pub mod relation_frames;
#[path = "characterization/relation_graph.rs"]
pub mod relation_graph;
#[path = "characterization/sbg_adapter.rs"]
pub mod sbg_adapter;
#[path = "characterization/semantic_transfer.rs"]
pub mod semantic_transfer;
#[path = "characterization/semantic_transform.rs"]
pub mod semantic_transform;
#[path = "characterization/shadow_candidate.rs"]
pub mod shadow_candidate;
#[path = "characterization/source_custody.rs"]
pub mod source_custody;
#[path = "characterization/stock_chain.rs"]
pub mod stock_chain;
#[path = "characterization/symbolic_affine.rs"]
pub mod symbolic_affine;
#[path = "characterization/symbolic_expression.rs"]
pub mod symbolic_expression;
#[path = "characterization/synthesis.rs"]
pub mod synthesis;
#[path = "characterization/temporal_bundle.rs"]
pub mod temporal_bundle;
#[path = "characterization/temporal_source.rs"]
pub mod temporal_source;
#[path = "characterization/transfer.rs"]
pub mod transfer;
#[path = "characterization/witness.rs"]
mod witness;
pub use execute::Proof;
pub use learn::Model;
pub use observe::{Observation, Target};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Edge {
    Opening,
    Closing,
    Inflow,
    Outflow,
    Other,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Form {
    Forward,
    Inverse,
    Unsupported,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Off,
    Lexical,
    Structure,
    Fixed,
    Learned,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub enum Refusal {
    Source,
    Missing,
    Ambiguous,
    Unsupported,
    Conflict,
    Dimension,
    Domain,
    Proof,
    Budget,
    Untrained,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Fact {
    pub number: Span,
    pub item: Span,
    pub owner: Span,
    pub edge: Edge,
    pub index: usize,
}

#[derive(Debug, Serialize)]
pub enum Exclusion {
    Identifier,
    OtherOwner,
    OtherItem,
}
/// Target in the conservation relation. Certified only after the
/// question and every source position have been checked.
#[derive(Debug, Serialize)]
pub enum Unknown {
    OpeningCount,
    ClosingCount,
}

/// Distances are ordinal. Neither a probability nor a proof.
#[derive(Debug, Serialize)]
pub struct Vote<T> {
    pub ranked: Vec<(T, u16)>,
    pub chosen: Option<T>,
}
#[derive(Default, Debug, Serialize)]
pub struct Timing {
    pub observe_ns: u128,
    pub propose_ns: u128,
    pub verify_ns: u128,
    pub prove_ns: u128,
    pub compile_ns: u128,
    pub native_ns: u128,
    pub total_ns: u128,
}

#[derive(Debug, Serialize)]
pub struct Decision {
    pub schema: &'static str,
    pub mode: Mode,
    pub checkpoint: String,
    pub question_sha256: String,
    pub passage_sha256: String,
    pub gate_budget: usize,
    pub assumptions: [&'static str; 4],
    pub target: Target,
    pub observations: Vec<Observation>,
    pub unparsed: Vec<Span>,
    pub comparisons: usize,
    pub hypotheses: Vec<Vote<Edge>>,
    pub forms: Option<Vote<Form>>,
    pub attempted: Option<Form>,
    pub verified_unknown: Option<Unknown>,
    pub excluded: Vec<(usize, Exclusion)>,
    pub verified_sources: Vec<Fact>,
    pub proof: Proof,
    pub answer: Option<String>,
    pub refusal: Option<Refusal>,
    #[serde(skip)]
    pub timing: Timing,
}

impl Model {
    pub fn read(&self, q: &str, p: &str, gate_budget: usize, mode: Mode) -> Decision {
        self.read_inner(q, p, gate_budget, mode, None)
    }
    fn read_inner(
        &self,
        q: &str,
        p: &str,
        gate_budget: usize,
        mode: Mode,
        mask: Option<&necessity::Selection>,
    ) -> Decision {
        let start = Instant::now();
        let mut d = Decision {
            schema: "sml.astra.inventory.v1",
            mode,
            checkpoint: self.checkpoint.clone(),
            question_sha256: Digest::of(q.as_bytes()).to_hex(),
            passage_sha256: Digest::of(p.as_bytes()).to_hex(),
            gate_budget,
            assumptions: [
                "one named account per person and item",
                "nonnegative whole counts",
                "complete transfers in document order",
                "one observed endpoint",
            ],
            target: Target::default(),
            observations: vec![],
            unparsed: vec![],
            comparisons: 0,
            hypotheses: vec![],
            forms: None,
            attempted: None,
            verified_unknown: None,
            excluded: vec![],
            verified_sources: vec![],
            proof: Proof::default(),
            answer: None,
            refusal: None,
            timing: Timing::default(),
        };
        match self.attempt(q, p, &mut d, mask) {
            Ok(number) => d.answer = Some(number),
            Err(reason) => d.refusal = Some(reason),
        }
        d.timing.total_ns = start.elapsed().as_nanos();
        d
    }
    fn attempt(
        &self,
        q: &str,
        p: &str,
        d: &mut Decision,
        mask: Option<&necessity::Selection>,
    ) -> Result<String, Refusal> {
        let start = Instant::now();
        let observed = observe::extract(q, p);
        d.timing.observe_ns = start.elapsed().as_nanos();
        (d.target, d.observations, d.unparsed) = observed?;
        if d.mode == Mode::Off {
            return Err(Refusal::Untrained);
        }
        if !d.unparsed.is_empty() || d.observations.is_empty() {
            return Err(Refusal::Source);
        }
        let start = Instant::now();
        if let Some(s) = mask {
            if let Some(reason) = s.refusal {
                return Err(reason);
            }
            if s.proposals.len() != d.observations.len()
                || s.proposals
                    .iter()
                    .zip(&d.observations)
                    .any(|(x, o)| x.number != o.number || x.required.is_none())
            {
                return Err(Refusal::Source);
            }
        }
        let proposals = self.propose(q, p, d, mask);
        d.timing.propose_ns = start.elapsed().as_nanos();
        let (roles, form) = proposals?;
        d.attempted = Some(form);
        if form == Form::Unsupported {
            return Err(Refusal::Unsupported);
        }
        if d.target.owner.is_none() || d.target.item.is_none() {
            return Err(Refusal::Missing);
        }
        let start = Instant::now();
        let checked = witness::check(q, p, &d.observations, &roles, form, &d.target);
        d.timing.verify_ns = start.elapsed().as_nanos();
        (d.verified_sources, d.excluded) = checked?;
        d.verified_unknown = Some(match form {
            Form::Forward => Unknown::ClosingCount,
            Form::Inverse => Unknown::OpeningCount,
            Form::Unsupported => return Err(Refusal::Unsupported),
        });
        let start = Instant::now();
        let result = execute::prove(q, p, form, &d.verified_sources, d.gate_budget, &mut d.proof);
        d.timing.prove_ns = start.elapsed().as_nanos();
        d.timing.compile_ns = d.proof.compile_ns;
        d.timing.native_ns = d.proof.native_ns;
        result
    }
}

#[path = "characterization/local_rate_witness.rs"]
pub mod local_rate_witness;
#[path = "characterization/typed_flow.rs"]
pub mod typed_flow;

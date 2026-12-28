//! Diagnostic final arbitration. Verified goal receipts must be bound to the
//! source and agree. No model promotion, persistent write or default answer.
use super::semantic_transfer::SemanticGoalReceipt;
use serde::Serialize;
use sml_core::tutor::hash::Digest;
use std::collections::BTreeMap;
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    NoVerifiedGoal,
    ConflictingEvidence,
    ReferenceConsensus,
}
#[derive(Debug, Serialize)]
pub struct Arbitration {
    pub decision: Decision,
    pub proposed_value: Option<String>,
    pub supporting_programs: Vec<String>,
    /// A shared reference is not complete semantic coverage.
    pub interpretation_coverage_proven: bool,
    pub internal_relations_certified: bool,
    pub admissible: bool,
    pub learning_allowed: bool,
}
pub(super) fn review(q: &str, p: &str, receipts: &[SemanticGoalReceipt]) -> Arbitration {
    let qsha = Digest::of(q.as_bytes()).to_hex();
    let psha = Digest::of(p.as_bytes()).to_hex();
    let mut programs = BTreeMap::new();
    let mut conflict = false;
    for r in receipts {
        if !r.verified_goal
            || r.question_sha256 != qsha
            || r.passage_sha256 != psha
            || r.program_sha256.len() != 64
        {
            conflict = true;
            continue;
        }
        if let Some(old) = programs.insert(r.program_sha256.clone(), r.reference_value.clone()) {
            if old != r.reference_value {
                conflict = true;
            }
        }
    }
    let mut values = programs.values();
    let first = values.next().cloned();
    conflict |= values.any(|x| Some(x) != first.as_ref());
    let decision = if conflict {
        Decision::ConflictingEvidence
    } else if first.is_some() {
        Decision::ReferenceConsensus
    } else {
        Decision::NoVerifiedGoal
    };
    Arbitration {
        decision,
        proposed_value: if decision == Decision::ReferenceConsensus {
            first
        } else {
            None
        },
        supporting_programs: programs.into_keys().collect(),
        interpretation_coverage_proven: false,
        internal_relations_certified: false,
        admissible: false,
        learning_allowed: false,
    }
}

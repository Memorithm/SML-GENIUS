//! Research-only typed handoff of source obligations to native Compose and
//! arithmetic Witness. A local arithmetic program never becomes a final
//! answer while source obligations remain open. No default admission.
use super::{
    grounded_program::{GroundedProgram, ProgramCertificate},
    obligation_budget, obligation_state,
    pipeline::{self, PipelineReport},
};
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct Audit {
    pub budget: obligation_budget::Report,
    pub bound_subgoals: Vec<obligation_budget::BoundSubgoal>,
    pub proposed: usize,
    pub matched_proposals: usize,
    pub state: obligation_state::Report,
    pub transmitted: usize,
    pub matched_arithmetic: usize,
    pub pipeline: Option<PipelineReport>,
    pub admissible: bool,
}

pub fn audit(q: &str, p: &str) -> Audit {
    audit_with_proposals(q, p, &[])
}
/// Carry untrusted arithmetic paths to independent source-role closure. A path
/// is never accepted just because its numeric value happens to be the answer.
pub fn audit_with_proposals(
    q: &str,
    p: &str,
    proposals: &[(GroundedProgram, ProgramCertificate)],
) -> Audit {
    let (budget, bound_subgoals) = obligation_budget::rebind(q, p, proposals);
    let state = obligation_state::inspect(q, p);
    let mut programs = Vec::<GroundedProgram>::new();
    let mut identities = vec![];
    for (program, cert) in [
        (&budget.program, &budget.certificate),
        (&state.program, &state.certificate),
    ] {
        if let (Some(pr), Some(c)) = (program, cert) {
            if pr.verify(q, p, c).is_ok() {
                programs.push(pr.clone());
                identities.push(c.program_sha256.clone());
            }
        }
    }
    let transmitted = programs.len();
    let mut expected = Vec::new();
    for (pr, cert) in proposals {
        if pr.verify(q, p, cert).is_ok() {
            programs.push(pr.clone());
            expected.push(cert.program_sha256.clone());
        }
    }
    let proposed = proposals.len();
    let pipeline =
        (!programs.is_empty()).then(|| pipeline::audit_research(q, p, &[], &programs, false));
    let matched_arithmetic = pipeline.as_ref().map_or(0, |r| {
        r.programs
            .iter()
            .zip(&identities)
            .filter(|(p, id)| {
                p.error.is_none()
                    && p.arithmetic
                        .as_ref()
                        .is_some_and(|c| &c.program_sha256 == *id)
            })
            .count()
    });
    let matched_proposals = pipeline.as_ref().map_or(0, |r| {
        r.programs
            .iter()
            .skip(transmitted)
            .zip(&expected)
            .filter(|(p, id)| {
                p.error.is_none()
                    && p.arithmetic
                        .as_ref()
                        .is_some_and(|c| &c.program_sha256 == *id)
            })
            .count()
    });
    Audit {
        budget,
        bound_subgoals,
        proposed,
        matched_proposals,
        state,
        transmitted,
        matched_arithmetic,
        pipeline,
        admissible: false,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn complete_role_handoff_and_missing_obligation() {
        let q = "How much does Ada have left?";
        let p="Ada had $56. She bought two books at $7 each and four notebooks at $7 each. Bea spent $9.";
        let a = audit(q, p);
        assert_eq!(a.budget.answer.as_deref(), Some("14"));
        assert_eq!(a.transmitted, 1);
        assert_eq!(a.matched_arithmetic, 1);
        assert!(!a.admissible);
        let x = audit(
            q,
            "Ada had $56. She bought two books at $7 each and notebooks at $7 each.",
        );
        assert_eq!(x.transmitted, 0);
        assert!(x.budget.answer.is_none());
        assert!(!x.admissible);
    }
    #[test]
    fn fraction_state_reaches_native_pipeline() {
        let a = audit(
            "How much does Ada have left?",
            "Ada has $80. She spends half of that. She spends a quarter of what is left.",
        );
        assert_eq!(a.state.answer.as_deref(), Some("30"));
        assert_eq!(a.transmitted, 1);
        assert_eq!(a.matched_arithmetic, 1);
    }
}

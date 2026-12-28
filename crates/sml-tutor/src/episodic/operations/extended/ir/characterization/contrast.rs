//! Witness Contre-épreuve. Test a proposition AND its logical complement
//! under the same evidence, never turn a failed search into a negation.
//! All verdicts are scoped; neither arithmetic nor closed-grammar evidence
//! is general linguistic truth. This diagnostic cannot admit a response.
use super::super::super::number::N;
use super::super::Span;
use super::{
    grounded_problem::GroundedProblem,
    grounded_program::GroundedProgram,
    problem::{ModelStudy, ProblemError},
    Refusal,
};
use serde::Serialize;
use sml_core::tutor::hash::Digest;
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Possible,
    Impossible,
    Unknown,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Entailed,
    Refuted,
    Ambiguous,
    Inconsistent,
    Incomplete,
}
fn decide(p: Side, n: Side) -> Verdict {
    match (p, n) {
        (Side::Possible, Side::Impossible) => Verdict::Entailed,
        (Side::Impossible, Side::Possible) => Verdict::Refuted,
        (Side::Possible, Side::Possible) => Verdict::Ambiguous,
        (Side::Impossible, Side::Impossible) => Verdict::Inconsistent,
        _ => Verdict::Incomplete,
    }
}
#[derive(Debug, Serialize)]
pub struct AffineContrast {
    pub hypothesis_sha256: String,
    pub claim: String,
    pub positive: Side,
    pub negative: Side,
    pub verdict: Verdict,
    pub study: ModelStudy,
    pub scope: &'static str,
    pub admissible: bool,
}
/// P: target == value. Its true complement is target != value, not one
/// arbitrarily chosen alternative. A pair of models with different values
/// does not refute equality with a third value.
pub fn affine(
    h: &GroundedProblem,
    q: &str,
    p: &str,
    value: &str,
    budget: usize,
) -> Result<AffineContrast, ProblemError> {
    let claim = N::parse(value, false).ok_or(ProblemError::Arithmetic)?;
    let model = h.compile(q, p)?;
    let study = model.study_models(q, p, budget)?;
    let parse = |v: &str| N::parse(v, false).ok_or(ProblemError::Arithmetic);
    let (positive, negative) = match &study {
        ModelStudy::UniqueWithinSystem { proof } => {
            model.verify(q, p, proof)?;
            if parse(&proof.value)? == claim {
                (Side::Possible, Side::Impossible)
            } else {
                (Side::Impossible, Side::Possible)
            }
        }
        ModelStudy::DistinctModels { first, second } => {
            model.verify_model(q, p, first)?;
            model.verify_model(q, p, second)?;
            let a = parse(&first.target_value)?;
            let b = parse(&second.target_value)?;
            if a == b {
                return Err(ProblemError::Certificate);
            }
            if a == claim || b == claim {
                (Side::Possible, Side::Possible)
            } else {
                (Side::Unknown, Side::Possible)
            }
        }
        ModelStudy::InconsistentSystem { proof } => {
            model.verify_contradiction(q, p, proof)?;
            (Side::Impossible, Side::Impossible)
        }
        ModelStudy::InconsistentDomain { proof } => {
            model.verify_domain_contradiction(q, p, proof)?;
            (Side::Impossible, Side::Impossible)
        }
        ModelStudy::Incomplete { .. } => (Side::Unknown, Side::Unknown),
    };
    let identity = serde_json::to_vec(h).map_err(|_| ProblemError::Shape)?;
    Ok(AffineContrast {
        hypothesis_sha256: Digest::of(&identity).to_hex(),
        claim: super::problem::proof_wire(claim),
        positive,
        negative,
        verdict: decide(positive, negative),
        study,
        scope: "supplied_affine_hypothesis_only",
        admissible: false,
    })
}
/// A separate bounded diagnostic for testing an equality that was not
/// encountered in the initial model search. The extra equation is an
/// explicit counterfactual assumption, never a premise read from the text.
#[derive(Debug, Serialize)]
pub struct TargetClaimStudy {
    pub base: AffineContrast,
    pub base_model_budget: usize,
    pub claim_model_budget: usize,
    pub claim_assumption: Option<super::problem::Relation>,
    pub augmented_study: Option<ModelStudy>,
    pub positive_witness_in_original: Option<super::problem::ModelWitness>,
    pub positive: Side,
    pub negative: Side,
    pub verdict: Verdict,
    pub scope: &'static str,
    pub admissible: bool,
}
pub fn affine_with_claim(
    h: &GroundedProblem,
    q: &str,
    p: &str,
    value: &str,
    budget: usize,
) -> Result<TargetClaimStudy, ProblemError> {
    use super::problem::{Relation, Term};
    let budget = budget.min(193);
    let base_budget = budget.div_ceil(2);
    let claim_budget = budget - base_budget;
    let base = affine(h, q, p, value, base_budget)?;
    let mut result = TargetClaimStudy {
        positive: base.positive,
        negative: base.negative,
        verdict: base.verdict,
        base,
        base_model_budget: base_budget,
        claim_model_budget: claim_budget,
        claim_assumption: None,
        augmented_study: None,
        positive_witness_in_original: None,
        scope: "supplied_affine_hypothesis_with_temporary_target_equality",
        admissible: false,
    };
    if result.positive != Side::Unknown || result.negative != Side::Possible || claim_budget == 0 {
        return Ok(result);
    }
    let ModelStudy::DistinctModels { first, .. } = &result.base.study else {
        return Err(ProblemError::Certificate);
    };
    let original = h.compile(q, p)?;
    let claim = N::parse(value, false).ok_or(ProblemError::Arithmetic)?;
    let assumption = Relation {
        terms: vec![Term {
            variable: original.target,
            coefficient: "1".into(),
        }],
        constant: super::problem::proof_wire(claim),
        // The target span identifies the proposition being tested. It is
        // NOT evidence that its proposed numeric value was asserted.
        evidence: vec![original.target_evidence],
    };
    let mut augmented = original.clone();
    augmented.relations.push(assumption.clone());
    result.claim_assumption = Some(assumption);
    // A structural bound may prevent adding a row. Remain incomplete.
    let study = match augmented.study_models(q, p, claim_budget) {
        Ok(study) => study,
        Err(ProblemError::Shape) => return Ok(result),
        Err(e) => return Err(e),
    };
    match &study {
        ModelStudy::UniqueWithinSystem { proof } => {
            augmented.verify(q, p, proof)?;
            if N::parse(&proof.value, false) != Some(claim) {
                return Err(ProblemError::Certificate);
            }
            // Independently verify the satisfying assignment after removing
            // the temporary assumption and restoring the original identity.
            let mut witness = first.clone();
            witness.assignment = proof.assignment.clone();
            witness.target_value = proof.value.clone();
            original.verify_model(q, p, &witness)?;
            result.positive_witness_in_original = Some(witness);
            result.positive = Side::Possible;
        }
        ModelStudy::InconsistentSystem { proof } => {
            augmented.verify_contradiction(q, p, proof)?;
            result.positive = Side::Impossible;
        }
        ModelStudy::InconsistentDomain { proof } => {
            augmented.verify_domain_contradiction(q, p, proof)?;
            result.positive = Side::Impossible;
        }
        ModelStudy::Incomplete { .. } => {}
        ModelStudy::DistinctModels { .. } => return Err(ProblemError::Certificate),
    }
    result.augmented_study = Some(study);
    result.verdict = decide(result.positive, result.negative);
    Ok(result)
}

#[derive(Debug, Serialize)]
pub struct GoalContrast {
    pub question_sha256: String,
    pub passage_sha256: String,
    pub program_sha256: Option<String>,
    pub positive: Side,
    pub negative: Side,
    pub verdict: Verdict,
    pub reference: Vec<(Span, i8)>,
    pub reference_value: Option<String>,
    pub refusal: Option<Refusal>,
    pub scope: &'static str,
    pub admissible: bool,
}
/// P: the source occurrence polynomial of this arithmetic program equals
/// the independent closed transfer reference for this goal. NOT(P) means
/// it differs, even if the numerical result coincides. Unsupported or
/// ambiguous reference is unknown, never a proof of the opposite.
pub fn goal(q: &str, p: &str, program: &GroundedProgram) -> GoalContrast {
    let mut r = GoalContrast {
        question_sha256: Digest::of(q.as_bytes()).to_hex(),
        passage_sha256: Digest::of(p.as_bytes()).to_hex(),
        program_sha256: None,
        positive: Side::Unknown,
        negative: Side::Unknown,
        verdict: Verdict::Incomplete,
        reference: vec![],
        reference_value: None,
        refusal: None,
        scope: "closed_transfer_goal_only",
        admissible: false,
    };
    match super::transfer::goal_reference(q, p) {
        Ok((terms, value)) => {
            r.reference = terms;
            r.reference_value = Some(value.to_string());
        }
        Err(reason) => {
            r.refusal = Some(reason);
            return r;
        }
    }
    let Ok(bytes) = serde_json::to_vec(program) else {
        r.refusal = Some(Refusal::Proof);
        return r;
    };
    r.program_sha256 = Some(Digest::of(&bytes).to_hex());
    match super::semantic_transfer::verify_goal(q, p, program) {
        Ok(_) => {
            r.positive = Side::Possible;
            r.negative = Side::Impossible;
        }
        // Reference was independently reconstructed above. This Conflict
        // is the exact mismatch of a structurally valid evaluated program.
        Err(Refusal::Conflict) => {
            r.positive = Side::Impossible;
            r.negative = Side::Possible;
            r.refusal = Some(Refusal::Conflict);
        }
        Err(reason) => r.refusal = Some(reason),
    }
    r.verdict = decide(r.positive, r.negative);
    r
}

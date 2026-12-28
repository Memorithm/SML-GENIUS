//! Independent, target-specific semantic check for the existing transfer
//! witness's supported fragment. Compare symbolic occurrence coefficients,
//! not a numeric answer (which can coincide despite a wrong direction).
use super::super::Source;
use super::{
    grounded_problem::ScalarSource,
    grounded_program::{GroundedProgram, Op, ProgramNode},
    Refusal,
};
use serde::Serialize;
use std::collections::BTreeMap;
#[derive(Debug, Serialize)]
pub struct SemanticGoalReceipt {
    pub schema: &'static str,
    pub question_sha256: String,
    pub passage_sha256: String,
    pub program_sha256: String,
    pub occurrence_terms: usize,
    pub verified_goal: bool,
    pub reference_value: String,
    pub internal_relations_certified: bool,
}
type Key = (bool, usize, usize);
type Polynomial = BTreeMap<Key, i32>;
fn add(mut a: Polynomial, b: &Polynomial, sign: i32) -> Result<Polynomial, Refusal> {
    for (&k, &v) in b {
        let entry = a.entry(k).or_default();
        *entry = entry
            .checked_add(v.checked_mul(sign).ok_or(Refusal::Domain)?)
            .ok_or(Refusal::Domain)?;
    }
    a.retain(|_, v| *v != 0);
    Ok(a)
}
pub fn verify_goal(
    q: &str,
    p: &str,
    program: &GroundedProgram,
) -> Result<SemanticGoalReceipt, Refusal> {
    let (reference, value) = super::transfer::goal_reference(q, p)?;
    let certificate = program.solve(q, p).map_err(|_| Refusal::Proof)?;
    program
        .verify(q, p, &certificate)
        .map_err(|_| Refusal::Proof)?;
    let mut polynomials = Vec::<Polynomial>::new();
    for n in &program.nodes {
        let result = match *n {
            ProgramNode::Source { scalar } => match scalar.source {
                ScalarSource::Number { number } => BTreeMap::from([(
                    (number.question, number.start, number.end),
                    if scalar.negate { -1 } else { 1 },
                )]),
                // Typed Count claims need separate goal noun binding; use only the
                // expression's scalar source evidence in this narrow verifier.
                ScalarSource::Zero {} => BTreeMap::new(),
                _ => return Err(Refusal::Unsupported),
            },
            ProgramNode::Neg { input } => add(BTreeMap::new(), &polynomials[input], -1)?,
            ProgramNode::Binary {
                op: Op::Add,
                left,
                right,
            } => add(polynomials[left].clone(), &polynomials[right], 1)?,
            ProgramNode::Binary {
                op: Op::Sub,
                left,
                right,
            } => add(polynomials[left].clone(), &polynomials[right], -1)?,
            _ => return Err(Refusal::Unsupported),
        };
        polynomials.push(result);
    }
    let expected: Polynomial = reference
        .iter()
        .map(|(s, c)| {
            (
                (s.source == Source::Question, s.start, s.end),
                i32::from(*c),
            )
        })
        .collect();
    if polynomials[program.root] != expected
        || certificate.values[program.root].value != value.to_string()
    {
        return Err(Refusal::Conflict);
    }
    Ok(SemanticGoalReceipt {
        schema: "sml-transfer-semantic-goal/v1",
        question_sha256: certificate.question_sha256,
        passage_sha256: certificate.passage_sha256,
        program_sha256: certificate.program_sha256,
        occurrence_terms: expected.len(),
        verified_goal: true,
        reference_value: value.to_string(),
        internal_relations_certified: false,
    })
}

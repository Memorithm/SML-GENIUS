//! An opt-in shadow answer from a closed independent semantic reference.
//! The default reader is never invoked or modified here. A shadow evaluator
//! may compare against a frozen abstaining baseline; it may not train on it.
use super::{
    comparison_ledger::ComparisonLedger,
    comparison_witness::ComparisonReference,
    grounded_program::{GroundedProgram, ProgramCertificate},
    linear_relations::CoupledTotal,
};
use serde::Serialize;
use sml_core::tutor::hash::Digest;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Unsupported,
    Rejected,
    Conflicting,
    CertifiedFragment,
}
#[derive(Debug, Serialize)]
pub struct ShadowAnswer {
    pub status: Status,
    pub question_sha256: String,
    pub passage_sha256: String,
    pub value: Option<String>,
    pub fragment: Vec<&'static str>,
    pub program_sha256: Vec<String>,
    pub independent_references: usize,
    pub admissible: bool,
}
fn check(
    q: &str,
    p: &str,
    program: &GroundedProgram,
    cert: &ProgramCertificate,
    value: &str,
) -> bool {
    // All current closed fragments ask for nonnegative integer quantities.
    // No float rounding, unit conversion or arbitrary normalization.
    !value.is_empty()
        && value.len() <= 38
        && value.bytes().all(|b| b.is_ascii_digit())
        && (value.len() == 1 || !value.starts_with('0'))
        && cert
            .values
            .get(program.root)
            .is_some_and(|x| x.value == value && x.dimension.is_empty())
        && program.verify(q, p, cert).is_ok()
}
pub(super) fn review(
    q: &str,
    p: &str,
    comparison: Option<&ComparisonLedger>,
    reference: Option<&ComparisonReference>,
    coupled: Option<&CoupledTotal>,
) -> ShadowAnswer {
    let qsha = Digest::of(q.as_bytes()).to_hex();
    let psha = Digest::of(p.as_bytes()).to_hex();
    let mut out = ShadowAnswer {
        status: Status::Unsupported,
        question_sha256: qsha.clone(),
        passage_sha256: psha.clone(),
        value: None,
        fragment: Vec::new(),
        program_sha256: Vec::new(),
        independent_references: 0,
        admissible: false,
    };
    let mut candidates = Vec::new();
    let mut rejected = false;
    if let Some(r) = reference {
        out.independent_references += 1;
        if let Some(c) = comparison {
            if r.complete_within_fragment
                && !r.admissible
                && !c.admissible
                && r.question_sha256 == qsha
                && r.passage_sha256 == psha
                && r.program_sha256 == c.program.certificate.program_sha256
                && check(
                    q,
                    p,
                    &c.program.program,
                    &c.program.certificate,
                    &r.reference_value,
                )
            {
                candidates.push((r.fragment, &r.program_sha256, &r.reference_value));
            } else {
                rejected = true;
            }
        } else {
            rejected = true;
        }
    }
    if let Some(c) = coupled {
        if let Some(r) = &c.closed_reference {
            out.independent_references += 1;
            if r.complete_within_fragment
                && !r.admissible
                && !c.admissible
                && r.question_sha256 == qsha
                && r.passage_sha256 == psha
                && r.program_sha256 == c.program_proof.program_sha256
                && check(q, p, &c.program, &c.program_proof, &r.reference_value)
            {
                candidates.push((r.fragment, &r.program_sha256, &r.reference_value));
            } else {
                rejected = true;
            }
        }
    }
    if rejected {
        out.status = Status::Rejected;
        return out;
    }
    let Some((_, _, value)) = candidates.first() else {
        return out;
    };
    if candidates.iter().any(|(_, _, v)| v != value) {
        out.status = Status::Conflicting;
        return out;
    }
    out.status = Status::CertifiedFragment;
    out.value = Some((*value).clone());
    for (f, d, _) in candidates {
        out.fragment.push(f);
        out.program_sha256.push(d.clone());
    }
    out
}

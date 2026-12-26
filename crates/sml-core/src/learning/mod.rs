//! Shared identities and case contracts. This layer has no trainer, model
//! or access to an examination store. Keep Tutor's public re-exports stable.
pub mod domain;
pub mod hash;
use domain::Domain;
use hash::{Canonical, Digest};
pub const UNITS: u32 = 25_000;
pub const STAGES: [usize; 5] = [64, 512, 4096, 12500, UNITS as usize];

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Verdict {
    Entailment,
    Indeterminate,
    Contradiction,
}
impl Verdict {
    pub(crate) fn parse(class: u8) -> Result<Self, &'static str> {
        match class {
            0 => Ok(Self::Entailment),
            1 => Ok(Self::Indeterminate),
            2 => Ok(Self::Contradiction),
            _ => Err("invalid NLI class"),
        }
    }
}

/// Digest the actual premise and hypothesis without storing either text.
pub fn case_id(premise: &str, hypothesis: &str) -> Digest {
    let mut c = Canonical::new("SML_AGENTIC_NLI_CASE_V1");
    c.str(premise).str(hypothesis);
    c.finish()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HeldOutCase {
    pub case: Digest,
    pub family: Digest,
    pub language: Domain,
    pub label: Verdict,
}
#[derive(Clone, Copy, Debug)]
pub struct ExamRow<'a> {
    pub premise: &'a str,
    pub hypothesis: &'a str,
    pub case: HeldOutCase,
}

pub(crate) fn cohort_pin(n: usize, cases: impl IntoIterator<Item = HeldOutCase>) -> Digest {
    let mut c = Canonical::new("SML_AGENTIC_NLI_HELD_OUT_V1");
    c.u64(n as u64);
    for r in cases {
        c.digest(&r.case)
            .digest(&r.family)
            .str(r.language.name())
            .u64(r.label as u64);
    }
    c.finish()
}

/// Freeze the independent cases/labels before model comparison. Publication
/// authority must pin the result separately from the learner.
pub fn held_out_pin(cases: &[HeldOutCase]) -> Digest {
    cohort_pin(cases.len(), cases.iter().copied())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{posit, tutor};
    #[test]
    fn tutor_inputs_survive_the_native_codec_and_bind_labels() {
        let pin = Digest::of(&[1; 16]);
        let model = posit::nli::restore(&[1; 16], pin).unwrap();
        let other = tutor::posit_nli::restore(&[1; 16], pin).unwrap();
        assert_eq!(
            model
                .predict("The lid closes.", "The lid closes.", None)
                .unwrap(),
            other
                .predict("The lid closes.", "The lid closes.", None)
                .unwrap()
        );
        assert!(posit::nli::restore(&[2; 16], pin).is_err());
        let mut row = tutor::agentic_learning::HeldOutCase {
            case: case_id("X", "Y"),
            family: Digest::of(b"family"),
            language: Domain::French,
            label: Verdict::Indeterminate,
        };
        let first = held_out_pin(&[row]);
        row.label = Verdict::Contradiction;
        assert_ne!(first, tutor::agentic_learning::held_out_pin(&[row]));
        assert_eq!(
            tutor::g25::query(posit::ROWS - 1).unwrap(),
            posit::query_mask(posit::ROWS - 1).unwrap()
        );
        assert_eq!(
            tutor::g25::query(posit::ROWS),
            Err(tutor::g25::Error::Bounds)
        );
    }
}

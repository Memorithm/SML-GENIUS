//! Shared immutable checkpoint representation used by the learner and
//! packed examiner. This module has no scheduling or publication authority.
use crate::anf_lesson::{decode_checkpoint, encode_checkpoint, evaluate, exam, monomials, AnfTask};
use sml_compose::{
    learn::Model,
    net::{Id, Net},
};

/// A learned lesson hypothesis: the witness ANF or a compositional circuit.
#[derive(Debug, Clone)]
pub enum Hypothesis {
    Anf {
        inputs: u8,
        degree: u8,
        coeffs: Vec<u64>,
    },
    Circuit {
        net: Net,
        root: Id,
    },
}

pub(crate) const CIRCUIT_MAGIC: &[u8] = b"SMLCMP01";

impl Hypothesis {
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        match self {
            Self::Anf {
                inputs,
                degree,
                coeffs,
            } => encode_checkpoint(*inputs, *degree, coeffs),
            Self::Circuit { net, root } => net.encode(*root),
        }
    }

    /// Decodes either checkpoint format, dispatching on its magic.
    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        if bytes.starts_with(CIRCUIT_MAGIC) {
            let (net, root) = Net::decode(bytes).map_err(|e| e.to_string())?;
            return Ok(Self::Circuit { net, root });
        }
        let (inputs, degree, coeffs) = decode_checkpoint(bytes).map_err(|e| e.to_string())?;
        Ok(Self::Anf {
            inputs,
            degree,
            coeffs,
        })
    }

    #[must_use]
    pub fn inputs(&self) -> u8 {
        match self {
            Self::Anf { inputs, .. } => *inputs,
            Self::Circuit { net, .. } => net.inputs(),
        }
    }

    /// `(correct, total)` against the task's own ANF oracle. The ANF branch
    /// is exactly the historical `exam`.
    #[must_use]
    pub fn exam(&self, task: &AnfTask, cases: &[u32]) -> (u64, u64) {
        match self {
            Self::Anf {
                inputs,
                degree,
                coeffs,
            } => exam(*inputs, *degree, coeffs, task, cases),
            Self::Circuit { net, root } => {
                let truth = monomials(task.inputs, task.max_degree);
                let correct = cases
                    .iter()
                    .filter(|&&x| {
                        net.eval(*root, u64::from(x)) == evaluate(&truth, &task.target, x)
                    })
                    .count();
                (correct as u64, cases.len() as u64)
            }
        }
    }

    /// The hypothesis as a reusable circuit (ANF monomials share prefixes).
    #[must_use]
    pub fn to_model(&self) -> Model {
        match self {
            Self::Circuit { net, root } => Model::new("prerequisite", net, *root),
            Self::Anf {
                inputs,
                degree,
                coeffs,
            } => {
                let mut net = Net::new(*inputs);
                let terms: Vec<Id> = monomials(*inputs, *degree)
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| coeffs.get(i / 64).is_some_and(|w| w >> (i % 64) & 1 == 1))
                    .map(|(_, &m)| net.monomial(u64::from(m)))
                    .collect();
                let root = net.xor_many(&terms);
                Model::new("prerequisite", &net, root)
            }
        }
    }
}

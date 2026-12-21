//! SML-Tutor supplies independently pinned weights to the native POSIT cycle.
use super::{Error, Population, VectorStep};
pub use coupled::Mode;
use sml_core::{
    mor::MorDecision,
    posit::{
        coupled::{self, Receipt, Source},
        Vector,
    },
};
pub type CycleError<E> = coupled::CycleError<E, Error>;
pub type G25Loop<'a, K, const D: usize, const Q: usize> =
    coupled::PositLoop<'a, K, D, Q, Population<'a>>;

impl Receipt for VectorStep {
    fn outputs(&self) -> impl Iterator<Item = (u32, Vector)> {
        self.outputs.iter().map(|o| (o.unit, o.value))
    }
}
impl Source for Population<'_> {
    type Receipt = VectorStep;
    type Error = Error;
    fn evaluate(&self, decision: &MorDecision, input: Vector) -> Result<VectorStep, Error> {
        Population::evaluate(self, decision, input)
    }
}

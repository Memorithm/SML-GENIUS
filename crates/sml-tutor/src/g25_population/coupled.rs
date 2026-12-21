//! Opt-in consumption of pinned vector outputs by the native SBG recurrence.
//! The caller owns admission of the generation and its task semantics.
use super::{Error, Population, VectorStep};
use sml_core::{
    pvp6_sbg_coupled::{CoupledSbgError, CoupledSbgLoop},
    semantic::{SemanticBitField, SemanticRewriteStep, SemanticRewriter, SemanticState},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mode {
    /// Same reads, computation and agreement checks. Keep the native value.
    Observe,
    /// Pass the entire agreed value to the current Delta-KV projection.
    Apply,
}

#[derive(Debug)]
pub enum CycleError<E> {
    Native(CoupledSbgError<E>),
    Population(Error),
    Disagreement,
    Width,
}

impl<E> From<CoupledSbgError<E>> for CycleError<E> {
    fn from(error: CoupledSbgError<E>) -> Self {
        Self::Native(error)
    }
}

/// A fresh, fixed-width model, one pinned catalog and a fixed mode per trajectory.
/// Without this adapter the original loop does no G25 reads or work.
#[derive(Clone)]
pub struct G25Loop<'a, K, const D: usize, const Q: usize> {
    model: CoupledSbgLoop<K, 256, D, Q>,
    population: &'a Population<'a>,
    mode: Mode,
    last: Option<VectorStep>,
}

impl<'a, K: SemanticRewriter<256> + Clone, const D: usize, const Q: usize> G25Loop<'a, K, D, Q> {
    pub fn new(
        model: CoupledSbgLoop<K, 256, D, Q>,
        population: &'a Population<'a>,
        mode: Mode,
    ) -> Result<Self, CoupledSbgError<K::Error>> {
        if !model.cycles().is_empty() {
            return Err(CoupledSbgError::NotFresh);
        }
        Ok(Self {
            model,
            population,
            mode,
            last: None,
        })
    }

    pub fn model(&self) -> &CoupledSbgLoop<K, 256, D, Q> {
        &self.model
    }

    /// Receipt of the last committed cycle only, even after a later refusal.
    pub fn last(&self) -> Option<&VectorStep> {
        self.last.as_ref()
    }
}

impl<K: SemanticRewriter<256> + Clone, const D: usize, const Q: usize> SemanticRewriter<256>
    for G25Loop<'_, K, D, Q>
{
    type Error = CycleError<K::Error>;

    fn rewrite(
        &mut self,
        state: &SemanticState<256>,
        depth: u32,
    ) -> Result<SemanticRewriteStep<256>, Self::Error> {
        let (step, receipt) = self.model.rewrite_with_value(
            state,
            depth,
            |decision, value| -> Result<_, Self::Error> {
                let mut input = [0; 32];
                for (bytes, word) in input.chunks_exact_mut(8).zip(value.words()) {
                    bytes.copy_from_slice(&word.to_le_bytes());
                }
                let result = self
                    .population
                    .evaluate(decision, input)
                    .map_err(CycleError::Population)?;
                let (first, rest) = result
                    .outputs
                    .split_first()
                    .ok_or(CycleError::Population(Error::Selection))?;
                if rest.iter().any(|other| other.value != first.value) {
                    return Err(CycleError::Disagreement);
                }
                let mut words = Vec::with_capacity(4);
                for chunk in first.value.chunks_exact(8) {
                    words.push(u64::from_le_bytes(
                        chunk.try_into().map_err(|_| CycleError::Width)?,
                    ));
                }
                let next = SemanticBitField::from_words(words).map_err(|_| CycleError::Width)?;
                if self.mode == Mode::Apply {
                    *value = next;
                }
                Ok(result)
            },
        )?;
        self.last = Some(receipt);
        Ok(step)
    }
}

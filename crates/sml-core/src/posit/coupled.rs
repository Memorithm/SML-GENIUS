//! Opt-in consumption of pinned vector outputs by the native SBG recurrence.
//! The caller owns admission of the generation and its task semantics.
use super::Vector;
use crate::{
    mor::MorDecision,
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

/// The source is responsible for admitting weights and enforcing its work quota.
/// This interface carries no ability to publish a checkpoint or certificate.
pub trait Source {
    type Receipt: Receipt + Clone;
    type Error;
    fn evaluate(&self, decision: &MorDecision, input: Vector)
        -> Result<Self::Receipt, Self::Error>;
}

pub trait Receipt {
    fn outputs(&self) -> impl Iterator<Item = (u32, Vector)>;
}

#[derive(Debug)]
pub enum CycleError<E, P> {
    Native(CoupledSbgError<E>),
    Population(P),
    Disagreement,
    ReceiptMismatch,
    Width,
}

impl<E, P> From<CoupledSbgError<E>> for CycleError<E, P> {
    fn from(error: CoupledSbgError<E>) -> Self {
        Self::Native(error)
    }
}

/// A fresh, fixed-width model, one pinned catalog and a fixed mode per trajectory.
/// Without this adapter the original loop does no G25 reads or work.
pub struct PositLoop<'a, K, const D: usize, const Q: usize, S: Source> {
    model: CoupledSbgLoop<K, 256, D, Q>,
    population: &'a S,
    mode: Mode,
    last: Option<S::Receipt>,
}

impl<K: Clone, const D: usize, const Q: usize, S: Source> Clone for PositLoop<'_, K, D, Q, S> {
    fn clone(&self) -> Self {
        Self {
            model: self.model.clone(),
            population: self.population,
            mode: self.mode,
            last: self.last.clone(),
        }
    }
}

impl<'a, K: SemanticRewriter<256> + Clone, const D: usize, const Q: usize, S: Source>
    PositLoop<'a, K, D, Q, S>
{
    pub fn new(
        model: CoupledSbgLoop<K, 256, D, Q>,
        population: &'a S,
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
    pub fn last(&self) -> Option<&S::Receipt> {
        self.last.as_ref()
    }
}

impl<K: SemanticRewriter<256> + Clone, const D: usize, const Q: usize, S: Source>
    SemanticRewriter<256> for PositLoop<'_, K, D, Q, S>
{
    type Error = CycleError<K::Error, S::Error>;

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
                let first = {
                    let mut outputs = result.outputs();
                    let mut agreed = None;
                    for page in &decision.selected_experts {
                        let Some((id, v)) = outputs.next() else {
                            return Err(CycleError::ReceiptMismatch);
                        };
                        if id != page.0 {
                            return Err(CycleError::ReceiptMismatch);
                        }
                        if agreed.is_some_and(|x| x != v) {
                            return Err(CycleError::Disagreement);
                        }
                        agreed = Some(v);
                    }
                    if outputs.next().is_some() {
                        return Err(CycleError::ReceiptMismatch);
                    }
                    agreed.ok_or(CycleError::ReceiptMismatch)?
                };
                let mut words = Vec::with_capacity(4);
                for chunk in first.chunks_exact(8) {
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

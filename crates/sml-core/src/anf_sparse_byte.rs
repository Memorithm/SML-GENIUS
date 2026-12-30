//! Matched ANF byte-level dense-KT versus sparse hierarchical-backoff scoring.
//! Both models consume exactly the same frozen recurrent trajectory and readout
//! wiring; sparse fitting sees training targets only.
mod local_swaps;
pub use local_swaps::reorder_for_sparse_backoff;

use std::fmt;

use crate::{
    anf_char::{CharAnfModel, CharMetrics, BYTE_BITS},
    anf_local::LocalAnfError,
    anf_local_incremental::{LaneData, ReadoutInput, Trajectory},
    anf_sparse_readout::{CompiledSparseBinaryReadout, SparseBinaryReadout, SparseReadoutError},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SparseByteError {
    Network(LocalAnfError),
    Sparse(SparseReadoutError),
    Shape,
}
impl fmt::Display for SparseByteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for SparseByteError {}

impl From<LocalAnfError> for SparseByteError {
    fn from(value: LocalAnfError) -> Self {
        Self::Network(value)
    }
}
impl From<SparseReadoutError> for SparseByteError {
    fn from(value: SparseReadoutError) -> Self {
        Self::Sparse(value)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SparseByteReadouts {
    pub bits: Vec<SparseBinaryReadout>,
}

/// Frozen per-bit predictors compiled at one alpha from fitted training counts.
/// Use the same model wiring as for [SparseByteReadouts::fit].
#[derive(Debug, Clone, PartialEq)]
pub struct CompiledSparseByteReadouts {
    pub bits: Vec<CompiledSparseBinaryReadout>,
}

fn address(
    spec: &crate::anf_local_incremental::ReadoutSpec,
    sources: &[u64],
    lane: u32,
    prefix: &[usize; BYTE_BITS],
) -> u64 {
    spec.inputs.iter().enumerate().fold(0u64, |a, (j, input)| {
        let value = match *input {
            ReadoutInput::Source(index) => (sources[index] >> lane) & 1,
            ReadoutInput::Target(index) => prefix[index] as u64,
        };
        a | (value << j)
    })
}

impl SparseByteReadouts {
    pub fn fit(model: &CharAnfModel, train: &LaneData) -> Result<Self, SparseByteError> {
        if model.readouts.len() != BYTE_BITS || train.target_bits != BYTE_BITS {
            return Err(SparseByteError::Shape);
        }
        let traj = Trajectory::simulate(&model.network, train)?;
        let mut rows = vec![Vec::new(); BYTE_BITS];
        let mut targets = vec![Vec::new(); BYTE_BITS];
        for (bi, block) in train.blocks.iter().enumerate() {
            for t in 0..block.steps {
                let sources = traj.row(bi, t);
                let target_words = &block.targets[t * BYTE_BITS..(t + 1) * BYTE_BITS];
                let mut lanes = block.valid;
                while lanes != 0 {
                    let lane = lanes.trailing_zeros();
                    lanes &= lanes - 1;
                    let mut prefix = [0usize; BYTE_BITS];
                    for b in 0..BYTE_BITS {
                        prefix[b] = ((target_words[b] >> lane) & 1) as usize;
                    }
                    for b in 0..BYTE_BITS {
                        rows[b].push(address(&model.readouts[b], sources, lane, &prefix));
                        targets[b].push(prefix[b] != 0);
                    }
                }
            }
        }
        let mut bits = Vec::with_capacity(BYTE_BITS);
        for b in 0..BYTE_BITS {
            bits.push(SparseBinaryReadout::fit(
                &rows[b],
                &targets[b],
                model.readouts[b].inputs.len(),
            )?);
        }
        Ok(Self { bits })
    }

    pub fn stored_contexts(&self) -> usize {
        self.bits
            .iter()
            .map(SparseBinaryReadout::stored_contexts)
            .sum()
    }

    /// Compile all eight heads for repeated scoring at a fixed alpha.
    /// The node budget includes all roots and is checked before any allocation.
    pub fn compile_with_alpha(
        &self,
        alpha: f64,
        max_nodes: usize,
    ) -> Result<CompiledSparseByteReadouts, SparseByteError> {
        if self.bits.len() != BYTE_BITS || !alpha.is_finite() || alpha <= 0.0 {
            return Err(SparseByteError::Shape);
        }
        self.bits
            .iter()
            .try_fold(max_nodes, |remaining, head| {
                remaining.checked_sub(head.stored_contexts())
            })
            .ok_or(SparseReadoutError::Overflow)?;
        let bits = self
            .bits
            .iter()
            .map(|head| head.compile_with_alpha(alpha, max_nodes))
            .collect::<Result<_, _>>()?;
        Ok(CompiledSparseByteReadouts { bits })
    }

    /// Fixed alpha=4.0 reference retained for backward compatibility.
    pub fn evaluate(
        &self,
        model: &CharAnfModel,
        data: &LaneData,
        argmax: bool,
    ) -> Result<CharMetrics, SparseByteError> {
        self.evaluate_with_alpha(model, data, argmax, 4.0)
    }

    /// Evaluate a frozen ANF network and train-fitted sparse counts.
    /// Callers select alpha on validation, not by inspecting the test result.
    pub fn evaluate_with_alpha(
        &self,
        model: &CharAnfModel,
        data: &LaneData,
        argmax: bool,
        alpha: f64,
    ) -> Result<CharMetrics, SparseByteError> {
        if !alpha.is_finite() || alpha <= 0.0 {
            return Err(SparseByteError::Shape);
        }
        score_bytes(&self.bits, model, data, argmax, |head, a| {
            head.predict_with_alpha(a, alpha)
        })
    }
}

impl CompiledSparseByteReadouts {
    pub fn stored_contexts(&self) -> usize {
        self.bits
            .iter()
            .map(CompiledSparseBinaryReadout::stored_contexts)
            .sum()
    }

    /// Storage of the compiled nodes, excluding the enclosing vectors.
    pub fn node_bytes(&self) -> usize {
        self.bits
            .iter()
            .map(CompiledSparseBinaryReadout::node_bytes)
            .sum()
    }

    pub fn evaluate(
        &self,
        model: &CharAnfModel,
        data: &LaneData,
        argmax: bool,
    ) -> Result<CharMetrics, SparseByteError> {
        score_bytes(
            &self.bits,
            model,
            data,
            argmax,
            CompiledSparseBinaryReadout::predict_one,
        )
    }
}

/// Exact 256-way argmax via the 255 unique chain-rule prefixes.
fn argmax_byte<B>(
    heads: &[B],
    model: &CharAnfModel,
    sources: &[u64],
    lane: u32,
    predict: &impl Fn(&B, u64) -> Result<f64, SparseReadoutError>,
) -> Result<usize, SparseByteError> {
    let mut logp = [0.0f64; 512];
    for (b, head) in heads.iter().enumerate() {
        for prefix in 0..(1usize << b) {
            let mut parent_bits = [0usize; BYTE_BITS];
            for (i, bit) in parent_bits.iter_mut().enumerate().take(b) {
                *bit = (prefix >> (b - 1 - i)) & 1;
            }
            let a = address(&model.readouts[b], sources, lane, &parent_bits);
            let p = predict(head, a)?;
            let base = logp[(1 << b) + prefix];
            let child = (2 << b) + (prefix << 1);
            logp[child] = base + (1.0 - p).log2();
            logp[child + 1] = base + p.log2();
        }
    }
    let best = (0..256usize).fold((0usize, f64::NEG_INFINITY), |acc, byte| {
        let score = logp[256 + byte];
        if score > acc.1 {
            (byte, score)
        } else {
            acc
        }
    });
    Ok(best.0)
}

fn score_bytes<B>(
    heads: &[B],
    model: &CharAnfModel,
    data: &LaneData,
    argmax: bool,
    predict: impl Fn(&B, u64) -> Result<f64, SparseReadoutError>,
) -> Result<CharMetrics, SparseByteError> {
    if heads.len() != BYTE_BITS
        || model.readouts.len() != BYTE_BITS
        || data.target_bits != BYTE_BITS
    {
        return Err(SparseByteError::Shape);
    }
    let traj = Trajectory::simulate(&model.network, data)?;
    let mut bits = 0.0f64;
    let mut correct = 0u64;
    let mut tokens = 0u64;
    for (bi, block) in data.blocks.iter().enumerate() {
        for t in 0..block.steps {
            let sources = traj.row(bi, t);
            let target_words = &block.targets[t * BYTE_BITS..(t + 1) * BYTE_BITS];
            let mut lanes = block.valid;
            while lanes != 0 {
                let lane = lanes.trailing_zeros();
                lanes &= lanes - 1;
                let mut actual = [0usize; BYTE_BITS];
                for (b, head) in heads.iter().enumerate() {
                    actual[b] = ((target_words[b] >> lane) & 1) as usize;
                    let a = address(&model.readouts[b], sources, lane, &actual);
                    let p = predict(head, a)?;
                    bits -= if actual[b] == 1 { p } else { 1.0 - p }.log2();
                }
                if argmax {
                    let prediction = argmax_byte(heads, model, sources, lane, &predict)?;
                    let truth = actual.iter().fold(0usize, |a, &b| (a << 1) | b);
                    correct += u64::from(prediction == truth);
                }
                tokens += 1;
            }
        }
    }
    Ok(CharMetrics {
        tokens,
        bits_per_byte: bits / tokens.max(1) as f64,
        accuracy: if argmax {
            correct as f64 / tokens.max(1) as f64
        } else {
            f64::NAN
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anf_char::{initial_network, pack_bytes, train, CharAnfConfig};
    use crate::anf_local_incremental::LaneBlock;
    #[test]
    fn sparse_byte_scoring_is_finite_deterministic_and_train_only() {
        let config = CharAnfConfig {
            free_gates: 8,
            lags: 1,
            fan_in: 4,
            context_bits: 4,
            max_readout_fan_in: 12,
            max_epochs: 0,
            ..CharAnfConfig::default()
        };
        let make = |shift: usize| {
            let steps = 32;
            let mut inputs = vec![0u64; steps * 8];
            let mut targets = vec![0u64; steps * 8];
            for t in 0..steps {
                for lane in 0..8 {
                    let x = ((t + lane + shift) % 7) as u8;
                    let y = ((t + lane + shift + 1) % 7) as u8;
                    for bit in 0..8 {
                        inputs[t * 8 + bit] |= u64::from((x >> bit) & 1) << lane;
                        targets[t * 8 + bit] |= u64::from((y >> (7 - bit)) & 1) << lane;
                    }
                }
            }
            LaneData {
                input_bits: 8,
                target_bits: 8,
                blocks: vec![LaneBlock {
                    steps,
                    inputs,
                    targets,
                    valid: 255,
                }],
            }
        };
        let training = make(0);
        let held_out = make(3);
        let report = train(config, &training, &held_out).unwrap();
        let before = report.model.clone();
        let sparse = SparseByteReadouts::fit(&report.model, &training).unwrap();
        let a = sparse.evaluate(&report.model, &held_out, true).unwrap();
        let b = sparse.evaluate(&report.model, &held_out, true).unwrap();
        let alpha_four = sparse
            .evaluate_with_alpha(&report.model, &held_out, true, 4.0)
            .unwrap();
        assert_eq!(a, b);
        assert_eq!(a, alpha_four);
        let traj = Trajectory::simulate(&report.model.network, &held_out).unwrap();
        let row = traj.row(0, 0);
        for alpha in [1.0, 4.0, 16.0] {
            let optimized = argmax_byte(&sparse.bits, &report.model, row, 0, &|head, a| {
                head.predict_with_alpha(a, alpha)
            })
            .unwrap();
            let mut reference = (0usize, f64::NEG_INFINITY);
            for byte in 0..256usize {
                let mut prefix = [0usize; BYTE_BITS];
                let mut lp = 0.0;
                for b in 0..BYTE_BITS {
                    prefix[b] = (byte >> (7 - b)) & 1;
                    let a = address(&report.model.readouts[b], row, 0, &prefix);
                    let p = sparse.bits[b].predict_with_alpha(a, alpha).unwrap();
                    lp += if prefix[b] == 1 { p } else { 1.0 - p }.log2();
                }
                if lp > reference.1 {
                    reference = (byte, lp);
                }
            }
            assert_eq!(optimized, reference.0);
        }
        for alpha in [0.5, 1.0, 2.0, 4.0, 8.0, 16.0, 32.0] {
            let scored = sparse
                .evaluate_with_alpha(&report.model, &held_out, false, alpha)
                .unwrap();
            assert!(scored.bits_per_byte.is_finite());
            assert_eq!(scored.tokens, a.tokens);
        }
        assert!(matches!(
            sparse.evaluate_with_alpha(&report.model, &held_out, false, 0.0),
            Err(SparseByteError::Shape)
        ));
        assert!(a.bits_per_byte.is_finite());
        assert!(a.bits_per_byte > 0.0);
        assert!(sparse.stored_contexts() > 0);
        assert_eq!(report.model, before);
        assert_eq!(initial_network(&config).unwrap().state_bits(), 16);
    }

    #[test]
    fn compiled_scoring_preserves_train_only_counts_and_exact_predictions() {
        let training = pack_bytes(&[0, 3, 5, 135, 128].repeat(64)).unwrap();
        let validation = pack_bytes(&[4, 7, 9].repeat(64)).unwrap();
        let held = pack_bytes(&[255, 254, 2, 1].repeat(64)).unwrap();
        let config = CharAnfConfig {
            lags: 1,
            free_gates: 0,
            context_bits: 3,
            max_epochs: 0,
            ..Default::default()
        };
        let model = train(config, &training, &validation).unwrap().model;
        let sparse = SparseByteReadouts::fit(&model, &training).unwrap();
        let before = sparse.clone();
        let budget = sparse.stored_contexts();
        for alpha in [0.5, 4.0, 16.0] {
            let mut compiled = sparse.compile_with_alpha(alpha, budget).unwrap();
            let frozen = compiled.clone();
            assert_eq!(compiled.stored_contexts(), budget);
            assert!(compiled.node_bytes() > 0);
            for (b, head) in compiled.bits.iter().enumerate() {
                assert_eq!(sparse.bits[b].training_samples(), 256);
                // Include unobserved prefixes as well as the training addresses.
                for row in 0..1u64 << model.readouts[b].inputs.len() {
                    let p = sparse.bits[b].predict_with_alpha(row, alpha).unwrap();
                    assert_eq!(head.predict_one(row).unwrap().to_bits(), p.to_bits());
                }
            }
            for argmax in [true, false] {
                let expected = sparse
                    .evaluate_with_alpha(&model, &held, argmax, alpha)
                    .unwrap();
                let observed = compiled.evaluate(&model, &held, argmax).unwrap();
                assert_eq!(observed.tokens, expected.tokens);
                assert_eq!(
                    observed.bits_per_byte.to_bits(),
                    expected.bits_per_byte.to_bits()
                );
                assert_eq!(observed.accuracy.to_bits(), expected.accuracy.to_bits());
            }
            assert_eq!(compiled, frozen);
            compiled.bits.pop();
            assert_eq!(
                compiled.evaluate(&model, &held, true),
                Err(SparseByteError::Shape)
            );
        }
        assert_eq!(sparse, before);
    }

    #[test]
    fn compilation_checks_the_total_budget_and_rejects_bad_inputs() {
        let head = SparseBinaryReadout::fit(&[0, 1], &[false, true], 1).unwrap();
        let mut sparse = SparseByteReadouts {
            bits: vec![head; BYTE_BITS],
        };
        let budget = sparse.stored_contexts();
        assert_eq!(budget, 3 * BYTE_BITS);
        for max_nodes in [0, budget - 1] {
            assert!(matches!(
                sparse.compile_with_alpha(4.0, max_nodes),
                Err(SparseByteError::Sparse(SparseReadoutError::Overflow))
            ));
        }
        for alpha in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert!(matches!(
                sparse.compile_with_alpha(alpha, budget),
                Err(SparseByteError::Shape)
            ));
        }
        sparse.bits.pop();
        assert!(matches!(
            sparse.compile_with_alpha(4.0, budget),
            Err(SparseByteError::Shape)
        ));
    }
}

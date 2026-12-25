//! Trainable extended-context Boolean residual over a frozen MSB byte prior.
//! The existing two-byte R3 atlas is never rewritten. Each older byte supplies
//! eight signed Boolean taps at its exact lag, learned by supervised gradient.
//! This reference is bounded CPU research, not a production language model.
use crate::{
    byte_factorization::ByteFactorization,
    elastic_ngram_paged_sha::{hex, Sha256},
    q4_checkpoint::Q4Checkpoint,
    sparse_gradient_atlas::QuantizedSparseAtlas,
};
use std::path::Path;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const HEADS: usize = 255;
const BITS: usize = 8;
const MAX_TRAIN_EXAMPLES: u64 = 100_000;
pub const WINDOWS: [usize; 5] = [2, 64, 128, 256, 512];
const WEIGHT_LIMIT: f32 = 8.0;
const SCHEMA: &[u8] = b"SML_R3_CONTEXT_RESIDUAL_V1\0";

pub trait MsbPrior {
    fn p1(&mut self, a: u8, b: u8, head: usize) -> Result<f64>;
}

/// The real prior is read-only and bound to three independent source pins.
/// It cannot be opened from an independent-bit checkpoint.
pub struct FrozenR3Prior {
    checkpoint: Q4Checkpoint,
    atlas: QuantizedSparseAtlas,
}

impl FrozenR3Prior {
    pub fn open(root: &Path, q4: &str, metrics: &str, manifest: &str) -> Result<Self> {
        fn canonical_pin(s: &str) -> bool {
            s.len() == 64
                && s.bytes().any(|b| b != b'0')
                && s.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        }
        if ![q4, metrics, manifest].into_iter().all(canonical_pin) {
            return Err("R3 context prior requires independent canonical pins".into());
        }
        let checkpoint = Q4Checkpoint::open_verified_pinned(root, q4)?;
        if checkpoint.metrics_sha256 != metrics
            || checkpoint.manifest_sha256 != manifest
            || checkpoint.factorization != ByteFactorization::MsbTree
            || checkpoint.config.total_parameters() > 50_000_896
        {
            return Err("R3 context prior identity/capacity mismatch".into());
        }
        let atlas = checkpoint.open_atlas()?;
        Ok(Self { checkpoint, atlas })
    }

    pub fn verify_unchanged(&self) -> Result<()> {
        let checkpoint =
            Q4Checkpoint::open_verified_pinned(&self.checkpoint.root, &self.checkpoint.q4_sha256)?;
        if checkpoint != self.checkpoint {
            return Err("frozen R3 parent changed".into());
        }
        Ok(())
    }

    pub fn page_loads(&self) -> u64 {
        self.atlas.page_loads()
    }

    /// The binding can be stored in a result manifest without modifying R3.
    pub fn binding(&self) -> String {
        let mut h = Sha256::default();
        for pin in [
            &self.checkpoint.q4_sha256,
            &self.checkpoint.metrics_sha256,
            &self.checkpoint.manifest_sha256,
        ] {
            h.update(pin.as_bytes());
        }
        hex(&h.finish())
    }
}

impl MsbPrior for FrozenR3Prior {
    fn p1(&mut self, a: u8, b: u8, head: usize) -> Result<f64> {
        self.atlas.probability(a, b, head)
    }
}

/// A uniform frozen prior for authored synthetic controls only.
pub struct UniformMsbPrior;
impl MsbPrior for UniformMsbPrior {
    fn p1(&mut self, _: u8, _: u8, head: usize) -> Result<f64> {
        if !(1..=HEADS).contains(&head) {
            return Err("invalid MSB head".into());
        }
        Ok(0.5)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TrainingAccounting {
    pub examples: u64,
    pub scalar_updates: u64,
}

pub struct ContextResidual {
    window: usize,
    per_head: usize,
    scale: f64,
    weights: Vec<f32>,
    accounting: TrainingAccounting,
}

fn signed_sum(weights: &[f32], byte: u8) -> f64 {
    weights.iter().enumerate().fold(0.0, |sum, (bit, &w)| {
        sum + if byte & (1 << bit) != 0 {
            f64::from(w)
        } else {
            -f64::from(w)
        }
    })
}

fn p_with_delta(prior: f64, delta: f64) -> Result<f64> {
    if !(0.0 < prior && prior < 1.0 && delta.is_finite()) {
        return Err("invalid residual probability input".into());
    }
    // Preserve the frozen prior bit-for-bit when the residual is zero,
    // including the two-byte baseline or short-context fallback.
    if delta == 0.0 {
        return Ok(prior);
    }
    let logit = (prior / (1.0 - prior)).ln() + delta;
    let score = logit.clamp(-16.0, 16.0);
    Ok(1.0 / (1.0 + (-score).exp()))
}

impl ContextResidual {
    pub fn new(window: usize) -> Result<Self> {
        if !WINDOWS.contains(&window) {
            return Err("unsupported context window".into());
        }
        let per_head = (window - 2) * BITS;
        let scale = if per_head == 0 {
            0.0
        } else {
            1.0 / (per_head as f64).sqrt()
        };
        Ok(Self {
            window,
            per_head,
            scale,
            weights: vec![0.0; HEADS * per_head],
            accounting: TrainingAccounting::default(),
        })
    }

    pub fn window(&self) -> usize {
        self.window
    }
    pub fn parameter_count(&self) -> usize {
        self.weights.len()
    }
    pub fn payload_bytes(&self) -> usize {
        self.weights.len() * std::mem::size_of::<f32>()
    }
    pub fn accounting(&self) -> TrainingAccounting {
        self.accounting
    }
    pub fn nonzero_parameters(&self) -> usize {
        self.weights.iter().filter(|&&w| w != 0.0).count()
    }

    /// Older bytes, nearest first, with exact position and no history before
    /// the selected window. The two newest bytes go to the frozen prior.
    fn older<'a>(&self, history: &'a [u8]) -> Result<&'a [u8]> {
        if history.len() < 2 {
            return Err("context needs two prior bytes".into());
        }
        let left = history.len().saturating_sub(self.window);
        Ok(&history[left..history.len() - 2])
    }

    fn header(&self, head: usize) -> Result<usize> {
        if !(1..=HEADS).contains(&head) {
            return Err("invalid MSB residual head".into());
        }
        Ok((head - 1) * self.per_head)
    }

    fn delta(&self, older: &[u8], head: usize) -> Result<f64> {
        let base = self.header(head)?;
        let mut sum = 0.0;
        for (lag, &byte) in older.iter().rev().enumerate() {
            let at = base + lag * BITS;
            sum += signed_sum(&self.weights[at..at + BITS], byte);
        }
        Ok(sum * self.scale)
    }

    pub fn probability(
        &self,
        prior: &mut impl MsbPrior,
        history: &[u8],
        head: usize,
    ) -> Result<f64> {
        let older = self.older(history)?;
        let a = history[history.len() - 2];
        let b = history[history.len() - 1];
        p_with_delta(prior.p1(a, b, head)?, self.delta(older, head)?)
    }

    pub fn log2_probability(
        &self,
        prior: &mut impl MsbPrior,
        history: &[u8],
        next: u8,
    ) -> Result<f64> {
        let mut score = 0.0;
        for (head, label) in ByteFactorization::MsbTree.decisions(next) {
            let p = self.probability(prior, history, head)?;
            score += if label { p.log2() } else { (1.0 - p).log2() };
        }
        Ok(score)
    }

    /// TRAIN-only gradient update. All eight parent probabilities and
    /// residuals are checked before any mutable weight is touched.
    pub fn train_example(
        &mut self,
        prior: &mut impl MsbPrior,
        history: &[u8],
        target: u8,
        learning_rate: f64,
    ) -> Result<f64> {
        if !(0.0 < learning_rate
            && learning_rate <= 1.0
            && self.accounting.examples < MAX_TRAIN_EXAMPLES)
        {
            return Err("context training envelope".into());
        }
        let older = self.older(history)?;
        let mut gradients = [(0usize, 0.0f32); 8];
        let mut loss = 0.0;
        for (i, (head, label)) in ByteFactorization::MsbTree
            .decisions(target)
            .into_iter()
            .enumerate()
        {
            let p = self.probability(prior, history, head)?;
            loss -= if label { p.log2() } else { (1.0 - p).log2() };
            let gradient = (learning_rate * (f64::from(u8::from(label)) - p) * self.scale) as f32;
            gradients[i] = (self.header(head)?, gradient);
        }
        let count = (older.len() * BITS * 8) as u64;
        let updates = self
            .accounting
            .scalar_updates
            .checked_add(count)
            .ok_or("training accounting overflow")?;
        for (base, step) in gradients {
            for (lag, &byte) in older.iter().rev().enumerate() {
                let at = base + lag * BITS;
                for (bit, w) in self.weights[at..at + BITS].iter_mut().enumerate() {
                    let change = if byte & (1 << bit) != 0 { step } else { -step };
                    *w = (*w + change).clamp(-WEIGHT_LIMIT, WEIGHT_LIMIT);
                }
            }
        }
        self.accounting.examples += 1;
        self.accounting.scalar_updates = updates;
        Ok(loss)
    }

    /// A deterministic digest includes the model version, trained window and
    /// actual weight payload. Compare before/after any held-out evaluation.
    pub fn weight_digest(&self) -> String {
        let mut h = Sha256::default();
        h.update(SCHEMA);
        h.update(&(self.window as u32).to_le_bytes());
        for w in &self.weights {
            h.update(&w.to_le_bytes());
        }
        hex(&h.finish())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_residual_and_short_history_preserve_parent() {
        struct Prior;
        impl MsbPrior for Prior {
            fn p1(&mut self, _: u8, _: u8, head: usize) -> Result<f64> {
                Ok((head as f64 + 0.5) / 256.)
            }
        }
        let mut p = Prior;
        for width in WINDOWS {
            let mut r = ContextResidual::new(width).unwrap();
            let history = vec![42; 512];
            for h in 1..=255 {
                assert_eq!(
                    r.probability(&mut p, &history, h).unwrap().to_bits(),
                    p.p1(42, 42, h).unwrap().to_bits()
                );
            }
            r.train_example(&mut p, &history, b'X', 0.25).unwrap();
            for h in 1..=255 {
                assert_eq!(
                    r.probability(&mut p, b"ab", h).unwrap().to_bits(),
                    p.p1(b'a', b'b', h).unwrap().to_bits()
                );
            }
        }
    }

    #[test]
    fn exact_window_boundary_and_normalized_byte_law() {
        let mut p = UniformMsbPrior;
        let mut r = ContextResidual::new(64).unwrap();
        let mut a = vec![0x20; 128];
        let mut b = a.clone();
        a[128 - 64] = 0x80;
        b[128 - 64] = 0x81;
        for _ in 0..128 {
            r.train_example(&mut p, &a, b'X', 0.4).unwrap();
            r.train_example(&mut p, &b, b'Y', 0.4).unwrap();
        }
        assert!(
            r.log2_probability(&mut p, &a, b'X').unwrap()
                > r.log2_probability(&mut p, &a, b'Y').unwrap()
        );
        assert!(
            r.log2_probability(&mut p, &b, b'Y').unwrap()
                > r.log2_probability(&mut p, &b, b'X').unwrap()
        );
        b.clone_from(&a);
        b[128 - 65] ^= 1; // outside 64
        let mut sum = 0.;
        let before = r.weight_digest();
        for next in 0..=255_u8 {
            let pa = r.log2_probability(&mut p, &a, next).unwrap();
            let pb = r.log2_probability(&mut p, &b, next).unwrap();
            assert_eq!(pa.to_bits(), pb.to_bits());
            sum += pa.exp2();
        }
        assert!((sum - 1.).abs() < 1e-10);
        assert_eq!(r.weight_digest(), before);
    }

    #[test]
    fn invalid_prior_or_budget_cannot_partial_update() {
        struct Bad;
        impl MsbPrior for Bad {
            fn p1(&mut self, _: u8, _: u8, head: usize) -> Result<f64> {
                if head > 1 {
                    Ok(f64::NAN)
                } else {
                    Ok(0.5)
                }
            }
        }
        let mut r = ContextResidual::new(64).unwrap();
        let before = r.weight_digest();
        assert!(r
            .train_example(&mut Bad, b"long history", b'X', 0.25)
            .is_err());
        assert_eq!(r.weight_digest(), before);
        assert_eq!(r.accounting().examples, 0);
        let mut p = UniformMsbPrior;
        assert!(r.train_example(&mut p, b"a", b'X', 0.25).is_err());
        assert!(r.train_example(&mut p, b"abc", b'X', f64::NAN).is_err());
        assert!(ContextResidual::new(63).is_err());
    }
}

//! Sparse contrastive Boolean residual for counterfactual Tutor lessons.
//! A feature is the exact eight-bit conjunction [byte at lag d == c].
//! Only observed differing lags and byte values are activated; irrelevant
//! shared history is never updated by a paired lesson. No hashing collision,
//! no modification of the frozen R3 prior and no semantic authority.
use crate::{
    byte_factorization::ByteFactorization,
    elastic_ngram_paged_sha::{hex, Sha256},
    r3_context_residual::{MsbPrior, Result, WINDOWS},
};
use std::collections::BTreeMap;

const HEADS: usize = 255;
const MAX_TRAIN_PAIRS: u64 = 100_000;
pub const MAX_FEATURES: usize = 262_144;
const LIMIT: f32 = 8.0;
const SCHEMA: &[u8] = b"SML_R3_CONTRASTIVE_CONTEXT_V1\0";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PairAccounting {
    pub pairs: u64,
    pub inaccessible_pairs: u64,
    pub scalar_updates: u64,
}

pub struct ContrastiveResidual {
    window: usize,
    /// Head -> exact lag -> exact byte equality coefficient.
    heads: Vec<BTreeMap<usize, BTreeMap<u8, f32>>>,
    features: usize,
    feature_limit: usize,
    accounting: PairAccounting,
}

fn combine(p: f64, delta: f64) -> Result<f64> {
    if !(0.0 < p && p < 1.0 && delta.is_finite()) {
        return Err("invalid contrastive probability".into());
    }
    if delta == 0.0 {
        return Ok(p);
    }
    let score = ((p / (1.0 - p)).ln() + delta).clamp(-16.0, 16.0);
    Ok(1.0 / (1.0 + (-score).exp()))
}

impl ContrastiveResidual {
    pub fn new(window: usize, feature_limit: usize) -> Result<Self> {
        if !WINDOWS.contains(&window) || !(1..=MAX_FEATURES).contains(&feature_limit) {
            return Err("contrastive context envelope".into());
        }
        Ok(Self {
            window,
            heads: (0..HEADS).map(|_| BTreeMap::new()).collect(),
            features: 0,
            feature_limit,
            accounting: PairAccounting::default(),
        })
    }
    pub fn feature_count(&self) -> usize {
        self.features
    }
    pub fn active_lag_head_pairs(&self) -> usize {
        self.heads.iter().map(BTreeMap::len).sum()
    }
    /// Exact logical key/value payload: u16 head + u16 lag + u8 byte + f32.
    /// This intentionally excludes BTreeMap and allocator overhead.
    pub fn logical_payload_bytes(&self) -> usize {
        self.features * 9
    }
    pub fn accounting(&self) -> PairAccounting {
        self.accounting
    }
    fn check_head(head: usize) -> Result<usize> {
        if !(1..=HEADS).contains(&head) {
            return Err("invalid contrastive head".into());
        }
        Ok(head - 1)
    }
    pub fn probability(
        &self,
        prior: &mut impl MsbPrior,
        history: &[u8],
        head: usize,
    ) -> Result<f64> {
        if history.len() < 2 {
            return Err("two prior bytes required".into());
        }
        let h = Self::check_head(head)?;
        let mut delta = 0.0;
        for (&lag, values) in &self.heads[h] {
            if lag <= history.len() {
                if let Some(&v) = values.get(&history[history.len() - lag]) {
                    delta += f64::from(v);
                }
            }
        }
        combine(
            prior.p1(history[history.len() - 2], history[history.len() - 1], head)?,
            delta,
        )
    }
    pub fn log2_probability(
        &self,
        prior: &mut impl MsbPrior,
        history: &[u8],
        target: u8,
    ) -> Result<f64> {
        let mut loss = 0.0;
        for (head, bit) in ByteFactorization::MsbTree.decisions(target) {
            let p = self.probability(prior, history, head)?;
            loss += if bit { p.log2() } else { (1.0 - p).log2() };
        }
        Ok(loss)
    }
    /// Supervise only the first shared MSB head where the target bytes differ.
    /// The two histories must have identical recent bytes and equal length.
    /// All checks and probability reads precede any update. When the evidence
    /// is outside the configured context, abstain from learning that lesson.
    pub fn train_pair(
        &mut self,
        prior: &mut impl MsbPrior,
        a: &[u8],
        ta: u8,
        b: &[u8],
        tb: u8,
        rate: f64,
    ) -> Result<bool> {
        if !(0.0 < rate && rate <= 1.0)
            || a.len() != b.len()
            || a.len() < 2
            || a[a.len() - 2..] != b[b.len() - 2..]
            || ta == tb
            || self.accounting.pairs >= MAX_TRAIN_PAIRS
        {
            return Err("invalid contrastive lesson".into());
        }
        let da = ByteFactorization::MsbTree.decisions(ta);
        let db = ByteFactorization::MsbTree.decisions(tb);
        let ((head, ba), (other, bb)) = da
            .into_iter()
            .zip(db)
            .find(|(x, y)| x.1 != y.1)
            .ok_or("no divergent target bit")?;
        if head != other {
            return Err("target head mismatch".into());
        }
        let h = Self::check_head(head)?;
        let diffs: Vec<_> = (3..=self.window.min(a.len()))
            .filter_map(|lag| {
                let x = a[a.len() - lag];
                let y = b[b.len() - lag];
                (x != y).then_some((lag, x, y))
            })
            .collect();
        if diffs.is_empty() {
            self.accounting.pairs += 1;
            self.accounting.inaccessible_pairs += 1;
            return Ok(false);
        }
        let mut required = 0usize;
        for &(lag, x, y) in &diffs {
            let m = self.heads[h].get(&lag);
            required += usize::from(m.is_none_or(|v| !v.contains_key(&x)));
            required += usize::from(m.is_none_or(|v| !v.contains_key(&y)));
        }
        if self
            .features
            .checked_add(required)
            .ok_or("feature overflow")?
            > self.feature_limit
        {
            return Err("contrastive feature budget".into());
        }
        let pa = self.probability(prior, a, head)?;
        let pb = self.probability(prior, b, head)?;
        // One gradient per distinct exact equality. Scaling by the number of
        // actual differences, not the configured window, avoids dilution
        // from large irrelevant histories.
        let s = rate / (diffs.len() as f64).sqrt();
        let ga = (s * (f64::from(u8::from(ba)) - pa)) as f32;
        let gb = (s * (f64::from(u8::from(bb)) - pb)) as f32;
        let next = self
            .accounting
            .scalar_updates
            .checked_add(2 * diffs.len() as u64)
            .ok_or("update overflow")?;
        for (lag, x, y) in diffs {
            let m = self.heads[h].entry(lag).or_default();
            let xw = m.entry(x).or_insert(0.0);
            *xw = (*xw + ga).clamp(-LIMIT, LIMIT);
            let yw = m.entry(y).or_insert(0.0);
            *yw = (*yw + gb).clamp(-LIMIT, LIMIT);
        }
        self.features += required;
        self.accounting.pairs += 1;
        self.accounting.scalar_updates = next;
        Ok(true)
    }
    pub fn weight_digest(&self) -> String {
        let mut h = Sha256::default();
        h.update(SCHEMA);
        h.update(&(self.window as u16).to_le_bytes());
        for (head, lags) in self.heads.iter().enumerate() {
            for (lag, values) in lags {
                for (&byte, &value) in values {
                    h.update(&((head + 1) as u16).to_le_bytes());
                    h.update(&(*lag as u16).to_le_bytes());
                    h.update(&[byte]);
                    h.update(&value.to_le_bytes());
                }
            }
        }
        hex(&h.finish())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::r3_context_residual::UniformMsbPrior;
    #[test]
    fn exact_differing_lag_learned_and_unseen_fillers_ignored() {
        let mut p = UniformMsbPrior;
        let mut r = ContrastiveResidual::new(64, 100).unwrap();
        let mut a = vec![42; 128];
        let mut b = a.clone();
        a[128 - 48] = 0x80;
        b[128 - 48] = 0x81;
        for _ in 0..64 {
            assert!(r.train_pair(&mut p, &a, b'X', &b, b'Y', 0.4).unwrap());
        }
        assert_eq!(r.feature_count(), 2);
        assert_eq!(r.active_lag_head_pairs(), 1);
        // New filler bytes at all non-informative positions.
        a.fill(53);
        b.fill(53);
        a[128 - 48] = 0x80;
        b[128 - 48] = 0x81;
        assert!(
            r.log2_probability(&mut p, &a, b'X').unwrap()
                > r.log2_probability(&mut p, &a, b'Y').unwrap()
        );
        assert!(
            r.log2_probability(&mut p, &b, b'Y').unwrap()
                > r.log2_probability(&mut p, &b, b'X').unwrap()
        );
        a[128 - 48] = 53;
        for h in 1..=255 {
            assert_eq!(
                r.probability(&mut p, &a, h).unwrap().to_bits(),
                0.5f64.to_bits()
            );
        }
        let before = r.weight_digest();
        let sum = (0..=255u8)
            .map(|x| r.log2_probability(&mut p, &b, x).unwrap().exp2())
            .sum::<f64>();
        assert!((sum - 1.).abs() < 1e-10);
        assert_eq!(before, r.weight_digest());
    }
    #[test]
    fn inaccessible_cue_and_bad_pair_cannot_write() {
        let mut p = UniformMsbPrior;
        let mut r = ContrastiveResidual::new(64, 100).unwrap();
        let mut a = vec![42; 128];
        let mut b = a.clone();
        a[128 - 96] = 0x80;
        b[128 - 96] = 0x81;
        let before = r.weight_digest();
        assert!(!r.train_pair(&mut p, &a, b'X', &b, b'Y', 0.4).unwrap());
        assert_eq!(r.accounting().inaccessible_pairs, 1);
        assert_eq!(before, r.weight_digest());
        b[127] ^= 1;
        assert!(r.train_pair(&mut p, &a, b'X', &b, b'Y', 0.4).is_err());
        assert_eq!(before, r.weight_digest());
    }
    #[test]
    fn capacity_refusal_is_atomic() {
        let mut p = UniformMsbPrior;
        let mut r = ContrastiveResidual::new(64, 1).unwrap();
        let a = b"AAA: ";
        let b = b"ABA: ";
        let before = r.weight_digest();
        assert!(r.train_pair(&mut p, a, b'X', b, b'Y', 0.4).is_err());
        assert_eq!(r.feature_count(), 0);
        assert_eq!(r.accounting().pairs, 0);
        assert_eq!(before, r.weight_digest());
    }
}

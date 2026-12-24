//! Labelled Boolean samples with bit-sliced input columns.

use crate::bits::Col;

/// Deterministic SplitMix64 generator (no external dependency).
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    #[must_use]
    pub const fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform integer in `0..bound` (`bound > 0`), rejection-sampled.
    pub fn below(&mut self, bound: u64) -> u64 {
        let zone = u64::MAX - (u64::MAX % bound);
        loop {
            let r = self.next_u64();
            if r < zone {
                return r % bound;
            }
        }
    }

    /// Bernoulli(p) draw.
    pub fn chance(&mut self, p: f64) -> bool {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64 <= p
    }
}

/// Supervised rows over `n <= 64` Boolean inputs.
#[derive(Debug, Clone)]
pub struct Dataset {
    n: u8,
    xs: Vec<u64>,
    y: Col,
    vars: Vec<Col>,
}

impl Dataset {
    /// Builds a dataset; bits of `xs` at or above `n` must be clear.
    #[must_use]
    pub fn new(n: u8, xs: Vec<u64>, ys: &[bool]) -> Self {
        assert!(n <= 64 && xs.len() == ys.len());
        let mask = if n == 64 { u64::MAX } else { (1u64 << n) - 1 };
        assert!(xs.iter().all(|&x| x & !mask == 0), "input bit above n");
        let y = Col::from_fn(xs.len(), |r| ys[r]);
        let vars = (0..n)
            .map(|i| Col::from_fn(xs.len(), |r| xs[r] >> i & 1 == 1))
            .collect();
        Self { n, xs, y, vars }
    }

    /// Labels every point with `oracle`.
    pub fn labelled(n: u8, xs: Vec<u64>, oracle: impl Fn(u64) -> bool) -> Self {
        let ys: Vec<bool> = xs.iter().map(|&x| oracle(x)).collect();
        Self::new(n, xs, &ys)
    }

    #[must_use]
    pub const fn inputs(&self) -> u8 {
        self.n
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.xs.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.xs.is_empty()
    }

    #[must_use]
    pub fn xs(&self) -> &[u64] {
        &self.xs
    }

    #[must_use]
    pub const fn y(&self) -> &Col {
        &self.y
    }

    #[must_use]
    pub fn vars(&self) -> &[Col] {
        &self.vars
    }

    /// Rows selected by index.
    #[must_use]
    pub fn subset(&self, rows: &[usize]) -> Self {
        let xs = rows.iter().map(|&r| self.xs[r]).collect();
        let ys: Vec<bool> = rows.iter().map(|&r| self.y.get(r)).collect();
        Self::new(self.n, xs, &ys)
    }

    /// Deterministic fit/holdout split: every `k`-th row goes to holdout.
    #[must_use]
    pub fn split_every(&self, k: usize) -> (Self, Self) {
        let (hold, fit): (Vec<usize>, Vec<usize>) = (0..self.len()).partition(|r| r % k == k - 1);
        (self.subset(&fit), self.subset(&hold))
    }

    /// Flips each label independently with probability `p` (TRAIN noise).
    #[must_use]
    pub fn with_label_noise(&self, p: f64, seed: u64) -> Self {
        let mut rng = Rng::new(seed);
        let ys: Vec<bool> = (0..self.len())
            .map(|r| self.y.get(r) ^ rng.chance(p))
            .collect();
        Self::new(self.n, self.xs.clone(), &ys)
    }
}

/// Input distribution for sampling.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Dist {
    /// Every point equally likely.
    Uniform,
    /// Each bit is 1 with probability `p` (used for out-of-domain tests).
    Biased(f64),
}

/// Draws disjoint point sets of the requested sizes (no point repeats across
/// or within sets). Panics if the domain is too small.
#[must_use]
pub fn sample_disjoint(n: u8, sizes: &[(usize, Dist)], seed: u64) -> Vec<Vec<u64>> {
    let total: usize = sizes.iter().map(|s| s.0).sum();
    if n < 64 {
        assert!((total as u128) <= (1u128 << n), "domain too small");
    }
    let mut rng = Rng::new(seed);
    let mut seen = std::collections::HashSet::with_capacity(total);
    let mask = if n == 64 { u64::MAX } else { (1u64 << n) - 1 };
    sizes
        .iter()
        .map(|&(count, dist)| {
            let mut out = Vec::with_capacity(count);
            while out.len() < count {
                let x = match dist {
                    Dist::Uniform => rng.next_u64() & mask,
                    Dist::Biased(p) => {
                        (0..n).fold(0u64, |acc, i| acc | (u64::from(rng.chance(p)) << i))
                    }
                };
                if seen.insert(x) {
                    out.push(x);
                }
            }
            out
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_are_disjoint_and_split_is_deterministic() {
        let sets = sample_disjoint(10, &[(300, Dist::Uniform), (200, Dist::Biased(0.2))], 7);
        let mut all: Vec<u64> = sets.concat();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), 500);
        let d = Dataset::labelled(10, sets[0].clone(), |x| x & 1 == 1);
        let (fit, hold) = d.split_every(5);
        assert_eq!(fit.len() + hold.len(), 300);
        assert_eq!(hold.len(), 60);
        assert_eq!(d.vars()[0], *d.y());
        let noisy = d.with_label_noise(0.1, 3);
        let flips = noisy.y().xor(d.y()).count_ones();
        assert!(flips > 10 && flips < 60, "{flips}");
    }
}

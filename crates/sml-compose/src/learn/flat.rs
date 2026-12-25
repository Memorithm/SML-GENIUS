//! Flat ANF learners: one XOR layer over a fixed monomial universe.
//!
//! [`DenseAnf`] mirrors the SML-Tutor witness (`sml_core::tutor::anf_lesson`):
//! all monomials of degree `<= d` over every input, exact GF(2) elimination,
//! abstention unless every coefficient is determined. [`SparseAnf`] first
//! screens a variable support from TRAIN Walsh statistics, then runs the same
//! elimination over monomials of that support only.

use super::{linear_fit, FitContext, Model, StructureLearner};
use crate::bits::Col;
use crate::data::Dataset;
use crate::net::{Id, Net};

/// Monomial masks over `support` with degree `<= d`, in increasing degree.
#[must_use]
pub fn monomial_masks(support: &[u8], d: u32) -> Vec<u64> {
    let mut out = vec![0u64];
    let mut frontier = vec![(0u64, 0usize)];
    for _ in 0..d {
        let mut next = Vec::new();
        for &(m, start) in &frontier {
            for (j, &v) in support.iter().enumerate().skip(start) {
                let mm = m | 1u64 << v;
                out.push(mm);
                next.push((mm, j + 1));
            }
        }
        frontier = next;
    }
    out
}

/// Number of monomials of degree `<= d` over `s` variables.
#[must_use]
pub fn monomial_count(s: usize, d: u32) -> u128 {
    let mut total = 0u128;
    let mut c = 1u128;
    for k in 0..=d as usize {
        if k > s {
            break;
        }
        if k > 0 {
            c = c * (s - k + 1) as u128 / k as u128;
        }
        total += c;
    }
    total
}

fn fit_monomials(name: String, data: &Dataset, ctx: &FitContext, masks: &[u64]) -> Option<Model> {
    if masks.len() > data.len() {
        return None;
    }
    let cols: Vec<Col> = masks
        .iter()
        .map(|&m| {
            let mut c = Col::ones(data.len());
            for i in 0..data.inputs() {
                if m >> i & 1 == 1 {
                    c = c.and(&data.vars()[i as usize]);
                }
            }
            c
        })
        .collect();
    let refs: Vec<&Col> = cols.iter().collect();
    let coeffs = linear_fit(&refs, data.y(), &Col::ones(data.len()), ctx, true)?;
    let mut net = Net::new(data.inputs());
    let terms: Vec<Id> = masks
        .iter()
        .zip(&coeffs)
        .filter(|(_, &c)| c)
        .map(|(&m, _)| net.monomial(m))
        .collect();
    let root = net.xor_many(&terms);
    Some(Model::new(name, &net, root))
}

/// Dense ANF of degree `<= degree` over all inputs (the Tutor witness shape).
#[derive(Debug, Clone, Copy)]
pub struct DenseAnf {
    pub degree: u32,
}

impl StructureLearner for DenseAnf {
    fn name(&self) -> String {
        format!("dense-anf-d{}", self.degree)
    }

    fn fit(&self, data: &Dataset, ctx: &FitContext) -> Option<Model> {
        let all: Vec<u8> = (0..data.inputs()).collect();
        if monomial_count(all.len(), self.degree) > data.len() as u128 {
            return None;
        }
        fit_monomials(self.name(), data, ctx, &monomial_masks(&all, self.degree))
    }
}

/// Per-variable interaction score from TRAIN only: the largest absolute
/// Walsh correlation of the label with `x_i` or with `x_i XOR x_j`. Order-2
/// terms expose pairwise interactions with no marginal correlation.
#[must_use]
pub fn screen(data: &Dataset) -> Vec<f64> {
    let n = data.inputs() as usize;
    let m = data.len().max(1) as f64;
    let y = data.y();
    let corr = |c: &Col| (2.0 * (m - c.xor(y).count_ones() as f64) / m - 1.0).abs();
    let mut score: Vec<f64> = data.vars().iter().map(corr).collect();
    for i in 0..n {
        for j in i + 1..n {
            let s = corr(&data.vars()[i].xor(&data.vars()[j]));
            score[i] = score[i].max(s);
            score[j] = score[j].max(s);
        }
    }
    score
}

/// Indices of the `k` best-screened variables (ties by index), sorted.
#[must_use]
pub fn top_support(score: &[f64], k: usize) -> Vec<u8> {
    let mut idx: Vec<u8> = (0..score.len() as u8).collect();
    idx.sort_by(|&a, &b| {
        score[b as usize]
            .partial_cmp(&score[a as usize])
            .unwrap_or(core::cmp::Ordering::Equal)
            .then(a.cmp(&b))
    });
    idx.truncate(k);
    idx.sort_unstable();
    idx
}

/// Sparse ANF over a screened support. The support size is the largest one
/// whose monomial universe still fits in the TRAIN rows (minus the margin).
#[derive(Debug, Clone, Copy)]
pub struct SparseAnf {
    pub degree: u32,
}

impl StructureLearner for SparseAnf {
    fn name(&self) -> String {
        format!("sparse-anf-d{}", self.degree)
    }

    fn fit(&self, data: &Dataset, ctx: &FitContext) -> Option<Model> {
        let n = data.inputs() as usize;
        let room = data.len().saturating_sub(ctx.margin) as u128;
        let mut s = 0usize;
        while s < n && monomial_count(s + 1, self.degree) <= room {
            s += 1;
        }
        if s == 0 {
            return None;
        }
        let scores = screen(data);
        let fit_support = |k| {
            let support = top_support(&scores, k);
            fit_monomials(
                self.name(),
                data,
                ctx,
                &monomial_masks(&support, self.degree),
            )
        };
        // Enough rows for every column does not imply full rank (constant
        // or dependent inputs are common). Keep the original maximal fit
        // exactly when it succeeds. Otherwise try one smaller screened
        // support, without weakening margin or full-rank requirements.
        // At most one extra fit, strictly fewer monomials than before.
        fit_support(s).or_else(|| {
            if s > 1 && ctx.noise == 0.0 {
                fit_support(s - 1)
            } else {
                None
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monomial_universe_counts() {
        let s: Vec<u8> = (0..6).collect();
        assert_eq!(monomial_masks(&s, 2).len(), 1 + 6 + 15);
        assert_eq!(monomial_count(6, 2), 22);
        assert_eq!(monomial_count(12, 12), 4096);
    }

    #[test]
    fn dense_anf_learns_its_own_class_and_abstains_when_short() {
        let n = 8u8;
        let f = |x: u64| (x & 3 == 3) ^ (x >> 5 & 1 == 1);
        let xs: Vec<u64> = (0..256).collect();
        let d = Dataset::labelled(n, xs, f);
        let ctx = FitContext::exact(n);
        let m = DenseAnf { degree: 2 }.fit(&d, &ctx).unwrap();
        assert!((0..256).all(|x| m.eval(x) == f(x)));
        let small = d.subset(&(0..30).collect::<Vec<_>>());
        assert!(DenseAnf { degree: 2 }.fit(&small, &ctx).is_none());
    }

    #[test]
    fn sparse_rank_failure_can_retry_one_smaller_screened_support() {
        let n = 6;
        let oracle = |x: u64| (x & 3).count_ones() % 2 == 1;
        // x5 is constant in TRAIN, yet the maximum support includes it.
        // In the independent half of the truth table x5 is 1 instead.
        let train = Dataset::labelled(n, (0..32).collect(), oracle);
        let independent = Dataset::labelled(n, (32..64).collect(), oracle);
        let ctx = FitContext::exact(n);
        let learner = SparseAnf { degree: 2 };
        assert_eq!(top_support(&screen(&train), 6), vec![0, 1, 2, 3, 4, 5]);
        assert!(fit_monomials(
            learner.name(),
            &train,
            &ctx,
            &monomial_masks(&[0, 1, 2, 3, 4, 5], 2),
        )
        .is_none());
        let fitted = learner
            .fit(&train, &ctx)
            .expect("smaller identifiable support");
        assert_eq!(fitted.accuracy(&train), 1.0);
        assert_eq!(fitted.accuracy(&independent), 1.0);

        // A contradictory copy of one TRAIN row remains inadmissible.
        let mut xs = train.xs().to_vec();
        let mut ys: Vec<_> = xs.iter().copied().map(oracle).collect();
        xs.push(0);
        ys.push(true);
        assert!(learner.fit(&Dataset::new(n, xs, &ys), &ctx).is_none());
        assert!(learner
            .fit(&Dataset::labelled(n, (0..5).collect(), oracle), &ctx)
            .is_none());

        // Preserve the original circuit bytes on a full-rank TRAIN roster.
        let full = Dataset::labelled(n, (0..64).collect(), oracle);
        let first = fit_monomials(
            learner.name(),
            &full,
            &ctx,
            &monomial_masks(&[0, 1, 2, 3, 4, 5], 2),
        )
        .unwrap();
        let current = learner.fit(&full, &ctx).unwrap();
        assert_eq!(
            first.net.encode(first.root),
            current.net.encode(current.root)
        );
    }
}

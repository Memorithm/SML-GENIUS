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
        let support = top_support(&screen(data), s);
        fit_monomials(
            self.name(),
            data,
            ctx,
            &monomial_masks(&support, self.degree),
        )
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
}

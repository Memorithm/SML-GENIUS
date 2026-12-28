//! Compositional structure learner (CSL).
//!
//! The hypothesis is a hash-consed circuit built from three moves, tried in
//! order on every region (a subset of TRAIN rows):
//!
//! 1. **Linear readout.** Exact GF(2) elimination over `{1, x_i, library
//!    features}`. Any parity, of any order, is solved here without needing a
//!    marginal or low-order correlation.
//! 2. **Certified affine factors.** The affine forms that vanish on every
//!    positive row of the region (its GF(2) affine hull) are exact factors:
//!    `f = prod (1 + L_i) * g`. Symmetrically for negative rows,
//!    `f = 1 + prod (1 + L_i) * (1 + g)`. The product is built once and the
//!    remainder `g` is learned on the hull only. Products of parities, whose
//!    flat ANF has exponentially many monomials, become a few gates.
//! 3. **Pivot split.** `f = f0 + p * (f0 + f1)` on a pivot `p` (an input or a
//!    library feature) chosen by one-step look-ahead: the pivot whose
//!    children are solved by moves 1-2 wins. Identical children collapse
//!    through hash-consing, so a sub-function learned on two branches is
//!    stored once.
//!
//! Every accepted linear fit or factor needs `rows >= rank + margin`
//! (an Occam bound against spurious GF(2) structure). Insufficient evidence
//! returns `None` (abstention), never a guess.

use super::{
    flat::SparseAnf, linear_fit_with_margin, portfolio, Budget, FitContext, Model, StructureLearner,
};
use crate::bits::Col;
use crate::data::Dataset;
use crate::gf2;
use crate::net::{Id, Net};

/// Weight-2 affine pivot candidates examined per split.
const PAIR_PIVOTS: usize = 16;

/// Search limits of the compositional learner.
#[derive(Debug, Clone, Copy)]
pub struct ComposeConfig {
    pub max_depth: u32,
    /// Maximum number of region visits (bounds learning time).
    pub max_calls: usize,
    /// Maximum reachable gates of the result.
    pub max_gates: u64,
    pub use_factors: bool,
    pub use_splits: bool,
    /// Lift the linear readout with pairwise products of the region's most
    /// interacting inputs when the region holds enough rows.
    pub lift_pairs: bool,
}

impl Default for ComposeConfig {
    fn default() -> Self {
        Self {
            max_depth: 10,
            max_calls: 4096,
            max_gates: 4096,
            use_factors: true,
            use_splits: true,
            lift_pairs: true,
        }
    }
}

/// The compositional learner.
#[derive(Debug, Clone, Copy, Default)]
pub struct Compose {
    pub cfg: ComposeConfig,
}

impl StructureLearner for Compose {
    fn name(&self) -> String {
        let mut s = String::from("compose");
        if !self.cfg.use_factors {
            s.push_str("-nofactor");
        }
        if !self.cfg.use_splits {
            s.push_str("-nosplit");
        }
        if !self.cfg.lift_pairs {
            s.push_str("-nolift");
        }
        s
    }

    fn fit(&self, data: &Dataset, ctx: &FitContext) -> Option<Model> {
        let n = data.inputs();
        let mut net = Net::new(n);
        let lib_roots: Vec<Id> = ctx
            .library
            .features
            .iter()
            .map(|&f| ctx.library.net.import_into(f, &mut net))
            .collect();
        let lib_cols = net.eval_cols(&lib_roots, data.vars());
        let mut basis: Vec<(Id, Col)> = vec![(Net::ONE, Col::ones(data.len()))];
        for i in 0..n {
            basis.push((net.var(i), data.vars()[i as usize].clone()));
        }
        for (id, c) in lib_roots.iter().zip(lib_cols) {
            if !basis.iter().any(|(_, b)| *b == c) {
                basis.push((*id, c));
            }
        }
        let mut st = State {
            data,
            ctx,
            cfg: &self.cfg,
            net,
            basis,
            pivots: lib_roots,
            calls: 0,
            tests: 0,
        };
        let root = st.fit(&Col::ones(data.len()), 0)?;
        let model = Model::new(self.name(), &st.net, root);
        (model.cost().gates <= self.cfg.max_gates).then_some(model)
    }
}

/// Tutor's exact TRAIN-only representation choice, with one bounded
/// alternative when the historical exact portfolio abstains. Existing exact
/// choices are returned unchanged; the fallback disables greedy factors but
/// retains the same depth, visit, gate, margin and accuracy constraints.
#[must_use]
pub fn exact_portfolio_with_factor_fallback(
    data: &Dataset,
    ctx: &FitContext,
    budget: &Budget,
    holdout_every: usize,
) -> Option<Model> {
    // Model::accuracy(empty) is 1.0; do not mistake an empty holdout for
    // independent evidence. The caller's final DEV/TEST/TESTTEST is separate.
    if ctx.noise != 0.0 || holdout_every < 2 || data.len() < holdout_every {
        return None;
    }
    let compose = Compose::default();
    let sparse2 = SparseAnf { degree: 2 };
    let sparse3 = SparseAnf { degree: 3 };
    let historical: [&dyn StructureLearner; 3] = [&compose, &sparse2, &sparse3];
    let exact = |learners: &[&dyn StructureLearner]| {
        portfolio(learners, data, ctx, budget, holdout_every, 1.0)
            .chosen
            .filter(|m| m.accuracy(data) == 1.0 && budget.admits(&m.cost()))
    };
    exact(&historical).or_else(|| {
        let nofactor = Compose {
            cfg: ComposeConfig {
                use_factors: false,
                ..ComposeConfig::default()
            },
        };
        exact(&[&nofactor])
    })
}

struct State<'a> {
    data: &'a Dataset,
    ctx: &'a FitContext,
    cfg: &'a ComposeConfig,
    net: Net,
    basis: Vec<(Id, Col)>,
    pivots: Vec<Id>,
    calls: usize,
    /// Structural hypotheses tested so far (linear fits and hulls).
    tests: usize,
}

enum Factor {
    /// `f = h * g`, `g` learned on `h`.
    Pos(Id, Col),
    /// `f = 1 + h * (1 + g)`, `g` learned on `h`.
    Neg(Id, Col),
}

impl State<'_> {
    fn y(&self) -> &Col {
        self.data.y()
    }

    /// Evidence margin paid for multiple testing: the base margin plus
    /// `log2` of the number of structural hypotheses tested so far, so the
    /// chance of accepting a spurious exact fit stays near `2^-margin` for
    /// the whole search rather than per test.
    fn margin(&mut self) -> usize {
        self.tests += 1;
        self.ctx.margin + (usize::BITS - self.tests.leading_zeros()) as usize
    }

    fn constant(&self, mask: &Col) -> Option<Id> {
        let rows = mask.count_ones();
        let ones = self.y().and_count(mask);
        let tol = (self.ctx.noise * rows as f64).floor() as usize;
        if ones <= tol {
            Some(Net::ZERO)
        } else if rows - ones <= tol {
            Some(Net::ONE)
        } else {
            None
        }
    }

    fn linear(&mut self, mask: &Col) -> Option<Id> {
        let margin = self.margin();
        let cols: Vec<&Col> = self.basis.iter().map(|(_, c)| c).collect();
        if let Some(coeffs) = linear_fit_with_margin(&cols, self.y(), mask, self.ctx, false, margin)
        {
            let ids: Vec<Id> = self
                .basis
                .iter()
                .zip(&coeffs)
                .filter(|(_, &c)| c)
                .map(|((id, _), _)| *id)
                .collect();
            return Some(self.net.xor_many(&ids));
        }
        let pairs = self.lift_pairs_for(mask);
        if pairs.is_empty() {
            return None;
        }
        let prods: Vec<Col> = pairs
            .iter()
            .map(|&(i, j)| self.data.vars()[i as usize].and(&self.data.vars()[j as usize]))
            .collect();
        let margin = self.margin();
        let mut cols: Vec<&Col> = self.basis.iter().map(|(_, c)| c).collect();
        cols.extend(prods.iter());
        let coeffs = linear_fit_with_margin(&cols, self.y(), mask, self.ctx, false, margin)?;
        let mut ids: Vec<Id> = Vec::new();
        for (k, &c) in coeffs.iter().enumerate() {
            if !c {
                continue;
            }
            if k < self.basis.len() {
                ids.push(self.basis[k].0);
            } else {
                let (i, j) = pairs[k - self.basis.len()];
                let (a, b) = (self.net.var(i), self.net.var(j));
                ids.push(self.net.and(a, b));
            }
        }
        Some(self.net.xor_many(&ids))
    }

    /// Pairwise products over the region's top-screened non-constant inputs,
    /// as many as the region's rows can certify.
    fn lift_pairs_for(&self, mask: &Col) -> Vec<(u8, u8)> {
        if !self.cfg.lift_pairs {
            return Vec::new();
        }
        let rows = mask.count_ones();
        let room = rows.saturating_sub(self.basis.len() + self.ctx.margin + 4);
        let score = self.region_screen(mask);
        let mut active: Vec<u8> = (0..self.data.inputs())
            .filter(|&i| score[i as usize] >= 0.0)
            .collect();
        active.sort_by(|&a, &b| {
            score[b as usize]
                .partial_cmp(&score[a as usize])
                .unwrap_or(core::cmp::Ordering::Equal)
                .then(a.cmp(&b))
        });
        let mut s = active.len();
        while s >= 2 && s * (s - 1) / 2 > room {
            s -= 1;
        }
        if s < 2 {
            return Vec::new();
        }
        let mut sel = active[..s].to_vec();
        sel.sort_unstable();
        let mut out = Vec::new();
        for a in 0..sel.len() {
            for b in a + 1..sel.len() {
                out.push((sel[a], sel[b]));
            }
        }
        out
    }

    /// Region-restricted order-1/2 Walsh screening. Inputs constant on the
    /// region score -1 (they cannot carry an interaction there).
    fn region_screen(&self, mask: &Col) -> Vec<f64> {
        let rows = mask.count_ones();
        let vars = self.data.vars();
        let y = self.y();
        let m = rows.max(1) as f64;
        let corr = |c: &Col| {
            let wrong = c.xor(y).and_count(mask) as f64;
            (1.0 - 2.0 * wrong / m).abs()
        };
        let n = self.data.inputs() as usize;
        let live: Vec<bool> = vars
            .iter()
            .map(|v| {
                let k = v.and_count(mask);
                k > 0 && k < rows
            })
            .collect();
        let mut score: Vec<f64> = (0..n)
            .map(|i| if live[i] { corr(&vars[i]) } else { -1.0 })
            .collect();
        for i in 0..n {
            for j in i + 1..n {
                if live[i] && live[j] {
                    let s = corr(&vars[i].xor(&vars[j]));
                    score[i] = score[i].max(s);
                    score[j] = score[j].max(s);
                }
            }
        }
        score
    }

    /// Input pairs ranked by `|corr(y, x_i XOR x_j)|` on the region.
    fn top_pair_forms(&self, mask: &Col, k: usize) -> Vec<(u8, u8, f64)> {
        let rows = mask.count_ones().max(1) as f64;
        let vars = self.data.vars();
        let n = self.data.inputs();
        let mut all = Vec::new();
        for i in 0..n {
            for j in i + 1..n {
                let c = vars[i as usize].xor(&vars[j as usize]);
                let on = c.and_count(mask);
                if on == 0 || on == mask.count_ones() {
                    continue;
                }
                let wrong = c.xor(self.y()).and_count(mask) as f64;
                all.push((i, j, (1.0 - 2.0 * wrong / rows).abs()));
            }
        }
        all.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(core::cmp::Ordering::Equal));
        all.truncate(k);
        all
    }

    fn points(&self, mask: &Col) -> Vec<u64> {
        mask.iter_ones().map(|r| self.data.xs()[r]).collect()
    }

    /// Indicator of the affine hull of `points` inside the region, if it is
    /// statistically certified and strictly shrinks the region. In noise
    /// mode the hull is taken from random subsets of `points` (GF(2) RANSAC)
    /// and accepted only if at most `noise * rows` points fall outside it.
    fn hull(&mut self, points: &[u64], region: &[u64], mask: &Col) -> Option<(Id, Col)> {
        let n = self.data.inputs();
        let margin = self.margin();
        let forms = if self.ctx.noise > 0.0 {
            self.robust_forms(points, region)?
        } else {
            if points.len() < gf2::lifted_rank(points, n) + margin {
                return None;
            }
            gf2::affine_hull_forms(points, region, n)
        };
        if forms.is_empty() {
            return None;
        }
        let factors: Vec<Id> = forms
            .iter()
            .map(|&v| self.net.affine(v ^ (1u128 << n)))
            .collect();
        let h = self.net.and_many(&factors);
        let col = self
            .net
            .eval_cols(&[h], self.data.vars())
            .pop()
            .unwrap_or_else(|| Col::zeros(self.data.len()));
        let inside = col.and(mask);
        (inside.count_ones() < mask.count_ones()).then_some((h, inside))
    }

    fn robust_forms(&self, points: &[u64], region: &[u64]) -> Option<Vec<u128>> {
        let n = self.data.inputs();
        let size = usize::from(n) + 1 + self.ctx.margin;
        if points.len() < size + self.ctx.margin {
            return None;
        }
        let tol = (self.ctx.noise * region.len() as f64).floor() as usize;
        let mut rng = crate::data::Rng::new(
            self.ctx.seed ^ (points.len() as u64) << 20 ^ region.len() as u64,
        );
        let mut best: Option<(usize, usize, Vec<u128>)> = None;
        let mut pick = points.to_vec();
        for _ in 0..256 {
            for i in 0..size {
                let j = i + rng.below((pick.len() - i) as u64) as usize;
                pick.swap(i, j);
            }
            let forms = gf2::affine_hull_forms(&pick[..size], region, n);
            if forms.is_empty() {
                continue;
            }
            let inside = |x: u64| forms.iter().all(|&v| !gf2::form_eval(v, x, n));
            let outside_pts = points.iter().filter(|&&x| !inside(x)).count();
            if outside_pts > tol {
                continue;
            }
            let removed = region.iter().filter(|&&x| !inside(x)).count();
            if best
                .as_ref()
                .is_none_or(|b| (removed, usize::MAX - outside_pts) > (b.0, usize::MAX - b.1))
            {
                best = Some((removed, outside_pts, forms));
            }
        }
        best.map(|b| b.2)
    }

    fn factor(&mut self, mask: &Col) -> Option<Factor> {
        if !self.cfg.use_factors {
            return None;
        }
        let region = self.points(mask);
        let pos = self.points(&mask.and(self.y()));
        let neg = self.points(&mask.and_not(self.y()));
        let p = self.hull(&pos, &region, mask);
        let q = self.hull(&neg, &region, mask);
        match (p, q) {
            (Some((h, c)), Some((h2, c2))) => Some(if c.count_ones() <= c2.count_ones() {
                Factor::Pos(h, c)
            } else {
                Factor::Neg(h2, c2)
            }),
            (Some((h, c)), None) => Some(Factor::Pos(h, c)),
            (None, Some((h, c))) => Some(Factor::Neg(h, c)),
            (None, None) => None,
        }
    }

    /// Cheap test used by the split look-ahead: is the region solved by a
    /// constant, a linear readout or a certified factor?
    fn solvable(&mut self, mask: &Col) -> bool {
        if self.constant(mask).is_some() {
            return true;
        }
        if self.linear(mask).is_some() {
            return true;
        }
        self.factor(mask).is_some()
    }

    fn fit(&mut self, mask: &Col, depth: u32) -> Option<Id> {
        self.calls += 1;
        if self.calls > self.cfg.max_calls {
            return None;
        }
        if let Some(c) = self.constant(mask) {
            return Some(c);
        }
        if let Some(l) = self.linear(mask) {
            return Some(l);
        }
        if depth >= self.cfg.max_depth {
            return None;
        }
        match self.factor(mask) {
            Some(Factor::Pos(h, inside)) => {
                let g = self.fit(&inside, depth + 1)?;
                return Some(self.net.and(h, g));
            }
            Some(Factor::Neg(h, inside)) => {
                let g = self.fit(&inside, depth + 1)?;
                let ng = self.net.not(g);
                let t = self.net.and(h, ng);
                return Some(self.net.not(t));
            }
            None => {}
        }
        if !self.cfg.use_splits {
            return None;
        }
        let (p, pcol) = self.choose_pivot(mask)?;
        let m1 = mask.and(&pcol);
        let m0 = mask.and_not(&pcol);
        let f0 = self.fit(&m0, depth + 1)?;
        let f1 = self.fit(&m1, depth + 1)?;
        let d = self.net.xor(f0, f1);
        let t = self.net.and(p, d);
        Some(self.net.xor(f0, t))
    }

    fn choose_pivot(&mut self, mask: &Col) -> Option<(Id, Col)> {
        let rows = mask.count_ones();
        let min_side = self.ctx.margin.max(2);
        let screen = self.region_screen(mask);
        let mut cands: Vec<(Id, Col)> = (0..self.data.inputs())
            .map(|i| (self.net.var(i), self.data.vars()[i as usize].clone()))
            .collect();
        let mut interact: Vec<f64> = screen.clone();
        let extra = self.net.eval_cols(&self.pivots, self.data.vars());
        cands.extend(self.pivots.iter().copied().zip(extra));
        interact.resize(cands.len(), 0.0);
        // Weight-2 affine pivots: the pairs with the strongest order-2 Walsh
        // correlation on the region. Splitting on a parity factor removes a
        // whole product term, which no single-input split can do.
        for (i, j, corr) in self.top_pair_forms(mask, PAIR_PIVOTS) {
            let (a, b) = (self.net.var(i), self.net.var(j));
            let id = self.net.xor(a, b);
            let col = self.data.vars()[i as usize].xor(&self.data.vars()[j as usize]);
            cands.push((id, col));
            interact.push(corr);
        }
        let y = self.y().clone();
        let mut best: Option<(u8, f64, f64, usize)> = None;
        for (idx, (_, c)) in cands.iter().enumerate() {
            let m1 = mask.and(c);
            let ones = m1.count_ones();
            if ones < min_side || rows - ones < min_side {
                continue;
            }
            let m0 = mask.and_not(c);
            let solved = u8::from(self.solvable(&m0)) + u8::from(self.solvable(&m1));
            // Tie-break: largest label imbalance gain (a cheap purity proxy).
            let purity = |m: &Col, k: usize| {
                let o = y.and_count(m) as f64 / k as f64;
                (2.0 * o - 1.0).abs() * k as f64
            };
            let gain = purity(&m0, rows - ones) + purity(&m1, ones);
            let key = (solved, interact[idx], gain, idx);
            let better = best.as_ref().is_none_or(|b| {
                key.0 > b.0
                    || (key.0 == b.0 && key.1 > b.1 + 1e-9)
                    || (key.0 == b.0 && (key.1 - b.1).abs() <= 1e-9 && key.2 > b.2 + 1e-9)
            });
            if better {
                best = Some(key);
            }
        }
        best.map(|(_, _, _, i)| cands.swap_remove(i))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{sample_disjoint, Dist};

    fn parity(x: u64, m: u64) -> bool {
        (x & m).count_ones() & 1 == 1
    }

    #[test]
    fn learns_high_order_parity_and_product_of_parities() {
        let n = 20u8;
        let sets = sample_disjoint(n, &[(400, Dist::Uniform), (2000, Dist::Uniform)], 11);
        let ctx = FitContext::exact(n);
        let par = |x: u64| parity(x, 0b1011_0110_1101_0011);
        let m = Compose::default()
            .fit(&Dataset::labelled(n, sets[0].clone(), par), &ctx)
            .unwrap();
        assert!(sets[1].iter().all(|&x| m.eval(x) == par(x)));
        // Three parity factors: flat ANF has 4*3*4 = 48 degree-3 monomials.
        let f = |x: u64| parity(x, 0b1111) && !parity(x, 0b111_0000) && parity(x, 0xF_0000);
        let m = Compose::default()
            .fit(&Dataset::labelled(n, sets[0].clone(), f), &ctx)
            .unwrap();
        assert!(sets[1].iter().all(|&x| m.eval(x) == f(x)));
        assert!(m.cost().gates < 20, "{:?}", m.cost());
    }

    #[test]
    fn library_reuse_solves_a_new_relation_from_few_rows() {
        let n = 16u8;
        let a = |x: u64| parity(x, 0b11) && parity(x, 0b1100) && parity(x, 0b11_0000);
        let b = |x: u64| a(x) ^ parity(x, 0b1_0000_0000_0000);
        let sets = sample_disjoint(
            n,
            &[
                (300, Dist::Uniform),
                (40, Dist::Uniform),
                (1000, Dist::Uniform),
            ],
            5,
        );
        let ctx = FitContext::exact(n);
        let ma = Compose::default()
            .fit(&Dataset::labelled(n, sets[0].clone(), a), &ctx)
            .unwrap();
        let small = Dataset::labelled(n, sets[1].clone(), b);
        let cold = Compose::default().fit(&small, &ctx);
        let warm_ctx = FitContext {
            library: super::super::Library::from_models(n, &[&ma], 16),
            ..ctx
        };
        let warm = Compose::default().fit(&small, &warm_ctx).unwrap();
        assert!(sets[2].iter().all(|&x| warm.eval(x) == b(x)));
        assert!(cold.is_none_or(|m| sets[2].iter().any(|&x| m.eval(x) != b(x))));
    }

    #[test]
    fn exact_portfolio_retries_pivots_when_greedy_factors_abstain() {
        let n = 8;
        let oracle = |x: u64| {
            (parity(x, 204) && (parity(x, 233) ^ (parity(x, 61) && parity(x, 204))))
                ^ (x & 14 == 14)
        };
        let xs = vec![
            218, 166, 145, 159, 41, 2, 232, 209, 208, 225, 20, 113, 120, 201, 74, 138, 181, 206,
            121, 170, 129, 140, 108, 147, 67, 114, 37, 95, 162, 58, 21, 6, 163, 203, 49, 51, 255,
            11, 234, 197, 15, 236, 134, 156, 187, 53, 135, 80, 193, 239, 87, 45, 60, 29, 13, 150,
            59, 3, 168, 9, 251, 31, 154, 164, 19, 111, 230, 205, 250, 175, 233, 65, 244, 36, 72,
            186, 102, 62, 248, 64, 119, 40, 213, 128, 231, 10, 221, 122, 216, 63, 183, 35, 52, 253,
            100, 28, 30, 115, 124, 199,
        ];
        let data = Dataset::labelled(n, xs.clone(), oracle);
        let independent =
            Dataset::labelled(n, (0..256).filter(|x| !xs.contains(x)).collect(), oracle);
        let ctx = FitContext::exact(n);
        let compose = Compose::default();
        let sparse2 = SparseAnf { degree: 2 };
        let sparse3 = SparseAnf { degree: 3 };
        let learners: [&dyn StructureLearner; 3] = [&compose, &sparse2, &sparse3];
        let budget = Budget::default();
        let original = portfolio(&learners, &data, &ctx, &budget, 5, 1.0);
        assert!(original.chosen.is_none());
        let rescued = exact_portfolio_with_factor_fallback(&data, &ctx, &budget, 5)
            .expect("independent pivot-only path");
        assert_eq!(rescued.learner, "compose-nofactor");
        assert_eq!(rescued.accuracy(&data), 1.0);
        assert_eq!(rescued.accuracy(&independent), 1.0);

        // A contradictory TRAIN row must not be rescued. Neither does a
        // zero-gate output budget admit this nonconstant function.
        let mut bad = xs;
        let mut labels: Vec<_> = bad.iter().copied().map(oracle).collect();
        labels.push(!labels[0]);
        bad.push(bad[0]);
        assert!(exact_portfolio_with_factor_fallback(
            &Dataset::new(n, bad, &labels),
            &ctx,
            &budget,
            5
        )
        .is_none());
        let no_budget = Budget {
            max_ops2: Some(0),
            ..Budget::default()
        };
        assert!(exact_portfolio_with_factor_fallback(&data, &ctx, &no_budget, 5).is_none());
        let no_holdout = Dataset::labelled(n, vec![0, 1, 2, 3], |_| false);
        assert!(exact_portfolio_with_factor_fallback(&no_holdout, &ctx, &budget, 5).is_none());

        // On a successful historical route, the exact encoded model remains
        // unchanged rather than being replaced by the alternative.
        let simple = Dataset::labelled(n, (0..256).collect(), |x| parity(x, 5));
        let before = portfolio(&learners, &simple, &ctx, &budget, 5, 1.0)
            .chosen
            .unwrap();
        let after = exact_portfolio_with_factor_fallback(&simple, &ctx, &budget, 5).unwrap();
        assert_eq!(before.learner, after.learner);
        assert_eq!(before.net.encode(before.root), after.net.encode(after.root));
    }
}

#[cfg(test)]
mod iris_margin_audit {
    use super::*;
    #[test]
    fn fixed_region_linear_outcome_depends_on_prior_probes() {
        let n = 4u8;
        let data = Dataset::labelled(n, (0..14).collect(), |x| (x & 7).count_ones() % 2 == 1);
        let ctx = FitContext::exact(n);
        let cfg = ComposeConfig::default();
        let mut net = Net::new(n);
        let mut basis = vec![(Net::ONE, Col::ones(data.len()))];
        for i in 0..n {
            basis.push((net.var(i), data.vars()[i as usize].clone()));
        }
        let mut state = State {
            data: &data,
            ctx: &ctx,
            cfg: &cfg,
            net,
            basis,
            pivots: vec![],
            calls: 0,
            tests: 0,
        };
        let mask = Col::ones(data.len());
        assert!(state.linear(&mask).is_some());
        let mut later = vec![];
        for _ in 0..10 {
            later.push(state.linear(&mask).is_some());
        }
        assert!(later.contains(&false));
    }
}

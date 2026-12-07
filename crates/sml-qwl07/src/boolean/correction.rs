//! QWL-07B5/B6 — trainable correction modules compared at an identical
//! parameter budget (SIMULATION on surrogate states, never on Qwen4).
//!
//! Setting. A frozen linear head `W` (class centroids fitted on development
//! data) plays the "base model". A teacher relabels some states: when a hidden
//! rule `r(h)` holds, the label becomes `(c + 1) mod V`. A correction learns a
//! scalar gate `g(h) in [0, 1]` and applies
//!
//! `logits' = logits + g(h) (P logits - logits)`, `(P L)_k = L_{k-1}`,
//!
//! which equals `W (h + g(h) M h)` with `M = W^+ (P - I) W` when `W` has full
//! row rank — an additive residual correction `h + Delta(h)` evaluated in logit
//! space for speed. `g = 0` is strictly neutral.
//!
//! Families at the same budget `B` bits ([`Family`]):
//!
//! * `Numeric` — ridge gate on raw `h` (f32 weights);
//! * `Anf` — ridge on ANF features (XOR / AND of sign bits, degree <= 3)
//!   evaluated with the native `sml_core::anf::AnfPolynomial`, supports chosen
//!   by exact bitset scoring on development data;
//! * `BooleanTable` — truth table over `k` greedily chosen sign bits;
//! * `Ternary` — residual-fitted ternary rows evaluated with the native
//!   `ternary_bitplane::ternary_forward_oracle` on u8-quantised `h`;
//! * `Hybrid` — half ternary rows, half ANF features, joint ridge;
//! * `RandomAnf` — random ANF supports (no search): control for the search.
//!
//! Rules ([`Rule`]): `None` (control: corrections must not hurt), `Linear`,
//! `Xor2`, `And3`. Results on these synthetic rules are not cognitive results;
//! they only show which correction *families* can express and find which
//! structures under a fixed budget.

use std::time::Instant;

use sml_core::{
    anf::{AnfMonomial, AnfPolynomial},
    ternary_bitplane::ternary_forward_oracle,
    ExecutionCounters,
};

use super::surrogate::{Surrogate, SurrogateSpec};
use crate::codec::SplitMix64;

/// Hidden teacher rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    None,
    Linear,
    Xor2,
    And3,
}

impl Rule {
    pub const ALL: [Self; 4] = [Self::None, Self::Linear, Self::Xor2, Self::And3];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Linear => "linear",
            Self::Xor2 => "xor2",
            Self::And3 => "and3",
        }
    }
}

/// Correction family.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Numeric,
    Anf,
    BooleanTable,
    Ternary,
    Hybrid,
    RandomAnf,
}

impl Family {
    pub const ALL: [Self; 6] = [
        Self::Numeric,
        Self::Anf,
        Self::BooleanTable,
        Self::Ternary,
        Self::Hybrid,
        Self::RandomAnf,
    ];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Numeric => "numeric-ridge",
            Self::Anf => "anf",
            Self::BooleanTable => "boolean-table",
            Self::Ternary => "ternary",
            Self::Hybrid => "hybrid-ternary-anf",
            Self::RandomAnf => "random-anf-control",
        }
    }
}

/// A labelled task instance.
#[derive(Debug, Clone)]
pub struct Task {
    pub dim: usize,
    pub classes: usize,
    pub head: Vec<Vec<f32>>,
    pub rule: Rule,
    rule_dims: Vec<usize>,
    rule_dir: Vec<f32>,
    rule_threshold: f32,
}

/// One split of samples with teacher labels and gate targets.
#[derive(Debug, Clone)]
pub struct Samples {
    pub xs: Vec<Vec<f32>>,
    pub labels: Vec<usize>,
    pub gate: Vec<bool>,
}

impl Task {
    /// Builds the world (surrogate, rule, frozen head fitted on dev).
    #[must_use]
    pub fn new(dim: usize, rule: Rule, world_seed: u64) -> (Self, Surrogate) {
        let spec = SurrogateSpec {
            dim,
            classes: 16,
            ..SurrogateSpec::qwen4_width()
        };
        let surrogate = Surrogate::new(spec, world_seed);
        let mut rng = SplitMix64::new(world_seed ^ 0x5EED);
        let mut rule_dims = Vec::new();
        while rule_dims.len() < 3 {
            let d = rng.below(dim as u64) as usize;
            if !rule_dims.contains(&d) && !surrogate.outlier_dims().contains(&d) {
                rule_dims.push(d);
            }
        }
        let raw: Vec<f64> = (0..dim).map(|_| rng.normal()).collect();
        let n = raw.iter().map(|v| v * v).sum::<f64>().sqrt();
        let rule_dir: Vec<f32> = raw.iter().map(|v| (v / n) as f32).collect();
        // Head: normalized class centroids from a dev batch.
        let (xs, cls) = surrogate.batch(spec.classes * 64, world_seed ^ 0xDE7);
        let mut head = vec![vec![0.0_f32; dim]; spec.classes];
        for (x, &c) in xs.iter().zip(&cls) {
            for (h, v) in head[c].iter_mut().zip(x) {
                *h += v;
            }
        }
        let mut proj: Vec<f32> = xs.iter().map(|x| dot(x, &rule_dir)).collect();
        proj.sort_by(f32::total_cmp);
        let rule_threshold = proj[proj.len() / 2];
        for row in &mut head {
            let n2 = row.iter().map(|v| v * v).sum::<f32>().max(1e-12);
            for v in row.iter_mut() {
                *v *= 4.0 / n2.sqrt();
            }
        }
        (
            Self {
                dim,
                classes: spec.classes,
                head,
                rule,
                rule_dims,
                rule_dir,
                rule_threshold,
            },
            surrogate,
        )
    }

    fn rule_holds(&self, x: &[f32]) -> bool {
        let b = |i: usize| x[self.rule_dims[i]] > 0.0;
        match self.rule {
            Rule::None => false,
            Rule::Linear => dot(x, &self.rule_dir) > self.rule_threshold,
            Rule::Xor2 => b(0) ^ b(1),
            Rule::And3 => b(0) && b(1) && b(2),
        }
    }

    #[must_use]
    pub fn samples(&self, surrogate: &Surrogate, n: usize, sample_seed: u64) -> Samples {
        let (xs, cls) = surrogate.batch(n, sample_seed);
        let gate: Vec<bool> = xs.iter().map(|x| self.rule_holds(x)).collect();
        let labels = cls
            .iter()
            .zip(&gate)
            .map(|(&c, &g)| if g { (c + 1) % self.classes } else { c })
            .collect();
        Samples { xs, labels, gate }
    }

    #[must_use]
    pub fn logits(&self, x: &[f32]) -> Vec<f32> {
        self.head.iter().map(|w| dot(w, x)).collect()
    }

    /// Budget in bits shared by every family: one f32 per input + bias.
    #[must_use]
    pub const fn budget_bits(&self) -> u64 {
        (self.dim as u64 + 1) * 32
    }
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// Corrected logits for gate `g` (clamped to [0, 1]).
#[must_use]
pub fn corrected(logits: &[f32], gate: f32) -> Vec<f32> {
    let g = gate.clamp(0.0, 1.0);
    let v = logits.len();
    (0..v)
        .map(|k| logits[k] + g * (logits[(k + v - 1) % v] - logits[k]))
        .collect()
}

/// A trained gate.
#[derive(Debug, Clone)]
pub struct Gate {
    pub family: Family,
    pub parameter_bits: u64,
    features: Features,
    weights: Vec<f64>,
}

#[derive(Debug, Clone)]
enum Features {
    Raw,
    Anf(Vec<AnfPolynomial>),
    Table {
        bits: Vec<usize>,
        table: Vec<f64>,
    },
    Ternary {
        rows: Vec<Vec<i8>>,
        scale: f32,
    },
    Hybrid {
        rows: Vec<Vec<i8>>,
        scale: f32,
        anf: Vec<AnfPolynomial>,
    },
}

fn sign_bits(x: &[f32]) -> Vec<bool> {
    x.iter().map(|&v| v > 0.0).collect()
}

fn quantize_u8(x: &[f32], scale: f32) -> Vec<u8> {
    x.iter()
        .map(|&v| (v / scale * 127.0 + 128.0).round().clamp(0.0, 255.0) as u8)
        .collect()
}

fn ternary_features(rows: &[Vec<i8>], x: &[f32], scale: f32) -> Vec<f64> {
    let q = quantize_u8(x, scale);
    let flat: Vec<i8> = rows.iter().flatten().copied().collect();
    let raw = ternary_forward_oracle(&flat, &q, rows.len());
    rows.iter()
        .zip(raw)
        .map(|(r, s)| {
            let offset: i32 = r.iter().map(|&w| i32::from(w) * 128).sum();
            f64::from(s - offset) / 127.0 * f64::from(scale)
        })
        .collect()
}

impl Gate {
    fn features(&self, x: &[f32], counters: &mut ExecutionCounters) -> Vec<f64> {
        let mut f = vec![1.0];
        match &self.features {
            Features::Raw => f.extend(x.iter().map(|v| f64::from(*v))),
            Features::Anf(polys) => {
                let bits = sign_bits(x);
                for p in polys {
                    f.push(if p.evaluate(&bits, counters).unwrap_or(false) {
                        1.0
                    } else {
                        -1.0
                    });
                }
            }
            Features::Table { bits, table } => {
                let idx = bits
                    .iter()
                    .enumerate()
                    .fold(0_usize, |acc, (j, &i)| acc | (usize::from(x[i] > 0.0) << j));
                return vec![table[idx]];
            }
            Features::Ternary { rows, scale } => f.extend(ternary_features(rows, x, *scale)),
            Features::Hybrid { rows, scale, anf } => {
                f.extend(ternary_features(rows, x, *scale));
                let bits = sign_bits(x);
                for p in anf {
                    f.push(if p.evaluate(&bits, counters).unwrap_or(false) {
                        1.0
                    } else {
                        -1.0
                    });
                }
            }
        }
        f
    }

    /// Gate value in [0, 1].
    pub fn value(&self, x: &[f32], counters: &mut ExecutionCounters) -> f32 {
        let f = self.features(x, counters);
        if let Features::Table { .. } = self.features {
            return f[0].clamp(0.0, 1.0) as f32;
        }
        let v: f64 = f.iter().zip(&self.weights).map(|(a, b)| a * b).sum();
        if v.is_finite() {
            v.clamp(0.0, 1.0) as f32
        } else {
            0.0
        }
    }
}

/// Ridge regression (normal equations + Gaussian elimination with pivoting).
fn ridge(rows: &[Vec<f64>], target: &[f64], lambda: f64) -> Vec<f64> {
    let m = rows[0].len();
    let mut a = vec![vec![0.0; m + 1]; m];
    for (r, &t) in rows.iter().zip(target) {
        for i in 0..m {
            if r[i] == 0.0 {
                continue;
            }
            for j in i..m {
                a[i][j] += r[i] * r[j];
            }
            a[i][m] += r[i] * t;
        }
    }
    for i in 0..m {
        for j in 0..i {
            a[i][j] = a[j][i];
        }
        a[i][i] += lambda;
    }
    for col in 0..m {
        let pivot = (col..m)
            .max_by(|&x, &y| a[x][col].abs().total_cmp(&a[y][col].abs()))
            .unwrap_or(col);
        a.swap(col, pivot);
        let p = a[col][col];
        if p.abs() < 1e-12 {
            continue;
        }
        for row in 0..m {
            if row != col {
                let factor = a[row][col] / p;
                if factor != 0.0 {
                    for k in col..=m {
                        a[row][k] -= factor * a[col][k];
                    }
                }
            }
        }
    }
    (0..m)
        .map(|i| {
            if a[i][i].abs() < 1e-12 {
                0.0
            } else {
                a[i][m] / a[i][i]
            }
        })
        .collect()
}

/// Bitset of one predicate over samples.
fn bitset(values: impl Iterator<Item = bool>, n: usize) -> Vec<u64> {
    let mut out = vec![0_u64; n.div_ceil(64)];
    for (i, v) in values.enumerate() {
        if v {
            out[i / 64] |= 1 << (i % 64);
        }
    }
    out
}

fn popcount(words: &[u64]) -> u64 {
    words.iter().map(|w| u64::from(w.count_ones())).sum()
}

/// |covariance| between a Boolean feature and the Boolean target.
fn score(feature: &[u64], target: &[u64], n: usize) -> f64 {
    let ft: u64 = feature
        .iter()
        .zip(target)
        .map(|(a, b)| u64::from((a & b).count_ones()))
        .sum();
    let (pf, pt) = (popcount(feature) as f64, popcount(target) as f64);
    let n = n as f64;
    (ft as f64 / n - pf / n * pt / n).abs()
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Support {
    Xor(Vec<u16>),
    And(Vec<u16>),
}

fn to_poly(s: &Support, d: usize) -> AnfPolynomial {
    let monomials = match s {
        Support::Xor(v) => v
            .iter()
            .map(|&i| AnfMonomial::new(vec![i]).expect("valid"))
            .collect(),
        Support::And(v) => vec![AnfMonomial::new(v.clone()).expect("valid")],
    };
    let mut monomials: Vec<AnfMonomial> = monomials;
    monomials.sort();
    AnfPolynomial::new(d, false, monomials).expect("canonical")
}

fn support_bits(s: &Support) -> u64 {
    match s {
        Support::Xor(v) | Support::And(v) => 2 + v.len() as u64 * 16,
    }
}

/// Exact bitset search of ANF supports (singles, pairs over all coordinates,
/// triples over a pool of the best-scoring coordinates). Development only.
fn search_anf(dev: &Samples, max_features: usize) -> Vec<Support> {
    let n = dev.xs.len();
    let d = dev.xs[0].len();
    let target = bitset(dev.gate.iter().copied(), n);
    let cols: Vec<Vec<u64>> = (0..d)
        .map(|i| bitset(dev.xs.iter().map(|x| x[i] > 0.0), n))
        .collect();
    let mut scored: Vec<(f64, Support)> = Vec::new();
    for (i, col) in cols.iter().enumerate() {
        scored.push((score(col, &target, n), Support::Xor(vec![i as u16])));
    }
    for i in 0..d {
        for j in i + 1..d {
            let x: Vec<u64> = cols[i].iter().zip(&cols[j]).map(|(a, b)| a ^ b).collect();
            let a: Vec<u64> = cols[i].iter().zip(&cols[j]).map(|(a, b)| a & b).collect();
            scored.push((
                score(&x, &target, n),
                Support::Xor(vec![i as u16, j as u16]),
            ));
            scored.push((
                score(&a, &target, n),
                Support::And(vec![i as u16, j as u16]),
            ));
        }
    }
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut pool: Vec<u16> = Vec::new();
    for (_, s) in &scored {
        let (Support::Xor(v) | Support::And(v)) = s;
        for &i in v {
            if !pool.contains(&i) && pool.len() < 16 {
                pool.push(i);
            }
        }
    }
    pool.sort_unstable();
    for a in 0..pool.len() {
        for b in a + 1..pool.len() {
            for c in b + 1..pool.len() {
                let (i, j, k) = (pool[a] as usize, pool[b] as usize, pool[c] as usize);
                let x: Vec<u64> = (0..cols[i].len())
                    .map(|w| cols[i][w] ^ cols[j][w] ^ cols[k][w])
                    .collect();
                let y: Vec<u64> = (0..cols[i].len())
                    .map(|w| cols[i][w] & cols[j][w] & cols[k][w])
                    .collect();
                let s3 = vec![pool[a], pool[b], pool[c]];
                scored.push((score(&x, &target, n), Support::Xor(s3.clone())));
                scored.push((score(&y, &target, n), Support::And(s3)));
            }
        }
    }
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    scored.dedup_by(|a, b| a.1 == b.1);
    scored
        .into_iter()
        .take(max_features)
        .map(|(_, s)| s)
        .collect()
}

fn random_supports(d: usize, count: usize, seed: u64) -> Vec<Support> {
    let mut rng = SplitMix64::new(seed);
    (0..count)
        .map(|_| {
            let k = 1 + rng.below(3) as usize;
            let mut v: Vec<u16> = Vec::new();
            while v.len() < k {
                let i = rng.below(d as u64) as u16;
                if !v.contains(&i) {
                    v.push(i);
                }
            }
            v.sort_unstable();
            if rng.coin() {
                Support::Xor(v)
            } else {
                Support::And(v)
            }
        })
        .collect()
}

fn ternarize(w: &[f64]) -> Vec<i8> {
    let mean = w.iter().map(|v| v.abs()).sum::<f64>() / w.len().max(1) as f64;
    let delta = 0.7 * mean;
    w.iter()
        .map(|&v| {
            if v > delta {
                1
            } else if v < -delta {
                -1
            } else {
                0
            }
        })
        .collect()
}

fn fit_ternary_rows(dev: &Samples, rows: usize, scale: f32, lambda: f64) -> Vec<Vec<i8>> {
    let target: Vec<f64> = dev.gate.iter().map(|&g| f64::from(u8::from(g))).collect();
    let mut residual = target;
    let mut out: Vec<Vec<i8>> = Vec::new();
    for _ in 0..rows {
        let feats: Vec<Vec<f64>> = dev
            .xs
            .iter()
            .map(|x| x.iter().map(|v| f64::from(*v)).collect())
            .collect();
        let w = ridge(&feats, &residual, lambda);
        let row = ternarize(&w);
        if row.iter().all(|&v| v == 0) {
            break;
        }
        let f: Vec<f64> = dev
            .xs
            .iter()
            .map(|x| ternary_features(std::slice::from_ref(&row), x, scale)[0])
            .collect();
        let num: f64 = f.iter().zip(&residual).map(|(a, b)| a * b).sum();
        let den: f64 = f.iter().map(|a| a * a).sum::<f64>().max(1e-12);
        let c = num / den;
        for (r, fi) in residual.iter_mut().zip(&f) {
            *r -= c * fi;
        }
        out.push(row);
    }
    out
}

fn fit_table(dev: &Samples, max_bits: usize) -> (Vec<usize>, Vec<f64>) {
    let n = dev.xs.len();
    let d = dev.xs[0].len();
    let t: Vec<f64> = dev.gate.iter().map(|&g| f64::from(u8::from(g))).collect();
    let mut chosen: Vec<usize> = Vec::new();
    let mut idx = vec![0_usize; n];
    let sse = |groups: &[usize], k: usize| {
        let mut sum = vec![0.0; 1 << k];
        let mut cnt = vec![0.0; 1 << k];
        for (g, v) in groups.iter().zip(&t) {
            sum[*g] += v;
            cnt[*g] += 1.0;
        }
        groups
            .iter()
            .zip(&t)
            .map(|(g, v)| (v - sum[*g] / cnt[*g]).powi(2))
            .sum::<f64>()
    };
    for step in 0..max_bits {
        let mut best: Option<(f64, usize)> = None;
        for i in 0..d {
            if chosen.contains(&i) {
                continue;
            }
            let g: Vec<usize> = idx
                .iter()
                .zip(&dev.xs)
                .map(|(&g, x)| g | (usize::from(x[i] > 0.0) << step))
                .collect();
            let e = sse(&g, step + 1);
            if best.is_none_or(|(b, _)| e < b) {
                best = Some((e, i));
            }
        }
        let Some((_, i)) = best else { break };
        chosen.push(i);
        for (g, x) in idx.iter_mut().zip(&dev.xs) {
            *g |= usize::from(x[i] > 0.0) << step;
        }
    }
    let k = chosen.len();
    let mut sum = vec![0.0; 1 << k];
    let mut cnt = vec![0.0; 1 << k];
    for (g, v) in idx.iter().zip(&t) {
        sum[*g] += v;
        cnt[*g] += 1.0;
    }
    let table = sum
        .iter()
        .zip(&cnt)
        .map(|(s, c)| if *c > 0.0 { s / c } else { 0.0 })
        .collect();
    (chosen, table)
}

/// Trains one family on development samples within `budget_bits`.
#[must_use]
pub fn train(family: Family, task: &Task, dev: &Samples, seed: u64) -> Gate {
    let budget = task.budget_bits();
    let d = task.dim;
    let lambda = 1.0;
    let target: Vec<f64> = dev.gate.iter().map(|&g| f64::from(u8::from(g))).collect();
    let scale = dev
        .xs
        .iter()
        .flatten()
        .map(|v| v.abs())
        .fold(0.0_f32, f32::max)
        .max(1e-6);
    let per_feature = |s: &Support| support_bits(s) + 32;
    let take_budget = |supports: Vec<Support>, bits: u64| {
        let mut used = 32; // bias
        supports
            .into_iter()
            .take_while(|s| {
                used += per_feature(s);
                used <= bits
            })
            .collect::<Vec<_>>()
    };
    let (features, parameter_bits) = match family {
        Family::Numeric => (Features::Raw, (d as u64 + 1) * 32),
        Family::Anf | Family::RandomAnf => {
            let max = (budget / 50) as usize;
            let supports = if family == Family::Anf {
                search_anf(dev, max)
            } else {
                random_supports(d, max, seed)
            };
            let supports = take_budget(supports, budget);
            let bits = 32 + supports.iter().map(per_feature).sum::<u64>();
            (
                Features::Anf(supports.iter().map(|s| to_poly(s, d)).collect()),
                bits,
            )
        }
        Family::BooleanTable => {
            let mut k = 0;
            while 16 * (k + 1) as u64 + 8 * (1_u64 << (k + 1)) <= budget && k < 16 {
                k += 1;
            }
            let (bits, table) = fit_table(dev, k);
            let pb = 16 * bits.len() as u64 + 8 * (1_u64 << bits.len());
            (Features::Table { bits, table }, pb)
        }
        Family::Ternary => {
            let per_row = 2 * d as u64 + 32;
            let rows = fit_ternary_rows(dev, ((budget - 64) / per_row) as usize, scale, lambda);
            let pb = 64 + rows.len() as u64 * per_row;
            (Features::Ternary { rows, scale }, pb)
        }
        Family::Hybrid => {
            let per_row = 2 * d as u64 + 32;
            let rows = fit_ternary_rows(
                dev,
                ((budget / 2 - 64) / per_row).max(1) as usize,
                scale,
                lambda,
            );
            let row_bits = 64 + rows.len() as u64 * per_row;
            let supports = take_budget(
                search_anf(dev, (budget / 100) as usize),
                budget.saturating_sub(row_bits),
            );
            let bits = row_bits + supports.iter().map(per_feature).sum::<u64>();
            (
                Features::Hybrid {
                    rows,
                    scale,
                    anf: supports.iter().map(|s| to_poly(s, d)).collect(),
                },
                bits,
            )
        }
    };
    let mut gate = Gate {
        family,
        parameter_bits,
        features,
        weights: Vec::new(),
    };
    if !matches!(gate.features, Features::Table { .. }) {
        let mut c = ExecutionCounters::default();
        let rows: Vec<Vec<f64>> = dev.xs.iter().map(|x| gate.features(x, &mut c)).collect();
        gate.weights = ridge(&rows, &target, lambda);
    }
    gate
}

/// B6 metrics of one gate on one split.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Evaluation {
    pub samples: usize,
    pub base_correct: usize,
    pub corrected_correct: usize,
    /// Base-correct decisions kept correct.
    pub conserved: usize,
    /// Base-correct decisions turned wrong.
    pub new_errors: usize,
    pub base_loss: f64,
    pub corrected_loss: f64,
    pub mean_abs_logit_change: f64,
    pub non_finite: usize,
    pub ns_per_inference: f64,
}

fn cross_entropy(logits: &[f32], label: usize) -> f64 {
    let max = logits.iter().copied().fold(f32::MIN, f32::max);
    let z: f64 = logits.iter().map(|&l| f64::from(l - max).exp()).sum();
    -(f64::from(logits[label] - max) - z.ln())
}

fn argmax(v: &[f32]) -> usize {
    v.iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1).then(b.0.cmp(&a.0)))
        .map_or(0, |(i, _)| i)
}

/// Evaluates a gate (or the neutral `None` gate) on `split`.
#[must_use]
pub fn evaluate(task: &Task, gate: Option<&Gate>, split: &Samples) -> Evaluation {
    let mut e = Evaluation {
        samples: split.xs.len(),
        base_correct: 0,
        corrected_correct: 0,
        conserved: 0,
        new_errors: 0,
        base_loss: 0.0,
        corrected_loss: 0.0,
        mean_abs_logit_change: 0.0,
        non_finite: 0,
        ns_per_inference: 0.0,
    };
    let mut c = ExecutionCounters::default();
    let started = Instant::now();
    for (x, &y) in split.xs.iter().zip(&split.labels) {
        let base = task.logits(x);
        let g = gate.map_or(0.0, |g| g.value(x, &mut c));
        let new = corrected(&base, g);
        if new.iter().any(|v| !v.is_finite()) {
            e.non_finite += 1;
        }
        let (b_ok, n_ok) = (argmax(&base) == y, argmax(&new) == y);
        e.base_correct += usize::from(b_ok);
        e.corrected_correct += usize::from(n_ok);
        e.conserved += usize::from(b_ok && n_ok);
        e.new_errors += usize::from(b_ok && !n_ok);
        e.base_loss += cross_entropy(&base, y);
        e.corrected_loss += cross_entropy(&new, y);
        e.mean_abs_logit_change += base
            .iter()
            .zip(&new)
            .map(|(a, b)| f64::from((a - b).abs()))
            .sum::<f64>()
            / base.len() as f64;
    }
    let n = e.samples.max(1) as f64;
    e.ns_per_inference = started.elapsed().as_nanos() as f64 / n;
    e.base_loss /= n;
    e.corrected_loss /= n;
    e.mean_abs_logit_change /= n;
    e
}

#[cfg(test)]
mod tests {
    use super::*;

    const D: usize = 48;

    fn world(rule: Rule) -> (Task, Samples, Samples) {
        let (task, s) = Task::new(D, rule, 11);
        let dev = task.samples(&s, 2048, 1);
        let qual = task.samples(&s, 1024, 2);
        (task, dev, qual)
    }

    #[test]
    fn neutral_gate_is_exact_and_budgets_are_respected() {
        let (task, dev, qual) = world(Rule::Xor2);
        let base = evaluate(&task, None, &qual);
        assert_eq!(base.base_correct, base.corrected_correct);
        assert_eq!(base.mean_abs_logit_change, 0.0);
        assert_eq!(corrected(&[1.0, 2.0, 3.0], 0.0), vec![1.0, 2.0, 3.0]);
        assert_eq!(corrected(&[1.0, 2.0, 3.0], 1.0), vec![3.0, 1.0, 2.0]);
        for family in Family::ALL {
            let g = train(family, &task, &dev, 5);
            assert!(
                g.parameter_bits <= task.budget_bits(),
                "{family:?} {}",
                g.parameter_bits
            );
            let e = evaluate(&task, Some(&g), &qual);
            assert_eq!(e.non_finite, 0);
        }
    }

    #[test]
    fn anf_finds_xor_that_a_linear_gate_cannot_express() {
        let (task, dev, qual) = world(Rule::Xor2);
        let anf = evaluate(&task, Some(&train(Family::Anf, &task, &dev, 1)), &qual);
        let num = evaluate(&task, Some(&train(Family::Numeric, &task, &dev, 1)), &qual);
        assert!(
            anf.corrected_correct > num.corrected_correct + qual.xs.len() / 10,
            "{anf:?} vs {num:?}"
        );
        assert!(anf.corrected_correct > anf.base_correct);
    }

    #[test]
    fn numeric_gate_wins_on_a_linear_rule_and_nothing_hurts_much_without_rule() {
        let (task, dev, qual) = world(Rule::Linear);
        let num = evaluate(&task, Some(&train(Family::Numeric, &task, &dev, 1)), &qual);
        let table = evaluate(
            &task,
            Some(&train(Family::BooleanTable, &task, &dev, 1)),
            &qual,
        );
        assert!(num.corrected_correct > num.base_correct);
        assert!(num.corrected_correct >= table.corrected_correct);
        let (task, dev, qual) = world(Rule::None);
        for family in [Family::Numeric, Family::Anf, Family::Ternary] {
            let e = evaluate(&task, Some(&train(family, &task, &dev, 1)), &qual);
            assert!(e.new_errors <= qual.xs.len() / 20, "{family:?}: {e:?}");
        }
    }
}

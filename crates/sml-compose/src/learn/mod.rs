//! Structure learners and the budgeted representation choice.
//!
//! Every learner returns a [`Model`]: a root in a hash-consed [`Net`]. The
//! [`portfolio`] fits several representations on a TRAIN-only fit split, scores
//! them on a TRAIN-only holdout split, rejects any that exceeds the [`Budget`],
//! then keeps the most accurate and, among equally accurate ones, the cheapest.

pub mod compose;
pub mod flat;
pub mod junta;

use crate::bits::Col;
use crate::data::{Dataset, Rng};
use crate::gf2;
use crate::net::{Cost, Id, Net, Node};

/// Resource ceilings for a learned model. `None` means unbounded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Budget {
    pub max_logical_bits: Option<u64>,
    pub max_ops2: Option<u64>,
    pub max_depth: Option<u32>,
    pub max_bytes: Option<u64>,
}

impl Budget {
    #[must_use]
    pub fn admits(&self, c: &Cost) -> bool {
        self.max_logical_bits.is_none_or(|m| c.logical_bits <= m)
            && self.max_ops2.is_none_or(|m| c.ops2 <= m)
            && self.max_depth.is_none_or(|m| c.depth <= m)
            && self.max_bytes.is_none_or(|m| c.bytes <= m)
    }
}

/// A learned Boolean function.
#[derive(Debug, Clone)]
pub struct Model {
    pub learner: String,
    pub net: Net,
    pub root: Id,
}

impl Model {
    #[must_use]
    pub fn new(learner: impl Into<String>, net: &Net, root: Id) -> Self {
        let (net, root) = net.extract(root);
        Self {
            learner: learner.into(),
            net,
            root,
        }
    }

    #[must_use]
    pub fn eval(&self, x: u64) -> bool {
        self.net.eval(self.root, x)
    }

    /// Bit-sliced predictions on a dataset.
    #[must_use]
    pub fn predict(&self, data: &Dataset) -> Col {
        self.net
            .eval_cols(&[self.root], data.vars())
            .pop()
            .unwrap_or_else(|| Col::zeros(data.len()))
    }

    /// Fraction of rows predicted correctly (1.0 on an empty set).
    #[must_use]
    pub fn accuracy(&self, data: &Dataset) -> f64 {
        if data.is_empty() {
            return 1.0;
        }
        let wrong = self.predict(data).xor(data.y()).count_ones();
        1.0 - wrong as f64 / data.len() as f64
    }

    #[must_use]
    pub fn cost(&self) -> Cost {
        self.net.cost(self.root)
    }
}

/// Sub-expressions available for reuse (imported from earlier models).
#[derive(Debug, Clone)]
pub struct Library {
    pub net: Net,
    pub features: Vec<Id>,
}

impl Library {
    #[must_use]
    pub fn empty(n: u8) -> Self {
        Self {
            net: Net::new(n),
            features: Vec::new(),
        }
    }

    /// Imports each model's root and its internal product nodes (the
    /// reusable non-linear sub-expressions), deduplicated by hash-consing.
    /// At most `cap` features are kept, roots first.
    #[must_use]
    pub fn from_models(n: u8, models: &[&Model], cap: usize) -> Self {
        let mut lib = Self::empty(n);
        let mut products = Vec::new();
        for m in models {
            let root = m.net.import_into(m.root, &mut lib.net);
            lib.push(root);
            for id in lib.net.reachable(root) {
                if matches!(lib.net.node(id), Node::And(..) | Node::Lut { .. }) {
                    products.push(id);
                }
            }
        }
        for p in products {
            lib.push(p);
        }
        lib.features.truncate(cap);
        lib
    }

    fn push(&mut self, id: Id) {
        if id > Net::ONE && !self.features.contains(&id) {
            self.features.push(id);
        }
    }
}

/// Shared fitting context.
#[derive(Debug, Clone)]
pub struct FitContext {
    pub library: Library,
    /// Maximum tolerated TRAIN label error rate (0 = exact mode).
    pub noise: f64,
    /// Extra rows required beyond the rank before a linear fit is trusted.
    pub margin: usize,
    pub seed: u64,
}

impl FitContext {
    #[must_use]
    pub fn exact(n: u8) -> Self {
        Self {
            library: Library::empty(n),
            noise: 0.0,
            margin: 6,
            seed: 0x5EED,
        }
    }
}

/// A learner of one representation family. Other branches (for example an
/// adaptive local-gate selector) plug in by implementing this trait.
pub trait StructureLearner {
    fn name(&self) -> String;
    fn fit(&self, data: &Dataset, ctx: &FitContext) -> Option<Model>;
}

/// Linear (XOR) fit of `y` over feature columns on the rows of `mask`.
/// Exact mode: requires consistency and `rows >= rank + margin`; if
/// `full_rank`, also requires every feature to be a pivot (the abstention
/// rule of the dense ANF witness). Noise mode: RANSAC over GF(2) solves on
/// random row subsets, accepted if the best agreement is `>= 1 - noise`.
#[must_use]
pub fn linear_fit(
    features: &[&Col],
    y: &Col,
    mask: &Col,
    ctx: &FitContext,
    full_rank: bool,
) -> Option<Vec<bool>> {
    linear_fit_with_margin(features, y, mask, ctx, full_rank, ctx.margin)
}

/// [`linear_fit`] with an explicit evidence margin (used by searches that
/// test many hypotheses and must pay for multiple testing).
#[must_use]
pub fn linear_fit_with_margin(
    features: &[&Col],
    y: &Col,
    mask: &Col,
    ctx: &FitContext,
    full_rank: bool,
    margin: usize,
) -> Option<Vec<bool>> {
    let rows: Vec<usize> = mask.iter_ones().collect();
    let s = gf2::solve_rows(features, y, &rows);
    let rank_ok = !full_rank || s.rank == features.len();
    if s.consistent && rank_ok && rows.len() >= s.rank + margin {
        return Some(s.coeffs);
    }
    if ctx.noise <= 0.0 || !rank_ok {
        return None;
    }
    let size = s.rank + 2;
    if rows.len() < size + 2 * margin {
        return None;
    }
    let mut rng = Rng::new(ctx.seed ^ rows.len() as u64 ^ (features.len() as u64) << 32);
    let mut best: Option<(usize, Vec<bool>)> = None;
    for _ in 0..96 {
        let mut pick = rows.clone();
        for i in 0..size {
            let j = i + rng.below((pick.len() - i) as u64) as usize;
            pick.swap(i, j);
        }
        pick.truncate(size);
        let t = gf2::solve_rows(features, y, &pick);
        if !t.consistent {
            continue;
        }
        let mut pred = Col::zeros(y.len());
        for (f, &c) in features.iter().zip(&t.coeffs) {
            if c {
                pred = pred.xor(f);
            }
        }
        let wrong = pred.xor(y).and_count(mask);
        if best.as_ref().is_none_or(|b| wrong < b.0) {
            best = Some((wrong, t.coeffs));
        }
    }
    let (wrong, coeffs) = best?;
    (wrong as f64 <= ctx.noise * rows.len() as f64).then_some(coeffs)
}

/// One candidate's outcome in the representation choice.
#[derive(Debug, Clone)]
pub struct CandidateReport {
    pub learner: String,
    pub fitted: bool,
    pub holdout_accuracy: f64,
    pub cost: Option<Cost>,
    pub within_budget: bool,
}

/// Result of the budgeted representation choice.
#[derive(Debug, Clone)]
pub struct Selection {
    pub chosen: Option<Model>,
    pub reports: Vec<CandidateReport>,
}

/// Budgeted representation choice (TRAIN only). `holdout_every = k` sends
/// every k-th TRAIN row to the selection holdout. A model is kept only if
/// its holdout accuracy is at least `min_accuracy`.
#[must_use]
pub fn portfolio(
    learners: &[&dyn StructureLearner],
    data: &Dataset,
    ctx: &FitContext,
    budget: &Budget,
    holdout_every: usize,
    min_accuracy: f64,
) -> Selection {
    let (fit, hold) = data.split_every(holdout_every);
    let mut reports = Vec::new();
    let mut best: Option<(usize, f64, Cost)> = None;
    for (i, l) in learners.iter().enumerate() {
        let model = l.fit(&fit, ctx);
        let (acc, cost) = model
            .as_ref()
            .map_or((0.0, None), |m| (m.accuracy(&hold), Some(m.cost())));
        let within = cost.is_some_and(|c| budget.admits(&c));
        if let (true, Some(c)) = (within, cost) {
            let better = best.as_ref().is_none_or(|(_, ba, bc)| {
                acc > ba + 1e-12
                    || ((acc - ba).abs() <= 1e-12
                        && (c.logical_bits, c.ops2) < (bc.logical_bits, bc.ops2))
            });
            if better {
                best = Some((i, acc, c));
            }
        }
        reports.push(CandidateReport {
            learner: l.name(),
            fitted: model.is_some(),
            holdout_accuracy: acc,
            cost,
            within_budget: within,
        });
    }
    let chosen = best.and_then(|(i, acc, _)| {
        if acc + 1e-12 < min_accuracy {
            return None;
        }
        learners[i]
            .fit(data, ctx)
            .filter(|m| budget.admits(&m.cost()))
            .or_else(|| learners[i].fit(&fit, ctx))
    });
    Selection { chosen, reports }
}

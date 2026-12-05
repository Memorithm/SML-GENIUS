//! V888 delayed-XOR protocol v4: continuous-state (echo-state) reservoir on
//! the same graphs, ports, readout order, trials and controls as v3.
//!
//! v1–v3 used unit-weight, delay-1 Boolean / integer / spiking rails and were
//! null: the limit was the dynamics' code (parity mixing spread over many
//! nodes), not the readout fit or the comparison. v4 changes the dynamics only:
//!
//! `x_i(t+1) = tanh(g * sum_{p in pred(i)} x_p(t) + u_i(t))`,
//! `u_A = a(t)`, `u_B = b(t)` in `{-1, +1}`, `u = 0` elsewhere,
//! `g = rho / rho(W)` where `rho(W)` is the Perron root of the unit adjacency
//! (estimated by a fixed lazy power iteration) and `rho` is the target radius.
//!
//! Readouts read the real-valued states of the same port-distance prefix as
//! v3: a linear ridge (the classical reservoir readout) and the v3 quadratic
//! kernel ridge. Two targets: delayed XOR `a[t-d] XOR b[t]` (primary) and
//! delayed recall `a[t-d]` (secondary). Descriptive counts only.

use crate::elastic_ngram_paged_sha::sha256;
use crate::v888_delayed_xor::{
    cholesky_solve, hex, input_bits, Accounting, ReadoutPolicy, XorError, XorGraph, FEATURE_SEED,
    V3_BUDGETS, V3_DELAYS, V3_KERNEL_LAMBDA,
};

pub const PROTOCOL_ID_V4: &str = "sml.v888-delayed-xor/v4";
pub const V4_TRIAL_TICKS: usize = 32;
pub const V4_TRIALS: u64 = 1024;
pub const V4_TRAIN_SEED_BASE: u64 = 500_000;
pub const V4_TEST_SEED_BASE: u64 = 600_000;
/// Target spectral radii, one rail each.
pub const V4_RADII: [f64; 3] = [0.5, 0.9, 1.1];
pub const V4_INPUT_SCALE: f64 = 1.0;
pub const V4_RIDGE_LAMBDA: f64 = 1e-3;
pub const V4_POWER_ITERATIONS: usize = 500;
/// Below this estimate `rho(W)` is treated as 0 and `g = rho`.
pub const V4_RADIUS_FLOOR: f64 = 1e-9;

/// Canonical frozen v4 protocol text; its SHA-256 is printed with results.
#[must_use]
pub fn protocol_text_v4() -> String {
    format!(
        "protocol={PROTOCOL_ID_V4}\ndelays={V3_DELAYS:?}\n\
         train_trials={}..={}\ntest_trials={}..={}\ntrial_ticks={V4_TRIAL_TICKS}\n\
         reset=before_every_trial(x=0)\nsampled_tick=last\nreadout_budgets={V3_BUDGETS:?}\n\
         readout_policy=R,A,B,then_min_directed_hop_distance_from_A_or_B,unreachable_last,\
         tie_splitmix64(id^{FEATURE_SEED:#018x}),budget=prefix\n\
         dynamics=x_i'=tanh(g*sum_pred(x_p)+u_i),u_A=a,u_B=b,a_b_in_pm1,input_scale={V4_INPUT_SCALE:e}\n\
         gain=g=rho/rho(W),rho(W)=perron_root_estimate(lazy_power_iteration(W+I),\
         start=ones,norm=max,iterations={V4_POWER_ITERATIONS}),acyclic=0,floor={V4_RADIUS_FLOOR:e}\n\
         rails=esn_rho{V4_RADII:?}\n\
         readouts=ridge_linear(features=[1,x],lambda={V4_RIDGE_LAMBDA:e},y=+-1,sign),\
         kernel_quadratic(k=(1+<x,y>/K)^2,lambda={V3_KERNEL_LAMBDA:e},y=+-1,sign)\n\
         targets=xor(a[t-d]^b[t])primary,recall(a[t-d])secondary\n\
         weights=unit_on_edges_scaled_by_g\ndelay_per_pair=1\ninputs=a->A,b->B,iid_bernoulli_half\n\
         controls=shift_register(delays,pm1),no_reservoir(pm1),matched_arms\n",
        V4_TRAIN_SEED_BASE + 1,
        V4_TRAIN_SEED_BASE + V4_TRIALS,
        V4_TEST_SEED_BASE + 1,
        V4_TEST_SEED_BASE + V4_TRIALS
    )
}

#[must_use]
pub fn protocol_sha256_v4() -> String {
    hex(&sha256(protocol_text_v4().as_bytes()))
}

/// True when the directed graph has no cycle (then `rho(W) = 0` exactly).
#[must_use]
pub fn is_acyclic(graph: &XorGraph) -> bool {
    let n = graph.nodes();
    let mut indeg: Vec<usize> = (0..n).map(|i| graph.predecessors(i).len()).collect();
    let mut succ = vec![Vec::new(); n];
    for i in 0..n {
        for &p in graph.predecessors(i) {
            succ[p as usize].push(i);
        }
    }
    let mut stack: Vec<usize> = (0..n).filter(|&i| indeg[i] == 0).collect();
    let mut seen = 0;
    while let Some(u) = stack.pop() {
        seen += 1;
        for &v in &succ[u] {
            indeg[v] -= 1;
            if indeg[v] == 0 {
                stack.push(v);
            }
        }
    }
    seen == n
}

/// Perron-root estimate of the unit adjacency `W` (`W[i][p] = 1` for each
/// predecessor `p` of `i`): exactly 0 for an acyclic graph, otherwise lazy
/// power iteration on `W + I` from the all-ones vector with max-norm
/// normalisation, minus one.
#[must_use]
pub fn spectral_radius(graph: &XorGraph) -> f64 {
    if is_acyclic(graph) {
        return 0.0;
    }
    let n = graph.nodes();
    let mut v = vec![1.0_f64; n];
    let mut w = vec![0.0_f64; n];
    let mut growth = 1.0;
    for _ in 0..V4_POWER_ITERATIONS {
        for (i, out) in w.iter_mut().enumerate() {
            *out = v[i]
                + graph
                    .predecessors(i)
                    .iter()
                    .map(|&p| v[p as usize])
                    .sum::<f64>();
        }
        growth = w.iter().fold(0.0_f64, |m, x| m.max(x.abs()));
        if growth == 0.0 {
            return 0.0;
        }
        for (x, y) in v.iter_mut().zip(&w) {
            *x = y / growth;
        }
    }
    (growth - 1.0).max(0.0)
}

/// One echo-state rail: target spectral radius.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EsnRail {
    pub radius: f64,
}

impl EsnRail {
    #[must_use]
    pub fn all() -> Vec<Self> {
        V4_RADII.iter().map(|&radius| Self { radius }).collect()
    }

    #[must_use]
    pub fn name(self) -> String {
        format!("esn_r{:02}", (self.radius * 10.0).round() as u32)
    }

    /// Gain applied to the unit adjacency for a graph with Perron root `rho_w`.
    #[must_use]
    pub fn gain(self, rho_w: f64) -> f64 {
        if rho_w < V4_RADIUS_FLOOR {
            self.radius
        } else {
            self.radius / rho_w
        }
    }
}

/// Frozen continuous-state reservoir; state is reset before every trial.
pub struct EsnReservoir<'g> {
    graph: &'g XorGraph,
    gain: f64,
    x: Vec<f64>,
    next: Vec<f64>,
    pub accounting: Accounting,
}

impl<'g> EsnReservoir<'g> {
    #[must_use]
    pub fn new(graph: &'g XorGraph, gain: f64) -> Self {
        let n = graph.nodes();
        Self {
            graph,
            gain,
            x: vec![0.0; n],
            next: vec![0.0; n],
            accounting: Accounting {
                state_bytes: (n * 16) as u64,
                ..Accounting::default()
            },
        }
    }

    pub fn reset(&mut self) {
        self.x.fill(0.0);
    }

    #[must_use]
    pub fn state(&self) -> &[f64] {
        &self.x
    }

    pub fn step(&mut self, a: bool, b: bool) {
        let [pa, pb, _] = self.graph.ports();
        let pm = |v: bool| if v { V4_INPUT_SCALE } else { -V4_INPUT_SCALE };
        for i in 0..self.graph.nodes() {
            let preds = self.graph.predecessors(i);
            let s: f64 = preds.iter().map(|&p| self.x[p as usize]).sum();
            let mut u = 0.0;
            if i == pa {
                u += pm(a);
            }
            if i == pb {
                u += pm(b);
            }
            self.next[i] = (self.gain * s + u).tanh();
            self.accounting.edge_visits += preds.len() as u64;
        }
        core::mem::swap(&mut self.x, &mut self.next);
        self.accounting.ticks += 1;
    }
}

/// Feature source for v4.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EsnSource {
    Reservoir(EsnRail),
    /// `[b[t], a[t-d] for each delay]` in `{-1, +1}`.
    ShiftRegister,
    /// `[a[t], b[t]]` in `{-1, +1}`.
    NoReservoir,
}

impl EsnSource {
    #[must_use]
    pub fn name(self) -> String {
        match self {
            Self::Reservoir(rail) => rail.name(),
            Self::ShiftRegister => "control_shift_register".into(),
            Self::NoReservoir => "control_no_reservoir".into(),
        }
    }
}

/// Real-valued features (no bias column) plus per-delay labels.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RealDataset {
    pub width: usize,
    pub rows: Vec<Vec<f64>>,
    /// `xor[k][row]` and `recall[k][row]` for `V3_DELAYS[k]`.
    pub xor: Vec<Vec<bool>>,
    pub recall: Vec<Vec<bool>>,
}

impl RealDataset {
    #[must_use]
    pub fn truncated(&self, budget: usize) -> Self {
        let budget = budget.min(self.width);
        Self {
            width: budget,
            rows: self.rows.iter().map(|r| r[..budget].to_vec()).collect(),
            xor: self.xor.clone(),
            recall: self.recall.clone(),
        }
    }
}

/// Collect last-tick features for the given trial seeds.
#[must_use]
pub fn collect_v4(graph: &XorGraph, source: EsnSource, seeds: &[u64]) -> (RealDataset, Accounting) {
    let mut readout = graph.readout_for(ReadoutPolicy::PortDistance);
    readout.truncate(V3_BUDGETS[V3_BUDGETS.len() - 1]);
    let pm = |v: bool| if v { 1.0 } else { -1.0 };
    let rho_w = spectral_radius(graph);
    let mut reservoir = match source {
        EsnSource::Reservoir(rail) => Some(EsnReservoir::new(graph, rail.gain(rho_w))),
        _ => None,
    };
    let width = match source {
        EsnSource::Reservoir(_) => readout.len(),
        EsnSource::ShiftRegister => V3_DELAYS.len() + 1,
        EsnSource::NoReservoir => 2,
    };
    let mut data = RealDataset {
        width,
        rows: Vec::with_capacity(seeds.len()),
        xor: vec![Vec::with_capacity(seeds.len()); V3_DELAYS.len()],
        recall: vec![Vec::with_capacity(seeds.len()); V3_DELAYS.len()],
    };
    let t = V4_TRIAL_TICKS - 1;
    for &seed in seeds {
        let a = input_bits(seed, 0xA, V4_TRIAL_TICKS);
        let b = input_bits(seed, 0xB, V4_TRIAL_TICKS);
        if let Some(r) = reservoir.as_mut() {
            r.reset();
            for k in 0..V4_TRIAL_TICKS {
                r.step(a[k], b[k]);
            }
        }
        let row: Vec<f64> = match (source, reservoir.as_ref()) {
            (EsnSource::Reservoir(_), Some(r)) => readout.iter().map(|&i| r.state()[i]).collect(),
            (EsnSource::ShiftRegister, _) => core::iter::once(pm(b[t]))
                .chain(V3_DELAYS.iter().map(|&d| pm(a[t - d])))
                .collect(),
            _ => vec![pm(a[t]), pm(b[t])],
        };
        data.rows.push(row);
        for (k, &d) in V3_DELAYS.iter().enumerate() {
            data.xor[k].push(a[t - d] ^ b[t]);
            data.recall[k].push(a[t - d]);
        }
    }
    (data, reservoir.map(|r| r.accounting).unwrap_or_default())
}

fn signs(labels: &[Vec<bool>]) -> Vec<Vec<f64>> {
    labels
        .iter()
        .map(|l| l.iter().map(|&y| if y { 1.0 } else { -1.0 }).collect())
        .collect()
}

/// Linear ridge on `[1, x]`, one weight vector per label set.
pub fn fit_ridge_real(data: &RealDataset, labels: &[Vec<bool>]) -> Result<Vec<Vec<f64>>, XorError> {
    if data.rows.is_empty() || labels.iter().any(|l| l.len() != data.rows.len()) {
        return Err(XorError::Readout("empty or mismatched training set"));
    }
    let m = data.width + 1;
    let mut gram = vec![0.0_f64; m * m];
    let ys = signs(labels);
    let mut rhs = vec![vec![0.0_f64; m]; labels.len()];
    let mut feat = vec![0.0_f64; m];
    for (r, row) in data.rows.iter().enumerate() {
        feat[0] = 1.0;
        feat[1..].copy_from_slice(row);
        for i in 0..m {
            for j in 0..m {
                gram[i * m + j] += feat[i] * feat[j];
            }
            for (k, y) in ys.iter().enumerate() {
                rhs[k][i] += feat[i] * y[r];
            }
        }
    }
    for i in 0..m {
        gram[i * m + i] += V4_RIDGE_LAMBDA;
    }
    cholesky_solve(&mut gram, m, &mut rhs)?;
    Ok(rhs)
}

#[must_use]
pub fn predict_ridge_real(w: &[f64], row: &[f64]) -> bool {
    w[0] + w[1..].iter().zip(row).map(|(a, b)| a * b).sum::<f64>() >= 0.0
}

fn quad_kernel_real(x: &[f64], y: &[f64], width: usize) -> f64 {
    if width == 0 {
        return 1.0;
    }
    let dot: f64 = x.iter().zip(y).map(|(a, b)| a * b).sum();
    let v = 1.0 + dot / width as f64;
    v * v
}

/// Quadratic-kernel ridge (v3 kernel on real states); dual weights per label set.
pub fn fit_kernel_real(
    data: &RealDataset,
    labels: &[Vec<bool>],
) -> Result<Vec<Vec<f64>>, XorError> {
    let n = data.rows.len();
    if n == 0 || labels.iter().any(|l| l.len() != n) {
        return Err(XorError::Readout("empty or mismatched training set"));
    }
    let mut gram = vec![0.0_f64; n * n];
    for i in 0..n {
        for j in 0..=i {
            let k = quad_kernel_real(&data.rows[i], &data.rows[j], data.width);
            gram[i * n + j] = k;
            gram[j * n + i] = k;
        }
        gram[i * n + i] += V3_KERNEL_LAMBDA;
    }
    let mut alpha = signs(labels);
    cholesky_solve(&mut gram, n, &mut alpha)?;
    Ok(alpha)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EsnReadout {
    RidgeLinear,
    KernelQuadratic,
}

impl EsnReadout {
    pub const ALL: [Self; 2] = [Self::RidgeLinear, Self::KernelQuadratic];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::RidgeLinear => "ridge_linear",
            Self::KernelQuadratic => "kernel_quadratic",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Xor,
    Recall,
}

impl Target {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Xor => "xor",
            Self::Recall => "recall",
        }
    }
}

/// One v4 held-out measurement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EsnScore {
    pub source: String,
    pub readout: EsnReadout,
    pub target: Target,
    pub delay: usize,
    pub budget: usize,
    pub train_correct: usize,
    pub train_total: usize,
    pub test_correct: usize,
    pub test_total: usize,
}

/// Run protocol v4 for one feature source on one graph.
pub fn evaluate_v4(
    graph: &XorGraph,
    source: EsnSource,
) -> Result<(Vec<EsnScore>, Accounting), XorError> {
    let train_seeds: Vec<u64> = (1..=V4_TRIALS).map(|k| V4_TRAIN_SEED_BASE + k).collect();
    let test_seeds: Vec<u64> = (1..=V4_TRIALS).map(|k| V4_TEST_SEED_BASE + k).collect();
    let (train_all, mut acc) = collect_v4(graph, source, &train_seeds);
    let (test_all, test_acc) = collect_v4(graph, source, &test_seeds);
    acc.ticks += test_acc.ticks;
    acc.edge_visits += test_acc.edge_visits;
    let budgets: Vec<usize> = match source {
        EsnSource::Reservoir(_) => V3_BUDGETS.to_vec(),
        _ => vec![train_all.width],
    };
    let mut scores = Vec::new();
    for budget in budgets {
        let (train, test) = (train_all.truncated(budget), test_all.truncated(budget));
        let labels_train: Vec<Vec<bool>> = train.xor.iter().chain(&train.recall).cloned().collect();
        let nd = V3_DELAYS.len();
        for readout in EsnReadout::ALL {
            // preds[set][row] for set in 0..2*nd (xor delays, then recall delays).
            let (pred_train, pred_test): (Vec<Vec<bool>>, Vec<Vec<bool>>) = match readout {
                EsnReadout::RidgeLinear => {
                    let w = fit_ridge_real(&train, &labels_train)?;
                    let p = |d: &RealDataset| {
                        w.iter()
                            .map(|wk| d.rows.iter().map(|r| predict_ridge_real(wk, r)).collect())
                            .collect::<Vec<Vec<bool>>>()
                    };
                    (p(&train), p(&test))
                }
                EsnReadout::KernelQuadratic => {
                    let alpha = fit_kernel_real(&train, &labels_train)?;
                    let p = |d: &RealDataset| {
                        let ks: Vec<Vec<f64>> = d
                            .rows
                            .iter()
                            .map(|r| {
                                train
                                    .rows
                                    .iter()
                                    .map(|t| quad_kernel_real(t, r, train.width))
                                    .collect()
                            })
                            .collect();
                        alpha
                            .iter()
                            .map(|a| {
                                ks.iter()
                                    .map(|k| {
                                        a.iter().zip(k).map(|(x, y)| x * y).sum::<f64>() >= 0.0
                                    })
                                    .collect()
                            })
                            .collect::<Vec<Vec<bool>>>()
                    };
                    (p(&train), p(&test))
                }
            };
            for (set, target) in [(0, Target::Xor), (nd, Target::Recall)] {
                for (k, &delay) in V3_DELAYS.iter().enumerate() {
                    let truth = |d: &RealDataset| match target {
                        Target::Xor => d.xor[k].clone(),
                        Target::Recall => d.recall[k].clone(),
                    };
                    let hits =
                        |p: &[bool], y: &[bool]| p.iter().zip(y).filter(|(a, b)| a == b).count();
                    scores.push(EsnScore {
                        source: source.name(),
                        readout,
                        target,
                        delay,
                        budget: train.width,
                        train_correct: hits(&pred_train[set + k], &truth(&train)),
                        train_total: train.rows.len(),
                        test_correct: hits(&pred_test[set + k], &truth(&test)),
                        test_total: test.rows.len(),
                    });
                }
            }
        }
    }
    Ok((scores, acc))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v888_delayed_xor::Version;

    fn acc(
        scores: &[EsnScore],
        readout: EsnReadout,
        target: Target,
        delay: usize,
        budget: usize,
    ) -> f64 {
        let s = scores
            .iter()
            .find(|s| {
                s.readout == readout && s.target == target && s.delay == delay && s.budget == budget
            })
            .unwrap();
        s.test_correct as f64 / s.test_total as f64
    }

    fn chain() -> XorGraph {
        // A=0 -> 2 -> 3 -> ... -> 9 = R; B=1 isolated.
        let ids: Vec<u64> = (1..=10).collect();
        let mut edges = vec![(0_u32, 2_u32)];
        edges.extend((2..9).map(|k| (k, k + 1)));
        XorGraph::new(ids, &edges, [0, 1, 9]).unwrap()
    }

    #[test]
    fn v4_hash_is_distinct_and_earlier_versions_unchanged() {
        assert_eq!(
            Version::V3.sha256_hex(),
            "624a0a77ccb3ec1d1ea11b185c35171226c3ee88224b9ab791613dc583328025"
        );
        assert_ne!(protocol_sha256_v4(), Version::V3.sha256_hex());
        assert!(V4_TRIAL_TICKS > V3_DELAYS[V3_DELAYS.len() - 1]);
    }

    #[test]
    fn spectral_radius_of_cycles_and_chains() {
        let ids: Vec<u64> = (1..=6).collect();
        let cycle: Vec<(u32, u32)> = (0..6).map(|k| (k, (k + 1) % 6)).collect();
        let mut sorted = cycle.clone();
        sorted.sort_unstable();
        let g = XorGraph::new(ids, &sorted, [0, 1, 2]).unwrap();
        assert!((spectral_radius(&g) - 1.0).abs() < 1e-6);
        assert_eq!(spectral_radius(&chain()), 0.0);
        assert!((EsnRail { radius: 0.9 }.gain(0.0) - 0.9).abs() < 1e-12);
    }

    #[test]
    fn esn_chain_recalls_and_kernel_reads_xor() {
        let g = chain();
        let (s, a) = evaluate_v4(&g, EsnSource::Reservoir(EsnRail { radius: 0.9 })).unwrap();
        assert_eq!(a.ticks, 2048 * V4_TRIAL_TICKS as u64);
        for d in [1, 2, 4, 8] {
            let r = acc(&s, EsnReadout::RidgeLinear, Target::Recall, d, 10);
            assert!(r > 0.95, "recall d={d}: {r}");
        }
        let x = acc(&s, EsnReadout::KernelQuadratic, Target::Xor, 1, 10);
        assert!(x > 0.9, "xor d=1: {x}");
        let far = acc(&s, EsnReadout::RidgeLinear, Target::Recall, 24, 10);
        assert!((0.43..0.57).contains(&far), "recall d=24: {far}");
    }

    #[test]
    fn controls_behave() {
        let g = chain();
        let (sr, _) = evaluate_v4(&g, EsnSource::ShiftRegister).unwrap();
        let w = sr[0].budget;
        for d in V3_DELAYS {
            assert!(acc(&sr, EsnReadout::KernelQuadratic, Target::Xor, d, w) > 0.95);
            assert!(acc(&sr, EsnReadout::RidgeLinear, Target::Recall, d, w) > 0.99);
        }
        let (none, _) = evaluate_v4(&g, EsnSource::NoReservoir).unwrap();
        for s in none.iter().filter(|s| s.target == Target::Xor) {
            let a = s.test_correct as f64 / s.test_total as f64;
            assert!(
                (0.43..0.57).contains(&a),
                "{:?} d={}: {a}",
                s.readout,
                s.delay
            );
        }
    }
}

//! RTRL-3: bounded-memory elastic online eligibility, not a trained 25B model.
//!
//! A diagonal trainable recurrent cell + a fixed rank-r cross-state operator.
//! The exact recurrent Jacobian has H*(3H) entries. We instead maintain
//! unbiased rank-one UORO factors for that Jacobian, costing O(K*H) f64.
//! This is a stochastic approximation, not exact dense RTRL for H > 1.
//!
//! No Transformer attention, NVIDIA dependency, unsafe Rust, or dense atlas.
use std::error::Error;

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const BITS: usize = 8;
const LOCAL: usize = 3;
const EPS: f64 = 1e-12;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rtrl3Config {
    pub hidden: usize,
    pub eligibility_rank: usize,
    pub mixing_rank: usize,
    pub learning_rate: f64,
    pub recurrent_clip_norm: f64,
    pub seed: u64,
}

impl Rtrl3Config {
    pub fn validate(self) -> Result<Self> {
        if !(1..=64).contains(&self.hidden)
            || !(1..=16).contains(&self.eligibility_rank)
            || self.mixing_rank > 8
            || !(0.0..=0.05).contains(&self.learning_rate)
            || !self.learning_rate.is_finite()
            || self.learning_rate == 0.0
            || !self.recurrent_clip_norm.is_finite()
            || self.recurrent_clip_norm <= 0.0
            || self.seed == 0
        {
            return Err("invalid RTRL-3 bounded elastic configuration".into());
        }
        Ok(self)
    }
}

#[derive(Clone, Debug)]
struct Rng(u64);

impl Rng {
    fn next_sign(&mut self) -> f64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        if x.wrapping_mul(0x2545_f491_4f6c_dd1d) & 1 == 0 {
            -1.0
        } else {
            1.0
        }
    }
}

#[derive(Clone, Debug)]
struct Factor {
    // J approximately equals the average outer product u_k v_k^T.
    u: Vec<f64>,
    v: Vec<f64>,
    rng: Rng,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rtrl3Metrics {
    pub trained_bytes: u64,
    pub trained_bits: u64,
    pub logloss_bits: f64,
    pub clipped_steps: u64,
    pub maximum_gradient_norm: f64,
}

/// Diagnostics for the shared physical MOR / ANF RTRL-3 recurrent update.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MorRtrl3Update {
    pub changed_parameters: u64,
    pub clipped: bool,
    pub preclip_gradient_norm: f64,
}

/// Explicit training progress carried by an RTRL-3 checkpoint.
///
/// Epochs and documents are caller-level concepts; these are the exact step
/// counters of the two training paths of this cell.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rtrl3Progress {
    /// Recurrent credit steps applied through the physical MOR path.
    pub mor_steps: u64,
    /// Recurrent parameters changed through the physical MOR path.
    pub mor_parameter_changes: u64,
    /// Steps of the standalone 8-bit readout trainer.
    pub standalone_steps: u64,
}

/// Issue #603: UORO eligibility versus the exact dense RTRL sensitivity on
/// a frozen sequence (see [`ElasticRtrl3::audit_uoro_against_exact`]). All
/// relative figures are averaged over steps whose exact sensitivity is
/// non-zero; "relative" means divided by the exact sensitivity's norm.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rtrl3EstimatorAudit {
    pub steps: usize,
    pub seeds: usize,
    /// Mean cosine between one seed's estimate and the exact sensitivity.
    pub mean_cosine: f64,
    /// Norm of (seed-mean estimate - exact): goes to 0 if unbiased.
    pub relative_bias: f64,
    /// Root-mean-square error of a single seed's estimate.
    pub relative_rmse: f64,
    /// Per-step RMS over coefficients (and, for the estimate, over seeds) of
    /// the exact and estimated sensitivities, averaged over steps.
    pub exact_rms: f64,
    pub estimate_rms: f64,
    /// Mean standard deviation of the H states (0 when all are identical).
    pub mean_state_spread: f64,
}

#[derive(Clone, Debug)]
pub struct ElasticRtrl3 {
    cfg: Rtrl3Config,
    progress: Rtrl3Progress,
    local: Vec<[f64; LOCAL]>,
    // Fixed low-rank cross-state recurrence U V / H.
    coupling_u: Vec<f64>,
    coupling_v: Vec<f64>,
    h: Vec<f64>,
    exact_scalar: [f64; LOCAL],
    factors: Vec<Factor>,
    head_gain: [f64; BITS],
    head_bias: [f64; BITS],
}

fn signal(value: u8) -> f64 {
    (f64::from(value.count_ones()) - 4.0) / 4.0
}

fn anf(a: u8, b: u8) -> f64 {
    if (a & b).count_ones() % 2 == 0 {
        -1.0
    } else {
        1.0
    }
}

fn logistic(x: f64) -> f64 {
    1.0 / (1.0 + (-x.clamp(-16.0, 16.0)).exp())
}

fn vector_norm(v: &[f64]) -> f64 {
    let scale = v.iter().fold(0.0f64, |peak, &x| peak.max(x.abs()));
    if scale == 0.0 {
        0.0
    } else {
        scale * v.iter().map(|x| (x / scale).powi(2)).sum::<f64>().sqrt()
    }
}

impl ElasticRtrl3 {
    pub fn new(cfg: Rtrl3Config) -> Result<Self> {
        let cfg = cfg.validate()?;
        let mut local = Vec::with_capacity(cfg.hidden);
        for index in 0..cfg.hidden {
            local.push([0.55 + 0.25 * index as f64 / cfg.hidden as f64, 0.3, 0.2]);
        }
        // Cross coupling is fixed in this prototype. Its gradient is not
        // claimed to be learned by the local three-coefficient eligibility.
        let mut coupling_u = vec![0.0; cfg.hidden * cfg.mixing_rank];
        let mut coupling_v = vec![0.0; cfg.mixing_rank * cfg.hidden];
        for (i, u) in coupling_u.iter_mut().enumerate() {
            *u = if i % 3 == 0 { 0.04 } else { -0.04 };
        }
        for (i, v) in coupling_v.iter_mut().enumerate() {
            *v = if (i.wrapping_mul(17) + 3) % 5 < 2 {
                1.0
            } else {
                -1.0
            };
        }
        let mut factors = Vec::with_capacity(cfg.eligibility_rank);
        for index in 0..cfg.eligibility_rank {
            let salt = (index as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
            factors.push(Factor {
                u: vec![0.0; cfg.hidden],
                v: vec![0.0; LOCAL * cfg.hidden],
                rng: Rng(cfg.seed ^ salt),
            });
        }
        Ok(Self {
            cfg,
            progress: Rtrl3Progress::default(),
            local,
            coupling_u,
            coupling_v,
            h: vec![0.0; cfg.hidden],
            exact_scalar: [0.0; LOCAL],
            factors,
            head_gain: std::array::from_fn(|i| if i % 2 == 0 { 0.15 } else { -0.15 }),
            head_bias: [0.0; BITS],
        })
    }

    pub fn config(&self) -> Rtrl3Config {
        self.cfg
    }

    pub fn progress(&self) -> Rtrl3Progress {
        self.progress
    }

    /// Instantiate recurrent state for the original physical paged MOR head.
    /// Identical local [0.65, 0.3, 0.2] coefficients make H=1,M=0
    /// an exact control of the existing RTRL-2 scalar trajectory.
    pub fn for_mor(cfg: Rtrl3Config) -> Result<Self> {
        let mut model = Self::new(cfg)?;
        for weights in &mut model.local {
            *weights = [0.65, 0.3, 0.2];
        }
        Ok(model)
    }

    /// State and eligibility evolve before each of the 8 MOR target bits.
    /// This method never changes either expert's physical page weights.
    pub fn advance_mor(&mut self, a: u8, b: u8) -> Result<f64> {
        self.advance(a, b)?;
        let mean = self.mean_state();
        if !mean.is_finite() {
            return Err("nonfinite RTRL-3 MOR recurrence".into());
        }
        Ok(mean)
    }

    /// Apply the recurrent credit produced by the *same physical* MOR router
    /// loss. Expert and router weight updates occur in the caller exactly
    /// as in RTRL-2; no unrelated standalone logistic readout is trained.
    pub fn learn_mor_credit(&mut self, credit: f64) -> Result<MorRtrl3Update> {
        if !credit.is_finite() {
            return Err("nonfinite MOR recurrent credit".into());
        }
        let h = self.cfg.hidden;
        let mut gradient = vec![0.0f64; LOCAL * h];
        if h == 1 && self.cfg.mixing_rank == 0 {
            for (p, value) in gradient.iter_mut().enumerate() {
                *value = credit * self.exact_scalar[p];
            }
        } else {
            for factor in &self.factors {
                let mean_u = factor.u.iter().sum::<f64>() / h as f64;
                for (p, value) in gradient.iter_mut().enumerate() {
                    *value += credit * mean_u * factor.v[p] / self.cfg.eligibility_rank as f64;
                }
            }
        }
        let norm = vector_norm(&gradient);
        if !norm.is_finite() {
            return Err("nonfinite RTRL-3 MOR norm".into());
        }
        let clipped = norm > self.cfg.recurrent_clip_norm;
        let scale = if clipped {
            self.cfg.recurrent_clip_norm / norm
        } else {
            1.0
        };
        let mut updated = 0u64;
        for (j, weights) in self.local.iter_mut().enumerate() {
            for (p, weight) in weights.iter_mut().enumerate() {
                let before = *weight;
                let after = if h == 1 && self.cfg.mixing_rank == 0 && !clipped {
                    // Exact RTRL-2 left-associative recurrent SGD arithmetic.
                    (before - self.cfg.learning_rate * credit * self.exact_scalar[p])
                        .clamp(-2.0, 2.0)
                } else {
                    (before - self.cfg.learning_rate * gradient[LOCAL * j + p] * scale)
                        .clamp(-2.0, 2.0)
                };
                if !after.is_finite() {
                    return Err("nonfinite RTRL-3 MOR recurrent parameter".into());
                }
                if after != before {
                    updated += 1;
                }
                *weight = after;
            }
        }
        self.progress.mor_steps = self
            .progress
            .mor_steps
            .checked_add(1)
            .ok_or("RTRL-3 MOR step counter overflow")?;
        self.progress.mor_parameter_changes = self
            .progress
            .mor_parameter_changes
            .checked_add(updated)
            .ok_or("RTRL-3 MOR parameter counter overflow")?;
        Ok(MorRtrl3Update {
            changed_parameters: updated,
            clipped,
            preclip_gradient_norm: norm,
        })
    }

    /// Read-only inference path: advance only the recurrent state, not
    /// eligibility sketches, trained weights or random-sign generators.
    /// Caller uses a reset clone per independent document.
    pub fn advance_mor_inference(&mut self, a: u8, b: u8) -> Result<f64> {
        let h = self.cfg.hidden;
        let r = self.cfg.mixing_rank;
        let previous = self.h.clone();
        let mut projected = vec![0.0; r];
        for (k, value) in projected.iter_mut().enumerate() {
            for (j, &state) in previous.iter().enumerate() {
                *value += self.coupling_v[k * h + j] * state / h as f64;
            }
        }
        for (j, state) in self.h.iter_mut().enumerate() {
            let mut z = self.local[j][0] * previous[j]
                + self.local[j][1] * signal(b)
                + self.local[j][2] * anf(a, b);
            for (k, &value) in projected.iter().enumerate() {
                z += self.coupling_u[j * r + k] * value;
            }
            *state = z.tanh();
        }
        let mean = self.mean_state();
        if !mean.is_finite() {
            return Err("nonfinite RTRL-3 MOR inference state".into());
        }
        Ok(mean)
    }

    /// Persist the actual local recurrent weights and configuration as
    /// an auditable sidecar without storing volatile eligibility sketches.
    /// The fixed U,V recurrence coupling is deterministically recreated.
    pub fn write_mor_weights(&self, path: &std::path::Path) -> Result<()> {
        use std::io::Write;
        let mut output = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)?;
        writeln!(
            output,
            "RTRL3_MOR_LOCAL_V1\t{}\t{}\t{}\t{}\t{}\t{}",
            self.cfg.hidden,
            self.cfg.eligibility_rank,
            self.cfg.mixing_rank,
            self.cfg.learning_rate,
            self.cfg.recurrent_clip_norm,
            self.cfg.seed
        )?;
        writeln!(output, "index\trecurrent\tsignal\tanf")?;
        for (j, weights) in self.local.iter().enumerate() {
            writeln!(
                output,
                "{j}\t{:.17e}\t{:.17e}\t{:.17e}",
                weights[0], weights[1], weights[2]
            )?;
        }
        output.sync_all()?;
        Ok(())
    }

    /// Actual f64 payload, excluding Vec metadata; O(K*H + H*r), never H*3H.
    /// Issue #603, hypothesis 1: measure the UORO eligibility estimator
    /// against the exact dense RTRL sensitivity on a short frozen-parameter
    /// sequence. `self` is the frozen template: its parameters, coupling and
    /// head are never changed, and its own state is not used. For each seed
    /// the factors restart from zero with RNG streams derived from that seed
    /// exactly as [`Self::new`] derives them.
    ///
    /// The compared quantity is the sensitivity of the mean state (the MOR
    /// readout) to all 3H local coefficients, `g_t = d mean(h_t) / d theta`;
    /// the UORO estimate is `sum_k mean(u_k) v_k / K`. With H = 1 and no
    /// coupling, the cell uses its exact scalar eligibility instead.
    pub fn audit_uoro_against_exact(
        &self,
        inputs: &[(u8, u8)],
        seeds: &[u64],
    ) -> Result<Rtrl3EstimatorAudit> {
        let h = self.cfg.hidden;
        let r = self.cfg.mixing_rank;
        let p = LOCAL * h;
        if h > 16 || inputs.is_empty() || seeds.is_empty() || seeds.contains(&0) {
            return Err("UORO audit needs H <= 16, inputs and non-zero seeds".into());
        }
        // Exact dense sensitivity J (H x 3H), shared by every seed.
        let mut exact = Vec::with_capacity(inputs.len());
        let mut spread = 0.0f64;
        {
            let mut state = vec![0.0f64; h];
            let mut jac = vec![vec![0.0f64; p]; h];
            for &(a, b) in inputs {
                let previous = state.clone();
                let old = jac.clone();
                let features = [signal(b), anf(a, b)];
                let mut projection = vec![0.0; r];
                for (k, out) in projection.iter_mut().enumerate() {
                    for (j, &prev) in previous.iter().enumerate() {
                        *out += self.coupling_v[k * h + j] * prev / h as f64;
                    }
                }
                for i in 0..h {
                    let mut z = self.local[i][0] * previous[i]
                        + self.local[i][1] * features[0]
                        + self.local[i][2] * features[1];
                    for (k, &projected) in projection.iter().enumerate() {
                        z += self.coupling_u[i * r + k] * projected;
                    }
                    state[i] = z.tanh();
                    let d = 1.0 - state[i] * state[i];
                    for q in 0..p {
                        let mut slope = self.local[i][0] * old[i][q];
                        for k in 0..r {
                            let mut mixed = 0.0;
                            for (j, row) in old.iter().enumerate() {
                                mixed += self.coupling_v[k * h + j] * row[q];
                            }
                            slope += self.coupling_u[i * r + k] * mixed / h as f64;
                        }
                        if q / LOCAL == i {
                            slope += [previous[i], features[0], features[1]][q % LOCAL];
                        }
                        jac[i][q] = d * slope;
                    }
                }
                let mean = state.iter().sum::<f64>() / h as f64;
                spread += (state.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / h as f64).sqrt();
                exact.push(
                    (0..p)
                        .map(|q| jac.iter().map(|row| row[q]).sum::<f64>() / h as f64)
                        .collect::<Vec<_>>(),
                );
            }
        }
        // UORO estimates for every seed and step.
        let mut estimates = vec![vec![vec![0.0f64; p]; inputs.len()]; seeds.len()];
        for (s, &seed) in seeds.iter().enumerate() {
            let mut model = self.clone();
            model.reset_state();
            for (index, factor) in model.factors.iter_mut().enumerate() {
                let salt = (index as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
                factor.rng = Rng(seed ^ salt);
            }
            for (t, &(a, b)) in inputs.iter().enumerate() {
                model.advance(a, b)?;
                let estimate = &mut estimates[s][t];
                if h == 1 && r == 0 {
                    estimate.copy_from_slice(&model.exact_scalar);
                } else {
                    for factor in &model.factors {
                        let mean_u = factor.u.iter().sum::<f64>() / h as f64;
                        for (q, value) in estimate.iter_mut().enumerate() {
                            *value += mean_u * factor.v[q] / self.cfg.eligibility_rank as f64;
                        }
                    }
                }
            }
        }
        let dot = |x: &[f64], y: &[f64]| x.iter().zip(y).map(|(a, b)| a * b).sum::<f64>();
        let (mut cosine, mut bias, mut rmse, mut exact_rms, mut estimate_rms) =
            (0.0, 0.0, 0.0, 0.0, 0.0);
        let mut counted = 0usize;
        for (t, g) in exact.iter().enumerate() {
            let g_norm = vector_norm(g);
            if g_norm < EPS {
                continue;
            }
            counted += 1;
            exact_rms += g_norm / (p as f64).sqrt();
            let mut mean = vec![0.0f64; p];
            let mut squared = 0.0f64;
            let mut second_moment = 0.0f64;
            for per_seed in &estimates {
                let e = &per_seed[t];
                let e_norm = vector_norm(e);
                cosine += if e_norm < EPS {
                    0.0
                } else {
                    dot(e, g) / (e_norm * g_norm)
                } / seeds.len() as f64;
                second_moment += e.iter().map(|x| x * x).sum::<f64>();
                for (q, value) in e.iter().enumerate() {
                    mean[q] += value / seeds.len() as f64;
                    squared += (value - g[q]).powi(2) / seeds.len() as f64;
                }
            }
            let error: Vec<f64> = mean.iter().zip(g).map(|(m, x)| m - x).collect();
            bias += vector_norm(&error) / g_norm;
            rmse += squared.sqrt() / g_norm;
            // RMS over every seed and coefficient of this step: squares are
            // averaged before the root, so the second moment is not understated.
            estimate_rms += (second_moment / (seeds.len() * p) as f64).sqrt();
        }
        if counted == 0 {
            return Err("UORO audit sequence has no non-zero exact sensitivity".into());
        }
        let n = counted as f64;
        let audit = Rtrl3EstimatorAudit {
            steps: inputs.len(),
            seeds: seeds.len(),
            mean_cosine: cosine / n,
            relative_bias: bias / n,
            relative_rmse: rmse / n,
            exact_rms: exact_rms / n,
            estimate_rms: estimate_rms / n,
            mean_state_spread: spread / inputs.len() as f64,
        };
        if ![
            audit.mean_cosine,
            audit.relative_bias,
            audit.relative_rmse,
            audit.exact_rms,
            audit.estimate_rms,
            audit.mean_state_spread,
        ]
        .iter()
        .all(|x| x.is_finite())
        {
            return Err("nonfinite UORO audit".into());
        }
        Ok(audit)
    }

    pub fn resident_payload_bytes(&self) -> usize {
        let h = self.cfg.hidden;
        let k = self.cfg.eligibility_rank;
        let r = self.cfg.mixing_rank;
        // Weights + state + scalar trace + fixed low-rank mixing + UORO.
        (3 * h + h + 3 + 2 * h * r + k * 4 * h + 16) * size_of::<f64>()
    }

    pub fn recurrent_trainable_parameters(&self) -> usize {
        self.cfg.hidden * LOCAL
    }

    pub fn reset_state(&mut self) {
        self.h.fill(0.0);
        self.exact_scalar.fill(0.0);
        for factor in &mut self.factors {
            factor.u.fill(0.0);
            factor.v.fill(0.0);
        }
    }

    // Return local input features and d(tanh) for this step, retaining
    // previous recurrent state for the direct parameter derivatives.
    fn advance(&mut self, a: u8, b: u8) -> Result<()> {
        let h = self.cfg.hidden;
        let r = self.cfg.mixing_rank;
        let previous = self.h.clone();
        let features = [signal(b), anf(a, b)];
        let mut projected = vec![0.0; r];
        for (k, item) in projected.iter_mut().enumerate() {
            for (j, &state) in previous.iter().enumerate() {
                *item += self.coupling_v[k * h + j] * state / h as f64;
            }
        }
        let mut derivatives = vec![0.0; h];
        for (j, derivative) in derivatives.iter_mut().enumerate() {
            let mut sum = self.local[j][0] * previous[j]
                + self.local[j][1] * features[0]
                + self.local[j][2] * features[1];
            for (k, &value) in projected.iter().enumerate() {
                sum += self.coupling_u[j * r + k] * value;
            }
            self.h[j] = sum.tanh();
            *derivative = 1.0 - self.h[j] * self.h[j];
        }
        if h == 1 && r == 0 {
            for (p, sensitivity) in self.exact_scalar.iter_mut().enumerate() {
                let direct = [previous[0], features[0], features[1]][p];
                *sensitivity = derivatives[0] * (direct + self.local[0][0] * *sensitivity);
            }
            return Ok(());
        }
        for factor in &mut self.factors {
            let mut projection = vec![0.0; r];
            for (k, item) in projection.iter_mut().enumerate() {
                for (j, &u) in factor.u.iter().enumerate() {
                    *item += self.coupling_v[k * h + j] * u / h as f64;
                }
            }
            let mut propagated = vec![0.0; h];
            for (j, value) in propagated.iter_mut().enumerate() {
                *value = self.local[j][0] * factor.u[j];
                for (k, &projected_u) in projection.iter().enumerate() {
                    *value += self.coupling_u[j * r + k] * projected_u;
                }
                *value *= derivatives[j];
            }
            // Rademacher sketch: E[nu nu^T] = I. B has three
            // nonzero derivatives per hidden row, so build nu^T B in O(H).
            let mut nu = vec![0.0; h];
            let mut v_b = vec![0.0; LOCAL * h];
            for (j, sign) in nu.iter_mut().enumerate() {
                *sign = factor.rng.next_sign();
                let direct = [previous[j], features[0], features[1]];
                for p in 0..LOCAL {
                    v_b[LOCAL * j + p] = *sign * derivatives[j] * direct[p];
                }
            }
            let sign = factor.rng.next_sign();
            let au_norm = vector_norm(&propagated);
            let old_v_norm = vector_norm(&factor.v);
            let alpha = if au_norm < EPS || old_v_norm < EPS {
                1.0
            } else {
                (old_v_norm / au_norm).sqrt().clamp(0.125, 8.0)
            };
            let beta = (vector_norm(&v_b) / vector_norm(&nu).max(EPS))
                .sqrt()
                .clamp(0.125, 8.0);
            for (j, value) in factor.u.iter_mut().enumerate() {
                *value = alpha * propagated[j] + sign * beta * nu[j];
            }
            for (p, value) in factor.v.iter_mut().enumerate() {
                *value = *value / alpha + sign * v_b[p] / beta;
            }
            if !factor
                .u
                .iter()
                .chain(factor.v.iter())
                .all(|value| value.is_finite())
            {
                return Err("nonfinite RTRL-3 stochastic eligibility".into());
            }
        }
        Ok(())
    }

    fn mean_state(&self) -> f64 {
        self.h.iter().sum::<f64>() / self.cfg.hidden as f64
    }

    /// Produce online predictions, then update 8-bit readout and recurrent
    /// parameters. Inherited eligibility across weight updates is approximate.
    pub fn train_step(&mut self, a: u8, b: u8, target: u8) -> Result<(f64, bool, f64)> {
        self.advance(a, b)?;
        let mean = self.mean_state();
        let mut credit = 0.0;
        let mut loss = 0.0;
        for bit in 0..BITS {
            let y = f64::from((target >> bit) & 1);
            let p =
                logistic(self.head_gain[bit] * mean + self.head_bias[bit]).clamp(EPS, 1.0 - EPS);
            loss -= y * p.log2() + (1.0 - y) * (1.0 - p).log2();
            let delta = p - y;
            // Read credit before changing the head's parameters.
            credit += delta * self.head_gain[bit];
            self.head_gain[bit] =
                (self.head_gain[bit] - self.cfg.learning_rate * delta * mean).clamp(-4.0, 4.0);
            self.head_bias[bit] =
                (self.head_bias[bit] - self.cfg.learning_rate * delta).clamp(-4.0, 4.0);
        }
        let mut gradient = vec![0.0; LOCAL * self.cfg.hidden];
        if self.cfg.hidden == 1 && self.cfg.mixing_rank == 0 {
            for (p, value) in gradient.iter_mut().enumerate() {
                *value = credit * self.exact_scalar[p];
            }
        } else {
            for factor in &self.factors {
                let mean_u = factor.u.iter().sum::<f64>() / self.cfg.hidden as f64;
                for (p, value) in gradient.iter_mut().enumerate() {
                    *value += credit * mean_u * factor.v[p] / self.cfg.eligibility_rank as f64;
                }
            }
        }
        let norm = vector_norm(&gradient);
        if !loss.is_finite() || !norm.is_finite() {
            return Err("nonfinite RTRL-3 loss or recurrent gradient".into());
        }
        let clipped = norm > self.cfg.recurrent_clip_norm;
        let scale = if clipped {
            self.cfg.recurrent_clip_norm / norm
        } else {
            1.0
        };
        for (j, parameters) in self.local.iter_mut().enumerate() {
            for (p, parameter) in parameters.iter_mut().enumerate() {
                *parameter = (*parameter
                    - self.cfg.learning_rate * gradient[LOCAL * j + p] * scale)
                    .clamp(-2.0, 2.0);
            }
        }
        self.progress.standalone_steps = self
            .progress
            .standalone_steps
            .checked_add(1)
            .ok_or("RTRL-3 standalone step counter overflow")?;
        Ok((loss, clipped, norm))
    }

    pub fn train_document(&mut self, text: &[u8]) -> Result<Rtrl3Metrics> {
        if text.len() < 3 {
            return Err("RTRL-3 requires two causal bytes and a target".into());
        }
        self.reset_state();
        let mut metric = Rtrl3Metrics::default();
        for sample in text.windows(3) {
            let (loss, clipped, norm) = self.train_step(sample[0], sample[1], sample[2])?;
            metric.maximum_gradient_norm = metric.maximum_gradient_norm.max(norm);
            metric.logloss_bits += loss;
            metric.trained_bytes += 1;
            metric.trained_bits += BITS as u64;
            if clipped {
                metric.clipped_steps += 1;
            }
        }
        if !metric.logloss_bits.is_finite() {
            return Err("nonfinite RTRL-3 document loss".into());
        }
        Ok(metric)
    }

    /// Strictly read-only evaluation, fresh causal state, no RNG or optimizer.
    pub fn evaluate_document(&self, text: &[u8]) -> Result<(f64, u64)> {
        if text.len() < 3 {
            return Err("RTRL-3 evaluation requires three bytes".into());
        }
        let h = self.cfg.hidden;
        let r = self.cfg.mixing_rank;
        let mut state = vec![0.0; h];
        let mut loss = 0.0;
        for [a, b, target] in text.windows(3).map(|x| [x[0], x[1], x[2]]) {
            let mut projection = vec![0.0; r];
            for (k, item) in projection.iter_mut().enumerate() {
                for (j, &v) in state.iter().enumerate() {
                    *item += self.coupling_v[k * h + j] * v / h as f64;
                }
            }
            let mut next = vec![0.0; h];
            for (j, value) in next.iter_mut().enumerate() {
                let mut z = self.local[j][0] * state[j]
                    + self.local[j][1] * signal(b)
                    + self.local[j][2] * anf(a, b);
                for (k, &projected) in projection.iter().enumerate() {
                    z += self.coupling_u[j * r + k] * projected;
                }
                *value = z.tanh();
            }
            state = next;
            let mean = state.iter().sum::<f64>() / h as f64;
            for bit in 0..BITS {
                let y = f64::from((target >> bit) & 1);
                let p = logistic(self.head_gain[bit] * mean + self.head_bias[bit])
                    .clamp(EPS, 1.0 - EPS);
                loss -= y * p.log2() + (1.0 - y) * (1.0 - p).log2();
            }
        }
        if !loss.is_finite() {
            return Err("nonfinite RTRL-3 evaluation".into());
        }
        Ok((loss, (text.len() - 2) as u64))
    }
}

/// Versioned RTRL-3 checkpoint body written next to a MOR snapshot.
pub const RTRL3_CHECKPOINT_FILE: &str = "rtrl3_mor_full.tsv";
/// Manifest binding the RTRL-3 body to the MOR/atlas joint ledger.
pub const RTRL3_MANIFEST_FILE: &str = "rtrl3_mor_joint.sha256.tsv";
const RTRL3_SCHEMA: &str = "RTRL3_MOR_FULL_V1";
const RTRL3_JOIN: &str = "RTRL3_MOR_JOIN_V1";
const MOR_JOINT_FILE: &str = "joint.sha256.tsv";
const RTRL3_MAX_BODY: u64 = 1 << 20;

fn sha_hex(bytes: &[u8]) -> String {
    let mut digest = crate::elastic_ngram_paged_sha::Sha256::default();
    digest.update(bytes);
    crate::elastic_ngram_paged_sha::hex(&digest.finish())
}

fn bits(value: f64) -> String {
    format!("{:016x}", value.to_bits())
}

fn parse_bits(field: &str) -> Result<f64> {
    if field.len() != 16 {
        return Err("RTRL-3 checkpoint: malformed f64 field".into());
    }
    let value = f64::from_bits(u64::from_str_radix(field, 16)?);
    if !value.is_finite() {
        return Err("RTRL-3 checkpoint: non-finite value".into());
    }
    Ok(value)
}

fn parse_bounded(field: &str, bound: f64) -> Result<f64> {
    let value = parse_bits(field)?;
    if value.abs() > bound {
        return Err("RTRL-3 checkpoint: value outside its admitted range".into());
    }
    Ok(value)
}

/// Reads a regular, non-symlink file of bounded size.
fn read_regular(path: &std::path::Path, limit: u64) -> Result<Vec<u8>> {
    let meta = std::fs::symlink_metadata(path)?;
    if !meta.is_file() || meta.len() > limit {
        return Err("RTRL-3 checkpoint: unsafe or oversized file".into());
    }
    let bytes = std::fs::read(path)?;
    if bytes.len() as u64 != meta.len() {
        return Err("RTRL-3 checkpoint: file changed while reading".into());
    }
    Ok(bytes)
}

/// Writes `bytes` to `dir/name` without ever exposing a partial file under
/// the final name and without replacing an existing one.
fn publish_new(dir: &std::path::Path, name: &str, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    let target = dir.join(name);
    if std::fs::symlink_metadata(&target).is_ok() {
        return Err("RTRL-3 checkpoint: refusing to overwrite an existing file".into());
    }
    let partial = dir.join(format!(".{name}.partial.{}", std::process::id()));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&partial)?;
    let written = file
        .write_all(bytes)
        .and_then(|()| file.sync_all())
        .and_then(|()| std::fs::hard_link(&partial, &target));
    let _ = std::fs::remove_file(&partial);
    written?;
    Ok(())
}

fn fields<'a>(line: Option<&'a str>, tag: &str, count: usize) -> Result<Vec<&'a str>> {
    let line = line.ok_or("RTRL-3 checkpoint: truncated body")?;
    let cols: Vec<_> = line.split('\t').collect();
    if cols.len() != count || cols[0] != tag {
        return Err(format!("RTRL-3 checkpoint: malformed {tag} record").into());
    }
    Ok(cols)
}

impl ElasticRtrl3 {
    /// Canonical identity of the fixed low-rank coupling (not trained).
    fn coupling_identity(&self) -> String {
        let mut canonical = String::new();
        for value in self.coupling_u.iter().chain(self.coupling_v.iter()) {
            canonical.push_str(&bits(*value));
        }
        sha_hex(canonical.as_bytes())
    }

    fn encode_checkpoint(&self) -> Result<String> {
        let all_finite = self
            .local
            .iter()
            .flatten()
            .chain(self.h.iter())
            .chain(self.exact_scalar.iter())
            .chain(self.head_gain.iter())
            .chain(self.head_bias.iter())
            .chain(
                self.factors
                    .iter()
                    .flat_map(|f| f.u.iter().chain(f.v.iter())),
            )
            .all(|x| x.is_finite());
        if !all_finite {
            return Err("RTRL-3 checkpoint: refusing to persist non-finite state".into());
        }
        let c = self.cfg;
        let p = self.progress;
        let mut out = format!("{RTRL3_SCHEMA}\n");
        out.push_str(&format!(
            "C\t{}\t{}\t{}\t{}\t{}\t{}\n",
            c.hidden,
            c.eligibility_rank,
            c.mixing_rank,
            bits(c.learning_rate),
            bits(c.recurrent_clip_norm),
            c.seed
        ));
        out.push_str(&format!(
            "P\t{}\t{}\t{}\n",
            p.mor_steps, p.mor_parameter_changes, p.standalone_steps
        ));
        out.push_str(&format!("X\t{}\n", self.coupling_identity()));
        for (j, w) in self.local.iter().enumerate() {
            out.push_str(&format!(
                "L\t{j}\t{}\t{}\t{}\n",
                bits(w[0]),
                bits(w[1]),
                bits(w[2])
            ));
        }
        let row = |tag: &str, values: &[f64]| {
            let mut line = tag.to_owned();
            for v in values {
                line.push('\t');
                line.push_str(&bits(*v));
            }
            line.push('\n');
            line
        };
        out.push_str(&row("G", &self.head_gain));
        out.push_str(&row("B", &self.head_bias));
        out.push_str(&row("H", &self.h));
        out.push_str(&row("E", &self.exact_scalar));
        for (k, factor) in self.factors.iter().enumerate() {
            out.push_str(&format!("F\t{k}\t{:016x}", factor.rng.0));
            for v in factor.u.iter().chain(factor.v.iter()) {
                out.push('\t');
                out.push_str(&bits(*v));
            }
            out.push('\n');
        }
        out.push_str("END\n");
        Ok(out)
    }

    /// Persist the complete RTRL-3 state next to a sealed MOR snapshot.
    ///
    /// The body holds the configuration, explicit step counters, trained
    /// local coefficients, the fixed coupling identity, the standalone
    /// readout, the current recurrent state and every UORO factor with its
    /// RNG state, so continued training resumes bit-exactly. The manifest,
    /// written last, binds the body SHA-256 to the SHA-256 of the MOR joint
    /// ledger (`joint.sha256.tsv`), so a sidecar from another snapshot is
    /// refused. Neither file is ever overwritten or exposed partially.
    pub fn checkpoint_mor(&self, root: &std::path::Path) -> Result<()> {
        let meta = std::fs::symlink_metadata(root)?;
        if !meta.is_dir() {
            return Err("RTRL-3 checkpoint: root must be a real directory".into());
        }
        let joint = read_regular(&root.join(MOR_JOINT_FILE), 4096)?;
        let body = self.encode_checkpoint()?;
        publish_new(root, RTRL3_CHECKPOINT_FILE, body.as_bytes())?;
        let manifest = format!(
            "{RTRL3_JOIN}\t{}\t{}\n",
            sha_hex(&joint),
            sha_hex(body.as_bytes())
        );
        publish_new(root, RTRL3_MANIFEST_FILE, manifest.as_bytes())?;
        std::fs::File::open(root)?.sync_all()?;
        Ok(())
    }

    /// Fail-closed reopen of a checkpoint written by [`Self::checkpoint_mor`].
    ///
    /// Rejects a missing or replayed sidecar, a manifest bound to another MOR
    /// ledger, altered bytes, truncation, unknown schema, wrong dimensions,
    /// non-finite or out-of-range values and a coupling identity that does
    /// not match the deterministic reconstruction. There is no fallback to
    /// the scalar recurrent head.
    pub fn reopen_mor(root: &std::path::Path) -> Result<Self> {
        let meta = std::fs::symlink_metadata(root)?;
        if !meta.is_dir() {
            return Err("RTRL-3 checkpoint: root must be a real directory".into());
        }
        let manifest = read_regular(&root.join(RTRL3_MANIFEST_FILE), 4096)?;
        let manifest = std::str::from_utf8(&manifest)?;
        let signature: Vec<_> = manifest
            .strip_suffix('\n')
            .ok_or("RTRL-3 checkpoint: truncated manifest")?
            .split('\t')
            .collect();
        if signature.len() != 3 || signature[0] != RTRL3_JOIN {
            return Err("RTRL-3 checkpoint: unknown manifest schema".into());
        }
        let joint = read_regular(&root.join(MOR_JOINT_FILE), 4096)?;
        let raw = read_regular(&root.join(RTRL3_CHECKPOINT_FILE), RTRL3_MAX_BODY)?;
        if signature[1] != sha_hex(&joint) {
            return Err("RTRL-3 checkpoint: sidecar is bound to another MOR snapshot".into());
        }
        if signature[2] != sha_hex(&raw) {
            return Err("RTRL-3 checkpoint: body SHA-256 mismatch".into());
        }
        Self::decode_checkpoint(std::str::from_utf8(&raw)?)
    }

    fn decode_checkpoint(text: &str) -> Result<Self> {
        let body = text
            .strip_suffix("END\n")
            .ok_or("RTRL-3 checkpoint: truncated body")?;
        let mut lines = body.lines();
        if lines.next() != Some(RTRL3_SCHEMA) {
            return Err("RTRL-3 checkpoint: unknown body schema".into());
        }
        let c = fields(lines.next(), "C", 7)?;
        let cfg = Rtrl3Config {
            hidden: c[1].parse()?,
            eligibility_rank: c[2].parse()?,
            mixing_rank: c[3].parse()?,
            learning_rate: parse_bits(c[4])?,
            recurrent_clip_norm: parse_bits(c[5])?,
            seed: c[6].parse()?,
        };
        // Rebuild the deterministic fixed coupling, then overwrite every
        // trained or volatile field from the checkpoint.
        let mut model = Self::new(cfg)?;
        let (h, k) = (cfg.hidden, cfg.eligibility_rank);
        let p = fields(lines.next(), "P", 4)?;
        model.progress = Rtrl3Progress {
            mor_steps: p[1].parse()?,
            mor_parameter_changes: p[2].parse()?,
            standalone_steps: p[3].parse()?,
        };
        if model.progress.mor_parameter_changes
            > model.progress.mor_steps.saturating_mul((LOCAL * h) as u64)
        {
            return Err("RTRL-3 checkpoint: inconsistent step counters".into());
        }
        if fields(lines.next(), "X", 2)?[1] != model.coupling_identity() {
            return Err("RTRL-3 checkpoint: fixed coupling identity mismatch".into());
        }
        for j in 0..h {
            let l = fields(lines.next(), "L", 5)?;
            if l[1].parse::<usize>()? != j {
                return Err("RTRL-3 checkpoint: local coefficient index mismatch".into());
            }
            for (slot, field) in model.local[j].iter_mut().zip(&l[2..]) {
                *slot = parse_bounded(field, 2.0)?;
            }
        }
        let vector = |line: Option<&str>, tag: &str, len: usize, bound: f64| -> Result<Vec<f64>> {
            fields(line, tag, len + 1)?[1..]
                .iter()
                .map(|f| parse_bounded(f, bound))
                .collect()
        };
        let gain = vector(lines.next(), "G", BITS, 4.0)?;
        let bias = vector(lines.next(), "B", BITS, 4.0)?;
        model.head_gain.copy_from_slice(&gain);
        model.head_bias.copy_from_slice(&bias);
        model.h = vector(lines.next(), "H", h, 1.0)?;
        let scalar = vector(lines.next(), "E", LOCAL, f64::MAX)?;
        model.exact_scalar.copy_from_slice(&scalar);
        for (index, factor) in model.factors.iter_mut().enumerate() {
            let f = fields(lines.next(), "F", 3 + h + LOCAL * h)?;
            if f[1].parse::<usize>()? != index || f[2].len() != 16 {
                return Err("RTRL-3 checkpoint: malformed factor record".into());
            }
            let rng = u64::from_str_radix(f[2], 16)?;
            if rng == 0 {
                return Err("RTRL-3 checkpoint: degenerate factor RNG state".into());
            }
            factor.rng = Rng(rng);
            let values: Vec<f64> = f[3..]
                .iter()
                .map(|field| parse_bits(field))
                .collect::<Result<_>>()?;
            factor.u.copy_from_slice(&values[..h]);
            factor.v.copy_from_slice(&values[h..]);
        }
        debug_assert_eq!(model.factors.len(), k);
        if lines.next().is_some() {
            return Err("RTRL-3 checkpoint: trailing records".into());
        }
        Ok(model)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(hidden: usize, mixing_rank: usize, rank: usize, seed: u64) -> Rtrl3Config {
        Rtrl3Config {
            hidden,
            mixing_rank,
            eligibility_rank: rank,
            learning_rate: 0.005,
            recurrent_clip_norm: 1.0,
            seed,
        }
    }

    #[test]
    fn scalar_exact_eligibility_matches_rtrl2_analytical_trace() {
        let mut model = ElasticRtrl3::new(config(1, 0, 1, 42)).unwrap();
        model.local[0] = [0.65, 0.3, 0.2];
        let mut expected_h = 0.0;
        let mut expected = [0.0; 3];
        for (a, b) in [(b'a', b'b'), (b'c', b'd'), (b'e', b'f')] {
            let previous = expected_h;
            expected_h = (0.65 * previous + 0.3 * signal(b) + 0.2 * anf(a, b)).tanh();
            let d = 1.0 - expected_h * expected_h;
            let features = [previous, signal(b), anf(a, b)];
            for (p, sensitivity) in expected.iter_mut().enumerate() {
                *sensitivity = d * (features[p] + 0.65 * *sensitivity);
            }
            model.advance(a, b).unwrap();
            assert!((model.h[0] - expected_h).abs() < 1e-14);
            for (actual, wanted) in model.exact_scalar.iter().zip(expected) {
                assert!((actual - wanted).abs() < 1e-14);
            }
        }
    }

    fn terminal_mean(mut model: ElasticRtrl3, inputs: &[(u8, u8)]) -> f64 {
        model.reset_state();
        for &(a, b) in inputs {
            model.advance(a, b).unwrap();
        }
        model.mean_state()
    }

    #[test]
    fn two_state_low_rank_coupling_exact_reference_matches_finite_differences() {
        let model = ElasticRtrl3::new(config(2, 1, 1, 13)).unwrap();
        let inputs = [(b'a', b'b'), (b'c', b'd'), (b'e', b'f'), (b'g', b'h')];
        let h = model.cfg.hidden;
        let p = LOCAL * h;
        let mut state = vec![0.0; h];
        let mut jac = vec![vec![0.0; p]; h];
        for &(a, b) in &inputs {
            let previous = state.clone();
            let old = jac.clone();
            let mut projection = vec![0.0; model.cfg.mixing_rank];
            for (k, out) in projection.iter_mut().enumerate() {
                for (j, &prev) in previous.iter().enumerate() {
                    *out += model.coupling_v[k * h + j] * prev / h as f64;
                }
            }
            for (i, value) in state.iter_mut().enumerate() {
                let mut z = model.local[i][0] * previous[i]
                    + model.local[i][1] * signal(b)
                    + model.local[i][2] * anf(a, b);
                for (k, &projected) in projection.iter().enumerate() {
                    z += model.coupling_u[i * model.cfg.mixing_rank + k] * projected;
                }
                *value = z.tanh();
                let d = 1.0 - *value * *value;
                for parameter in 0..p {
                    let mut slope = model.local[i][0] * old[i][parameter];
                    for k in 0..model.cfg.mixing_rank {
                        for (j, item) in old.iter().enumerate() {
                            slope += model.coupling_u[i * model.cfg.mixing_rank + k]
                                * model.coupling_v[k * h + j]
                                * item[parameter]
                                / h as f64;
                        }
                    }
                    if parameter / LOCAL == i {
                        slope += [previous[i], signal(b), anf(a, b)][parameter % LOCAL];
                    }
                    jac[i][parameter] = d * slope;
                }
            }
        }
        for parameter in 0..p {
            let mut plus = model.clone();
            let mut minus = model.clone();
            plus.local[parameter / LOCAL][parameter % LOCAL] += 1e-6;
            minus.local[parameter / LOCAL][parameter % LOCAL] -= 1e-6;
            let numeric = (terminal_mean(plus, &inputs) - terminal_mean(minus, &inputs)) / 2e-6;
            let exact = jac.iter().map(|row| row[parameter]).sum::<f64>() / h as f64;
            assert!(
                (exact - numeric).abs() < 1e-7,
                "{parameter}: {exact}, {numeric}"
            );
        }
    }

    #[test]
    fn low_rank_uoro_is_unbiased_in_seed_ensemble_for_one_step() {
        let mut sums = [0.0; 6];
        let count = 4096usize;
        for seed in 1..=count {
            let mut model = ElasticRtrl3::new(config(2, 1, 1, seed as u64)).unwrap();
            model.advance(b'a', b'z').unwrap();
            let factor = &model.factors[0];
            let mean_u = factor.u.iter().sum::<f64>() / 2.0;
            for (p, value) in sums.iter_mut().enumerate() {
                *value += mean_u * factor.v[p] / count as f64;
            }
        }
        let reference = ElasticRtrl3::new(config(2, 1, 1, 1)).unwrap();
        let mut z = [0.0; 2];
        for (i, value) in z.iter_mut().enumerate() {
            *value = (reference.local[i][1] * signal(b'z')
                + reference.local[i][2] * anf(b'a', b'z'))
            .tanh();
        }
        for (p, &estimate) in sums.iter().enumerate() {
            let j = p / LOCAL;
            let direct = [0.0, signal(b'z'), anf(b'a', b'z')][p % LOCAL];
            let exact = (1.0 - z[j] * z[j]) * direct / 2.0;
            assert!(
                (estimate - exact).abs() < 0.075,
                "{p}: {estimate} vs {exact}"
            );
        }
    }

    #[test]
    fn bounded_memory_and_training_have_finite_read_only_evaluation() {
        for (h, r, k) in [(1, 0, 1), (8, 2, 2), (16, 4, 4), (32, 4, 8)] {
            let cfg = config(h, r, k, 99);
            let mut model = ElasticRtrl3::new(cfg).unwrap();
            assert_eq!(model.recurrent_trainable_parameters(), 3 * h);
            let bound = (4 * h + 3 + 2 * h * r + k * 4 * h + 16) * 8;
            assert_eq!(model.resident_payload_bytes(), bound);
            let training = model.train_document(b"aabbccddeeffaabbccddeeff").unwrap();
            assert_eq!(training.trained_bits, training.trained_bytes * 8);
            assert!(training.logloss_bits.is_finite());
            assert!(training.maximum_gradient_norm.is_finite());
            assert!(training.maximum_gradient_norm >= 0.0);
            assert!(training.clipped_steps <= training.trained_bytes);
            let (before, events) = model.evaluate_document(b"abacabadabacaba").unwrap();
            let (after, after_events) = model.evaluate_document(b"abacabadabacaba").unwrap();
            assert_eq!(events, after_events);
            assert_eq!(before, after);
        }
    }

    #[test]
    fn mor_scalar_exact_online_gradient_and_inference_match_rtrl2_equations() {
        let mut model = ElasticRtrl3::for_mor(config(1, 0, 1, 1)).unwrap();
        model.cfg.recurrent_clip_norm = 1e30;
        let mut reference = [0.65, 0.3, 0.2];
        let mut state = 0.0;
        let mut sensitivity = [0.0f64; 3];
        for (a, b) in [(b'a', b'z'), (b'c', b'd'), (b'e', b'f'), (b'g', b'h')] {
            let prev = state;
            state =
                (reference[0] * prev + reference[1] * signal(b) + reference[2] * anf(a, b)).tanh();
            let d = 1.0 - state * state;
            let direct = [prev, signal(b), anf(a, b)];
            for (p, value) in sensitivity.iter_mut().enumerate() {
                *value = d * (direct[p] + reference[0] * *value);
            }
            let actual = model.advance_mor(a, b).unwrap();
            assert_eq!(actual, state);
            let credit = -0.25;
            let update = model.learn_mor_credit(credit).unwrap();
            assert!(!update.clipped);
            for (p, value) in reference.iter_mut().enumerate() {
                *value = (*value - 0.005 * credit * sensitivity[p]).clamp(-2.0, 2.0);
            }
            assert_eq!(model.local[0], reference);
        }
        let mut inference = model.clone();
        inference.reset_state();
        let mut training_trace = model.clone();
        training_trace.reset_state();
        for (a, b) in [(b'a', b'b'), (b'c', b'd')] {
            let actual = inference.advance_mor_inference(a, b).unwrap();
            let expect = training_trace.advance_mor(a, b).unwrap();
            assert_eq!(actual, expect);
        }
    }

    #[test]
    fn mor_multi_state_updates_are_bounded_and_reject_nonfinite_credit() {
        for (h, m, k) in [(8, 2, 2), (16, 2, 4)] {
            let mut model = ElasticRtrl3::for_mor(config(h, m, k, 100)).unwrap();
            assert_eq!(model.recurrent_trainable_parameters(), 3 * h);
            for _ in 0..20 {
                assert!(model.advance_mor(b'a', b'b').unwrap().is_finite());
                let update = model.learn_mor_credit(0.3).unwrap();
                assert!(update.preclip_gradient_norm.is_finite());
            }
            assert!(model.learn_mor_credit(f64::NAN).is_err());
        }
    }

    #[test]
    fn rejects_invalid_dimensions_and_norms_without_allocation() {
        for (h, r, k) in [(0, 0, 1), (65, 0, 1), (2, 9, 1), (2, 1, 0), (2, 1, 17)] {
            assert!(ElasticRtrl3::new(config(h, r, k, 1)).is_err());
        }
        let mut bad = config(2, 1, 1, 1);
        bad.recurrent_clip_norm = f64::NAN;
        assert!(ElasticRtrl3::new(bad).is_err());
        bad.recurrent_clip_norm = 1.0;
        bad.seed = 0;
        assert!(ElasticRtrl3::new(bad).is_err());
    }

    fn audit_inputs() -> Vec<(u8, u8)> {
        b"the quick brown fox jumps; abcabd 0123"
            .windows(2)
            .map(|w| (w[0], w[1]))
            .collect()
    }

    #[test]
    fn uoro_audit_scalar_control_is_exact_and_template_is_frozen() {
        let model = ElasticRtrl3::for_mor(config(1, 0, 1, 7)).unwrap();
        let before = format!("{model:?}");
        let audit = model
            .audit_uoro_against_exact(&audit_inputs(), &[1, 2, 3])
            .unwrap();
        assert!((audit.mean_cosine - 1.0).abs() < 1e-12, "{audit:?}");
        assert!(audit.relative_rmse < 1e-12 && audit.relative_bias < 1e-12);
        assert_eq!(audit.mean_state_spread, 0.0);
        assert_eq!(format!("{model:?}"), before);
        assert!(model.audit_uoro_against_exact(&[], &[1]).is_err());
        assert!(model
            .audit_uoro_against_exact(&audit_inputs(), &[0])
            .is_err());
        assert!(ElasticRtrl3::new(config(32, 1, 1, 7))
            .unwrap()
            .audit_uoro_against_exact(&audit_inputs(), &[1])
            .is_err());
    }

    #[test]
    fn uoro_audit_estimate_rms_averages_squares_before_the_root() {
        let model = ElasticRtrl3::for_mor(config(2, 0, 1, 7)).unwrap();
        let seeds: Vec<u64> = (1..=256).collect();
        let inputs = [(0u8, 0u8)];
        let audit = model.audit_uoro_against_exact(&inputs, &seeds).unwrap();
        let mut squares = 0.0;
        for &seed in &seeds {
            let mut m = model.clone();
            m.reset_state();
            m.factors[0].rng = Rng(seed ^ 0x9e37_79b9_7f4a_7c15);
            m.advance(0, 0).unwrap();
            let mean_u = m.factors[0].u.iter().sum::<f64>() / 2.0;
            squares += m.factors[0]
                .v
                .iter()
                .map(|v| (mean_u * v).powi(2))
                .sum::<f64>();
        }
        let expected = (squares / (256.0 * 6.0)).sqrt();
        assert!(
            (audit.estimate_rms - expected).abs() < 1e-12,
            "{audit:?} vs {expected}"
        );
    }

    #[test]
    fn uoro_audit_is_unbiased_and_rank_reduces_variance() {
        let seeds: Vec<u64> = (1..=512).collect();
        for hidden in [2, 4] {
            let mut previous = f64::INFINITY;
            for rank in [1, 2, 4, 8] {
                let model = ElasticRtrl3::for_mor(config(hidden, 1, rank, 7)).unwrap();
                let audit = model
                    .audit_uoro_against_exact(&audit_inputs(), &seeds)
                    .unwrap();
                eprintln!("H={hidden} K={rank} {audit:?}");
                // Seed mean converges to the exact sensitivity much faster
                // than any single estimate does: the estimator is unbiased.
                assert!(audit.relative_bias < audit.relative_rmse / 4.0, "{audit:?}");
                // More independent factors give a lower single-seed error.
                assert!(audit.relative_rmse < previous, "{audit:?}");
                previous = audit.relative_rmse;
            }
        }
    }
}

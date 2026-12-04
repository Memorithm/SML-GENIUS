//! Trainable sparse Mixture-of-Routers + GF(2) ANF recurrent head.
//!
//! Two paged experts are *actually* evaluated and updated per bit, with an
//! analytic differentiable mixture gate. The recurrent scalar carries causal
//! state across bytes (reset at each document) and receives forward-mode
//! recurrent eligibility gradients. This is a small scientific bridge to SML's
//! ANF/MOR architecture, NOT a 25B language model, and not a discrete 1-bit
//! ANF weight learner. Monomials are fixed; gate/readout weights are learned.
use crate::{
    byte_factorization::ByteFactorization,
    elastic_ngram_paged_sha::{hex, Sha256},
    generation_store::{Commitment, GenerationStore},
    rtlr_elastic::RtlrElastic,
    rtrl3_elastic::{ElasticRtrl3, MorRtrl3Update, RTRL3_CHECKPOINT_FILE, RTRL3_MANIFEST_FILE},
    sparse_gradient_atlas::{SparseConfig, SparseGradientAtlas},
};
use std::{
    error::Error,
    fs::{self, File, OpenOptions},
    io::Write,
    path::Path,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const BUCKETS: usize = 256;
const GATE_FEATURES: usize = 4;
const VERSION: &str = "SML_MOR_ANF_RTRL_V1";
const ROUTER_LR: f64 = 0.04;
/// Optional final record of `mor_anf_head.tsv` naming a recurrence that is
/// not the scalar head. It lives inside the SHA-bound head, so deleting the
/// RTRL-3 sidecar or manifest can never turn the snapshot into a scalar one.
const RECURRENCE_KIND_RTRL3: &str = "K\tRTRL3_MOR_FULL_V1";
const RECURRENT_LR: f64 = 0.005;

fn mix(mut x: u64) -> u64 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58476d1ce4e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}

fn sig(x: f64) -> f64 {
    1.0 / (1.0 + (-x.clamp(-16.0, 16.0)).exp())
}

/// GF(2) algebraic normal form:
/// x0*y0 XOR x1*y1 XOR ... XOR x7*y7, genuinely nonlinear over GF(2).
fn anf_monomial(a: u8, b: u8) -> f64 {
    if (a & b).count_ones() & 1 == 0 {
        -1.0
    } else {
        1.0
    }
}

fn signal(b: u8) -> f64 {
    (f64::from(b.count_ones()) - 4.0) / 4.0
}

/// Differentiable recurrent proxy with *online forward-mode* eligibility.
/// The trace is exact for the current frozen-parameter recurrence. Updating
/// parameters between timesteps makes it an online RTRL approximation.
#[derive(Debug, Default, Clone, Copy)]
struct Trace {
    h: f64,
    dh: [f64; 3],
}

impl Trace {
    fn advance(self, a: u8, b: u8, weights: &[f64; 3]) -> Self {
        let x = signal(b);
        let nonlinear = anf_monomial(a, b);
        let h = (weights[0] * self.h + weights[1] * x + weights[2] * nonlinear).tanh();
        let d = 1.0 - h * h;
        Self {
            h,
            dh: [
                d * (self.h + weights[0] * self.dh[0]),
                d * (x + weights[0] * self.dh[1]),
                d * (nonlinear + weights[0] * self.dh[2]),
            ],
        }
    }
}

/// Per-document diagnostics for RTRL-2. A bound on the global Euclidean
/// norm of the *three-dimensional recurrent update gradient* is separate
/// from the MOR gate and sparse expert optimizer. No dense 50M Jacobian.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RtrlClipStats {
    pub predicted_bytes: u64,
    pub clipped_steps: u64,
    pub max_gradient_norm: f64,
    pub sum_gradient_norm: f64,
}

impl RtrlClipStats {
    pub fn accumulate(&mut self, other: Self) -> Result<()> {
        self.predicted_bytes = self
            .predicted_bytes
            .checked_add(other.predicted_bytes)
            .ok_or("RTRL-2 count overflow")?;
        self.clipped_steps = self
            .clipped_steps
            .checked_add(other.clipped_steps)
            .ok_or("RTRL-2 clipped-count overflow")?;
        self.max_gradient_norm = self.max_gradient_norm.max(other.max_gradient_norm);
        self.sum_gradient_norm += other.sum_gradient_norm;
        if !self.sum_gradient_norm.is_finite() {
            return Err("nonfinite RTRL-2 diagnostics".into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MorAnfCounters {
    pub supervised_target_bits: u64,
    pub routed_expert_updates: u64,
    pub router_parameter_updates: u64,
    pub unique_router_parameters: u64,
    pub recurrent_parameter_updates: u64,
    pub recurrence_steps: u64,
}

#[derive(Debug, Clone)]
struct Head {
    gate: [[f64; GATE_FEATURES]; BUCKETS],
    touched: [u8; BUCKETS],
    recurrence: [f64; 3],
    counters: MorAnfCounters,
}

impl Default for Head {
    fn default() -> Self {
        let mut gate = [[0f64; GATE_FEATURES]; BUCKETS];
        for row in &mut gate {
            row[2] = 0.25;
        }
        Self {
            gate,
            touched: [0u8; BUCKETS],
            recurrence: [0.65, 0.3, 0.2],
            counters: MorAnfCounters::default(),
        }
    }
}

/// Frozen-weight recurrence gradients of one document (issue #595), in
/// nats summed over every predicted bit. See
/// [`MorAnfRecurrent::frozen_recurrence_gradients`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrozenRecurrenceGradients {
    pub loss_nats: f64,
    pub events: u64,
    pub blocks: u64,
    pub bptt: [f64; 3],
    pub rtrl: [f64; 3],
    pub hybrid: [f64; 3],
}

/// How the hybrid credits the adjoint reaching a block start. Only `Exact`
/// is reachable from the public API; the others exist so tests can prove
/// that a reset or double-counted boundary is detected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HybridBoundary {
    Exact,
    #[cfg_attr(not(test), allow(dead_code))]
    ResetJ,
    #[cfg_attr(not(test), allow(dead_code))]
    DoubleCount,
}

struct MixturePrediction {
    p: f64,
    gate: f64,
    p0: f64,
    p1: f64,
    bucket: usize,
    features: [f64; GATE_FEATURES],
    first: u64,
    second: u64,
}

pub struct MorAnfRecurrent {
    atlas: SparseGradientAtlas,
    head: Head,
}

/// Files the in-place RTLR-V2 seal creates exclusively. A generation keeps
/// them; the live working directory drops them so it can be sealed again.
const RTLR_V2_SEAL_FILES: [&str; 4] = [
    "mor_anf_head.tsv",
    "joint.sha256.tsv",
    "rtlr_v2_full.tsv",
    "rtlr_v2_joint.sha256.tsv",
];

/// Files the in-place RTRL-3 seal creates exclusively (issue #602 snapshot
/// kind), removed from the working directory once its generation is durable.
const RTRL3_SEAL_FILES: [&str; 4] = [
    "mor_anf_head.tsv",
    "joint.sha256.tsv",
    RTRL3_CHECKPOINT_FILE,
    RTRL3_MANIFEST_FILE,
];

fn remove_rtlr_v2_seal(work: &Path) -> Result<()> {
    remove_seal(work, &RTLR_V2_SEAL_FILES)
}

fn remove_seal(work: &Path, files: &[&str]) -> Result<()> {
    for name in files {
        match fs::remove_file(work.join(name)) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    File::open(work)?.sync_all()?;
    Ok(())
}

fn hash_file(path: &Path) -> Result<String> {
    let data = fs::read(path)?;
    let mut digest = Sha256::default();
    digest.update(&data);
    Ok(hex(&digest.finish()))
}

/// Frozen recurrent state that drives read-only byte inference: the scalar
/// head sealed in the MOR snapshot, or a restored RTRL-3 / RTLR state.
#[derive(Clone, Debug)]
pub enum InferenceRecurrence {
    Scalar,
    Rtrl3(ElasticRtrl3),
    Rtlr(RtlrElastic),
}

/// A causal, read-only byte stream over a frozen MOR-ANF model: the
/// recurrent state is advanced exactly as in `evaluate_document*`, and the
/// next-byte distribution uses the last two bytes. Nothing is learned.
#[derive(Clone, Debug)]
pub struct MorAnfSession {
    recurrence: InferenceRecurrence,
    trace: Trace,
    previous: Option<u8>,
    last: Option<u8>,
    bytes: u64,
}

impl MorAnfSession {
    /// Bytes pushed so far.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.bytes
    }
}

impl MorAnfRecurrent {
    /// Start a document-local inference session (recurrent state reset, as
    /// every evaluator does at a document boundary).
    #[must_use]
    pub fn start_session(&self, recurrence: InferenceRecurrence) -> MorAnfSession {
        let recurrence = match recurrence {
            InferenceRecurrence::Scalar => InferenceRecurrence::Scalar,
            InferenceRecurrence::Rtrl3(mut state) => {
                state.reset_state();
                InferenceRecurrence::Rtrl3(state)
            }
            InferenceRecurrence::Rtlr(mut state) => {
                state.reset_state();
                InferenceRecurrence::Rtlr(state)
            }
        };
        MorAnfSession {
            recurrence,
            trace: Trace::default(),
            previous: None,
            last: None,
            bytes: 0,
        }
    }

    /// Feed one observed (or generated) byte. From the second byte on, the
    /// recurrence advances on (previous, byte) with inference-only updates.
    pub fn session_push(&self, session: &mut MorAnfSession, byte: u8) -> Result<()> {
        if let Some(a) = session.last {
            session.trace = match &mut session.recurrence {
                InferenceRecurrence::Scalar => {
                    session.trace.advance(a, byte, &self.head.recurrence)
                }
                InferenceRecurrence::Rtrl3(state) => Trace {
                    h: state.advance_mor_inference(a, byte)?,
                    dh: [0.0; 3],
                },
                InferenceRecurrence::Rtlr(state) => Trace {
                    h: state.advance_inference(a, byte)?,
                    dh: [0.0; 3],
                },
            };
        }
        session.previous = session.last;
        session.last = Some(byte);
        session.bytes = session.bytes.checked_add(1).ok_or("session overflow")?;
        Ok(())
    }

    /// Exact distribution of the next byte under the model's factorization
    /// (product of its eight binary decisions). Needs two context bytes.
    /// Only the page cache moves; parameters and counters are unchanged.
    pub fn next_byte_distribution(&mut self, session: &MorAnfSession) -> Result<[f64; 256]> {
        let (Some(a), Some(b)) = (session.previous, session.last) else {
            return Err("next-byte prediction needs two context bytes".into());
        };
        let mut heads = [None::<f64>; crate::byte_factorization::MAX_HEADS];
        let mut out = [0.0f64; 256];
        for (byte, slot) in out.iter_mut().enumerate() {
            let mut probability = 1.0f64;
            for (head, label) in self.decisions(byte as u8) {
                let p = match heads.get(head).copied().flatten() {
                    Some(p) => p,
                    None => {
                        let p = self.prediction(a, b, head, session.trace)?.p;
                        *heads.get_mut(head).ok_or("byte head out of range")? = Some(p);
                        p
                    }
                };
                probability *= if label { p } else { 1.0 - p };
            }
            *slot = probability;
        }
        let total: f64 = out.iter().sum();
        if !total.is_finite() || (total - 1.0).abs() > 1e-9 {
            return Err("next-byte distribution does not normalize".into());
        }
        Ok(out)
    }
}

impl MorAnfRecurrent {
    pub fn create(directory: &Path, config: SparseConfig) -> Result<Self> {
        Self::create_with_factorization(directory, config, ByteFactorization::IndependentBits)
    }

    /// Like [`Self::create`] with an explicit next-byte factorization.
    /// `MsbTree` predicts each bit conditioned on the bits already emitted for
    /// the same byte; the factorization is recorded in the atlas snapshot, so
    /// [`Self::reopen`] restores it without a new manifest field.
    pub fn create_with_factorization(
        directory: &Path,
        config: SparseConfig,
        factorization: ByteFactorization,
    ) -> Result<Self> {
        if config.pages < 2 {
            return Err("MOR needs at least two pages".into());
        }
        Ok(Self {
            atlas: SparseGradientAtlas::create_with_factorization(
                directory,
                config,
                factorization,
            )?,
            head: Head::default(),
        })
    }

    #[must_use]
    pub fn factorization(&self) -> ByteFactorization {
        self.atlas.factorization()
    }

    fn decisions(&self, byte: u8) -> [(usize, bool); 8] {
        self.atlas.factorization().decisions(byte)
    }

    pub fn counters(&self) -> MorAnfCounters {
        self.head.counters
    }

    pub fn atlas_counters(&self) -> crate::sparse_gradient_atlas::SparseCounters {
        self.atlas.counters()
    }

    fn candidates(&self, a: u8, b: u8, bit: usize) -> (u64, u64, usize) {
        let addr = (u64::from(a) << 16) | (u64::from(b) << 8) | bit as u64;
        let cap = self.atlas.config().pages;
        let first = mix(addr ^ 0x414e462d4d4f522d) % cap;
        let second = (first + 1 + mix(addr ^ 0x726f757465727632) % (cap - 1)) % cap;
        let bucket = (mix(addr ^ 0x9b27bd4f69af3a19) as usize) % BUCKETS;
        (first, second, bucket)
    }

    fn prediction(&mut self, a: u8, b: u8, bit: usize, trace: Trace) -> Result<MixturePrediction> {
        let (first, second, bucket) = self.candidates(a, b, bit);
        let nonlinear = anf_monomial(a, b);
        let feature = [
            1.0,
            nonlinear,
            trace.h,
            if bit & 1 == 0 { -1.0 } else { 1.0 },
        ];
        let theta = &self.head.gate[bucket];
        let logit = theta.iter().zip(feature).map(|(w, f)| w * f).sum::<f64>();
        let gate = sig(logit);
        let p0 = self.atlas.probability_on_page(first, a, b, bit)?;
        let p1 = self.atlas.probability_on_page(second, a, b, bit)?;
        let p = gate * p0 + (1.0 - gate) * p1;
        if !p.is_finite() || !(0.0..1.0).contains(&p) {
            return Err("invalid MOR mixture probability".into());
        }
        Ok(MixturePrediction {
            p,
            gate,
            p0,
            p1,
            bucket,
            features: feature,
            first,
            second,
        })
    }

    fn train_target(
        &mut self,
        a: u8,
        b: u8,
        bit: usize,
        label: bool,
        trace: Trace,
    ) -> Result<(f64, f64)> {
        let MixturePrediction {
            p,
            gate,
            p0,
            p1,
            bucket,
            features,
            first,
            second,
        } = self.prediction(a, b, bit, trace)?;
        let y = f64::from(u8::from(label));
        let loss = if label { -p.log2() } else { -(1.0 - p).log2() };
        // Gradients are for nats rather than bits, differing by ln(2) scale.
        let dl_dp = (p - y) / (p * (1.0 - p));
        let expert0 = dl_dp * gate * p0 * (1.0 - p0) / 4.0;
        let expert1 = dl_dp * (1.0 - gate) * p1 * (1.0 - p1) / 4.0;
        let dgate = dl_dp * (p0 - p1) * gate * (1.0 - gate);
        if !loss.is_finite() || !dgate.is_finite() {
            return Err("nonfinite MOR gradient".into());
        }
        // Snapshot prior recurrent readout coefficient for chain-rule credit.
        let recurrence_credit = dgate * self.head.gate[bucket][2];
        self.atlas
            .apply_expert_gradient(first, a, b, bit, expert0)?;
        self.atlas
            .apply_expert_gradient(second, a, b, bit, expert1)?;
        for (i, feature) in features.into_iter().enumerate() {
            let before = self.head.gate[bucket][i];
            let after = (before - ROUTER_LR * dgate * feature).clamp(-4.0, 4.0);
            if !after.is_finite() {
                return Err("nonfinite MOR parameter".into());
            }
            if after != before {
                if self.head.touched[bucket] & (1 << i) == 0 {
                    self.head.touched[bucket] |= 1 << i;
                    self.head.counters.unique_router_parameters += 1;
                }
                self.head.counters.router_parameter_updates += 1;
            }
            self.head.gate[bucket][i] = after;
        }
        self.head.counters.supervised_target_bits += 1;
        self.head.counters.routed_expert_updates += 2;
        Ok((loss, recurrence_credit))
    }

    pub fn train_document(&mut self, text: &[u8]) -> Result<(f64, u64)> {
        let mut trace = Trace::default();
        let mut loss = 0f64;
        let mut events = 0u64;
        for triple in text.windows(3) {
            trace = trace.advance(triple[0], triple[1], &self.head.recurrence);
            let mut recurrent_derivative = 0f64;
            for (bit, label) in self.decisions(triple[2]) {
                let (cost, credit) = self.train_target(triple[0], triple[1], bit, label, trace)?;
                loss += cost;
                recurrent_derivative += credit;
            }
            // Online RTRL eligibility for a three-parameter recurrent cell.
            // Gradient does not cross parameter updates at previous timesteps.
            for (index, sensitivity) in trace.dh.into_iter().enumerate() {
                let before = self.head.recurrence[index];
                let after =
                    (before - RECURRENT_LR * recurrent_derivative * sensitivity).clamp(-2.0, 2.0);
                if !after.is_finite() {
                    return Err("nonfinite recurrent parameter".into());
                }
                if after != before {
                    self.head.counters.recurrent_parameter_updates += 1;
                }
                self.head.recurrence[index] = after;
            }
            self.head.counters.recurrence_steps += 1;
            events += 1;
        }
        if !loss.is_finite() {
            return Err("nonfinite training document loss".into());
        }
        Ok((loss, events))
    }

    /// RTLR-ELASTIC: exact local RTRL on dynamically active independent
    /// recurrent cells. Every bit still updates the *same* physical two
    /// expert pages and same MOR gate as RTRL-2. Topology changes only
    /// after observing the complete TRAIN document loss.
    pub fn train_document_rtlr_elastic_paged(
        &mut self,
        text: &[u8],
        recurrent: &mut RtlrElastic,
    ) -> Result<(f64, u64)> {
        if text.len() < 3 {
            return Err("RTLR-ELASTIC paged training needs three bytes".into());
        }
        recurrent.reset_state();
        let mut loss = 0.0f64;
        let mut events = 0u64;
        for triple in text.windows(3) {
            let h = recurrent.advance_train(triple[0], triple[1])?;
            let trace = Trace { h, dh: [0.0; 3] };
            let mut credit = 0.0f64;
            for (bit, label) in self.decisions(triple[2]) {
                let (cost, local) = self.train_target(triple[0], triple[1], bit, label, trace)?;
                loss += cost;
                credit += local;
            }
            let changes = recurrent.learn_credit(credit)?;
            self.head.counters.recurrent_parameter_updates = self
                .head
                .counters
                .recurrent_parameter_updates
                .checked_add(changes)
                .ok_or("RTLR-ELASTIC recurrent counter overflow")?;
            self.head.counters.recurrence_steps += 1;
            events += 1;
        }
        if !loss.is_finite() || events != (text.len() - 2) as u64 {
            return Err("RTLR-ELASTIC nonfinite or mismatched training".into());
        }
        recurrent.observe_train_document(loss / events as f64)?;
        Ok((loss, events))
    }

    /// V2: same physical MOR expert updates, with an additional read-only
    /// pre-update TRAIN shadow prediction using only the anchor recurrent
    /// state. The TRAIN counterfactual is never a heldout input to the
    /// allocation policy, and the shadow does not update any weights.
    pub fn train_document_rtlr_v2_paged(
        &mut self,
        text: &[u8],
        recurrent: &mut RtlrElastic,
    ) -> Result<(f64, u64)> {
        if !recurrent.is_v2() || text.len() < 3 {
            return Err("RTLR-V2 paged requires enabled policy and three bytes".into());
        }
        recurrent.reset_state();
        let mut loss = 0.0f64;
        let mut shadow = 0.0f64;
        let mut events = 0u64;
        for triple in text.windows(3) {
            let h = recurrent.advance_train(triple[0], triple[1])?;
            let trace = Trace { h, dh: [0.0; 3] };
            let anchor = Trace {
                h: recurrent.anchor_state(),
                dh: [0.0; 3],
            };
            let mut credit = 0.0f64;
            for (bit, label) in self.decisions(triple[2]) {
                let shadow_p = if recurrent.active() > 1 {
                    self.prediction(triple[0], triple[1], bit, anchor)?.p
                } else {
                    // At one active cell the readout is exactly the anchor
                    // and both features are bit-identical.
                    self.prediction(triple[0], triple[1], bit, trace)?.p
                };
                shadow += if label {
                    -shadow_p.log2()
                } else {
                    -(1.0 - shadow_p).log2()
                };
                let (cost, local) = self.train_target(triple[0], triple[1], bit, label, trace)?;
                loss += cost;
                credit += local;
            }
            let changes = recurrent.learn_credit(credit)?;
            self.head.counters.recurrent_parameter_updates = self
                .head
                .counters
                .recurrent_parameter_updates
                .checked_add(changes)
                .ok_or("RTLR-V2 recurrent count overflow")?;
            self.head.counters.recurrence_steps += 1;
            events += 1;
        }
        if !loss.is_finite() || !shadow.is_finite() || events != (text.len() - 2) as u64 {
            return Err("RTLR-V2 invalid TRAIN shadow accounting".into());
        }
        recurrent.observe_train_document_v2(loss / events as f64, shadow / events as f64)?;
        Ok((loss, events))
    }

    /// Frozen, independent-document recurrent state, unchanged MOR experts.
    /// Policy decisions and elastic topology are never updated on heldout.
    pub fn evaluate_document_rtlr_elastic_paged(
        &mut self,
        text: &[u8],
        recurrent: &RtlrElastic,
    ) -> Result<(f64, u64)> {
        if text.len() < 3 {
            return Err("RTLR-ELASTIC paged evaluation needs three bytes".into());
        }
        let mut state = recurrent.clone();
        state.reset_state();
        let before = self.head.counters;
        let mut loss = 0.0f64;
        let mut events = 0u64;
        for triple in text.windows(3) {
            let h = state.advance_inference(triple[0], triple[1])?;
            let trace = Trace { h, dh: [0.0; 3] };
            for (bit, label) in self.decisions(triple[2]) {
                let p = self.prediction(triple[0], triple[1], bit, trace)?.p;
                loss += if label { -p.log2() } else { -(1.0 - p).log2() };
            }
            events += 1;
        }
        if !loss.is_finite() || before != self.head.counters {
            return Err("RTLR-ELASTIC heldout mutated parameters or nonfinite loss".into());
        }
        Ok((loss, events))
    }

    /// Shared physical expert/MOR learning with elastic RTRL-3 online
    /// recurrence. The same train_target() updates the *same* two disk
    /// pages per bit and the *same* learned gate as RTRL-2. Only the
    /// recurrent feature and recurrent eligibility optimizer change.
    ///
    /// Exactly 8 labels per predicted byte, one recurrent credit step
    /// per predicted byte, one document-local recurrent-state reset.
    pub fn train_document_rtrl3_paged(
        &mut self,
        text: &[u8],
        recurrent: &mut ElasticRtrl3,
    ) -> Result<(f64, u64, u64)> {
        if text.len() < 3 {
            return Err("RTRL-3 paged needs at least three source bytes".into());
        }
        recurrent.reset_state();
        let mut loss = 0.0f64;
        let mut events = 0u64;
        let mut clipped = 0u64;
        for triple in text.windows(3) {
            let hidden = recurrent.advance_mor(triple[0], triple[1])?;
            let feature = Trace {
                h: hidden,
                dh: [0.0; 3],
            };
            let mut credit = 0.0f64;
            for (bit, label) in self.decisions(triple[2]) {
                let (cost, local) = self.train_target(triple[0], triple[1], bit, label, feature)?;
                loss += cost;
                credit += local;
            }
            let MorRtrl3Update {
                changed_parameters,
                clipped: did_clip,
                ..
            } = recurrent.learn_mor_credit(credit)?;
            self.head.counters.recurrent_parameter_updates = self
                .head
                .counters
                .recurrent_parameter_updates
                .checked_add(changed_parameters)
                .ok_or("RTRL-3 recurrent parameter update counter overflow")?;
            self.head.counters.recurrence_steps += 1;
            events += 1;
            clipped += u64::from(did_clip);
        }
        if !loss.is_finite() || events != (text.len() - 2) as u64 {
            return Err("invalid RTRL-3 paged train totals".into());
        }
        Ok((loss, events, clipped))
    }

    /// Same expert pages and trained MOR gate as RTRL-2; only replace
    /// the recurrence with the frozen RTRL-3 state. Evaluation must
    /// never update the recurrent weights, sketches, or expert pages.
    pub fn evaluate_document_rtrl3_paged(
        &mut self,
        text: &[u8],
        recurrent: &ElasticRtrl3,
    ) -> Result<(f64, u64)> {
        if text.len() < 3 {
            return Err("RTRL-3 paged evaluation needs three bytes".into());
        }
        let mut state = recurrent.clone();
        state.reset_state();
        let before = self.head.counters;
        let mut loss = 0.0f64;
        let mut events = 0u64;
        for triple in text.windows(3) {
            let hidden = state.advance_mor_inference(triple[0], triple[1])?;
            let trace = Trace {
                h: hidden,
                dh: [0.0; 3],
            };
            for (bit, label) in self.decisions(triple[2]) {
                let p = self.prediction(triple[0], triple[1], bit, trace)?.p;
                loss += if label { -p.log2() } else { -(1.0 - p).log2() };
            }
            events += 1;
        }
        if !loss.is_finite() || before != self.head.counters {
            return Err("RTRL-3 paged heldout mutated parameters or nonfinite loss".into());
        }
        Ok((loss, events))
    }

    /// RTRL-2: online recurrent eligibility over the **whole source document**
    /// (without 16/128-position resets) and a bounded Euclidean update norm.
    /// Exact for a frozen recurrent cell; with online weight updates this
    /// remains a causal eligibility approximation, not backprop through those
    /// updates. The original RTRL, gate learning and paged experts are unchanged.
    ///
    /// The norm bound is applied only to the recurrent triple's gradient, NOT
    /// to expert or MOR gate gradients. 'clip_norm' must be finite and positive.
    pub fn train_document_rtrl_clipped(
        &mut self,
        text: &[u8],
        clip_norm: f64,
    ) -> Result<(f64, u64, RtrlClipStats)> {
        if text.len() < 3 || !clip_norm.is_finite() || clip_norm <= 0.0 {
            return Err("invalid RTRL-2 document or positive gradient norm bound".into());
        }
        let mut trace = Trace::default();
        let mut loss = 0.0f64;
        let mut stats = RtrlClipStats::default();
        for triple in text.windows(3) {
            trace = trace.advance(triple[0], triple[1], &self.head.recurrence);
            let mut recurrent_derivative = 0.0f64;
            for (bit, label) in self.decisions(triple[2]) {
                let (cost, credit) = self.train_target(triple[0], triple[1], bit, label, trace)?;
                loss += cost;
                recurrent_derivative += credit;
            }
            let gradient = trace
                .dh
                .map(|sensitivity| recurrent_derivative * sensitivity);
            // hypot-style scaling prevents squaring unbounded gradients.
            let max_component = gradient
                .iter()
                .fold(0.0f64, |max, value| max.max(value.abs()));
            if !max_component.is_finite() {
                return Err("nonfinite RTRL-2 recurrent gradient".into());
            }
            let norm = if max_component == 0.0 {
                0.0
            } else {
                max_component
                    * (gradient
                        .iter()
                        .map(|value| (value / max_component).powi(2))
                        .sum::<f64>())
                    .sqrt()
            };
            if !norm.is_finite() {
                return Err("nonfinite RTRL-2 recurrent norm".into());
            }
            let scale = if norm > clip_norm {
                stats.clipped_steps += 1;
                clip_norm / norm
            } else {
                1.0
            };
            stats.max_gradient_norm = stats.max_gradient_norm.max(norm);
            stats.sum_gradient_norm += norm;
            for (index, &value) in gradient.iter().enumerate() {
                let before = self.head.recurrence[index];
                // Preserve the original left-associative SGD expression
                // exactly when clipping is inactive (bitwise control).
                let after = if scale == 1.0 {
                    (before - RECURRENT_LR * recurrent_derivative * trace.dh[index])
                        .clamp(-2.0, 2.0)
                } else {
                    (before - RECURRENT_LR * value * scale).clamp(-2.0, 2.0)
                };
                if !after.is_finite() {
                    return Err("nonfinite RTRL-2 recurrent parameter".into());
                }
                if after != before {
                    self.head.counters.recurrent_parameter_updates += 1;
                }
                self.head.recurrence[index] = after;
            }
            self.head.counters.recurrence_steps += 1;
            stats.predicted_bytes += 1;
        }
        if !loss.is_finite() || !stats.sum_gradient_norm.is_finite() {
            return Err("nonfinite RTRL-2 total loss or norm sum".into());
        }
        Ok((loss, stats.predicted_bytes, stats))
    }

    pub fn evaluate_document(&mut self, text: &[u8]) -> Result<(f64, u64)> {
        let mut trace = Trace::default();
        let mut loss = 0f64;
        let mut events = 0u64;
        for triple in text.windows(3) {
            trace = trace.advance(triple[0], triple[1], &self.head.recurrence);
            for (bit, label) in self.decisions(triple[2]) {
                let p = self.prediction(triple[0], triple[1], bit, trace)?.p;
                loss += if label { -p.log2() } else { -(1.0 - p).log2() };
            }
            events += 1;
        }
        if !loss.is_finite() {
            return Err("nonfinite evaluation loss".into());
        }
        Ok((loss, events))
    }

    /// Frozen-weight loss (nats) and `dL/dh_t` summed over the bit targets
    /// of one predicted byte. Nothing is updated; only the page cache moves.
    fn frozen_step(&mut self, a: u8, b: u8, target: u8, h: f64) -> Result<(f64, f64)> {
        let trace = Trace { h, dh: [0.0; 3] };
        let mut loss = 0.0f64;
        let mut credit = 0.0f64;
        for (bit, label) in self.decisions(target) {
            let MixturePrediction {
                p,
                gate,
                p0,
                p1,
                bucket,
                ..
            } = self.prediction(a, b, bit, trace)?;
            let y = f64::from(u8::from(label));
            loss -= if label { p.ln() } else { (1.0 - p).ln() };
            let dl_dp = (p - y) / (p * (1.0 - p));
            credit += dl_dp * (p0 - p1) * gate * (1.0 - gate) * self.head.gate[bucket][2];
        }
        if !loss.is_finite() || !credit.is_finite() {
            return Err("nonfinite frozen recurrent credit".into());
        }
        Ok((loss, credit))
    }

    /// HYB-2 (issue #595): the exact gradient of the whole document's loss
    /// with respect to the three recurrence parameters, with *every* weight
    /// frozen, computed three ways so they can be compared:
    ///
    /// * `bptt`: full unrolled reverse mode over all stored states (O(T) RAM);
    /// * `rtrl`: forward-mode eligibility `J_t = dh_t/dtheta` (O(1) RAM);
    /// * `hybrid`: Williams/Zipser-style blocks of `block_bytes` predicted
    ///   bytes. `h` and `J` are carried across block boundaries; inside a
    ///   block, local losses are back-propagated through the stored block
    ///   states only, and the adjoint reaching the block start is credited
    ///   through the carried boundary sensitivity (`lambda_boundary * J`).
    ///   RAM is O(block_bytes).
    ///
    /// No parameter, counter or page is written. These are frozen-weight
    /// gradients: once parameters change between blocks, none of the three
    /// is the exact gradient of the online trajectory.
    pub fn frozen_recurrence_gradients(
        &mut self,
        text: &[u8],
        block_bytes: usize,
    ) -> Result<FrozenRecurrenceGradients> {
        self.frozen_recurrence_gradients_with(text, block_bytes, HybridBoundary::Exact)
    }

    fn frozen_recurrence_gradients_with(
        &mut self,
        text: &[u8],
        block_bytes: usize,
        boundary: HybridBoundary,
    ) -> Result<FrozenRecurrenceGradients> {
        if text.len() < 3 || block_bytes == 0 {
            return Err("frozen gradients need three bytes and a positive block".into());
        }
        let w = self.head.recurrence;
        // One forward pass of the frozen recurrence. The hybrid consumes it
        // block by block and keeps only the current block; the BPTT
        // reference keeps every state.
        let mut loss = 0.0f64;
        let mut rtrl = [0.0f64; 3];
        let mut trace = Trace::default();
        // (h_prev, x, nonlinear, h, credit) for every step, for the reference.
        let mut all = Vec::with_capacity(text.len() - 2);
        // Hybrid state.
        let mut hybrid = [0.0f64; 3];
        let mut boundary_j = [0.0f64; 3];
        let mut block = Vec::with_capacity(block_bytes.min(text.len()));
        let mut blocks = 0u64;
        let flush = |block: &mut Vec<(f64, f64, f64, f64, f64)>,
                     boundary_j: &mut [f64; 3],
                     hybrid: &mut [f64; 3]|
         -> u64 {
            if block.is_empty() {
                return 0;
            }
            // Reverse pass over the block's local losses only.
            let mut lambda = 0.0f64;
            for &(h_prev, x, nl, h, credit) in block.iter().rev() {
                lambda += credit;
                let d = 1.0 - h * h;
                let local = lambda * d;
                hybrid[0] += local * h_prev;
                hybrid[1] += local * x;
                hybrid[2] += local * nl;
                lambda = local * w[0];
            }
            // `lambda` is now dL_block / dh_{start-1}: credit it through the
            // sensitivity carried in from all earlier blocks.
            let factor = match boundary {
                HybridBoundary::Exact => 1.0,
                HybridBoundary::ResetJ => 0.0,
                HybridBoundary::DoubleCount => 2.0,
            };
            for k in 0..3 {
                hybrid[k] += factor * lambda * boundary_j[k];
            }
            // Carry J forward through the block for the next boundary.
            let mut j = match boundary {
                HybridBoundary::ResetJ => [0.0; 3],
                _ => *boundary_j,
            };
            for &(h_prev, x, nl, h, _) in block.iter() {
                let d = 1.0 - h * h;
                j = [
                    d * (h_prev + w[0] * j[0]),
                    d * (x + w[0] * j[1]),
                    d * (nl + w[0] * j[2]),
                ];
            }
            *boundary_j = j;
            block.clear();
            1
        };
        for triple in text.windows(3) {
            let h_prev = trace.h;
            trace = trace.advance(triple[0], triple[1], &w);
            let (cost, credit) = self.frozen_step(triple[0], triple[1], triple[2], trace.h)?;
            loss += cost;
            for (g, dh) in rtrl.iter_mut().zip(trace.dh) {
                *g += credit * dh;
            }
            let step = (
                h_prev,
                signal(triple[1]),
                anf_monomial(triple[0], triple[1]),
                trace.h,
                credit,
            );
            all.push(step);
            block.push(step);
            if block.len() == block_bytes {
                blocks += flush(&mut block, &mut boundary_j, &mut hybrid);
            }
        }
        blocks += flush(&mut block, &mut boundary_j, &mut hybrid);
        // Full unrolled BPTT reference over every stored state.
        let mut bptt = [0.0f64; 3];
        let mut lambda = 0.0f64;
        for &(h_prev, x, nl, h, credit) in all.iter().rev() {
            lambda += credit;
            let local = lambda * (1.0 - h * h);
            bptt[0] += local * h_prev;
            bptt[1] += local * x;
            bptt[2] += local * nl;
            lambda = local * w[0];
        }
        if !loss.is_finite()
            || bptt
                .iter()
                .chain(&rtrl)
                .chain(&hybrid)
                .any(|g| !g.is_finite())
        {
            return Err("nonfinite frozen recurrence gradient".into());
        }
        Ok(FrozenRecurrenceGradients {
            loss_nats: loss,
            events: all.len() as u64,
            blocks,
            bptt,
            rtrl,
            hybrid,
        })
    }

    fn encode_head(&self, rtrl3: bool) -> String {
        let c = self.head.counters;
        let mut out = format!(
            "{VERSION}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            self.atlas.config().pages,
            self.atlas.config().max_cached_pages,
            self.atlas.config().learning_rate.to_bits(),
            c.supervised_target_bits,
            c.routed_expert_updates,
            c.router_parameter_updates,
            c.unique_router_parameters,
            c.recurrent_parameter_updates,
            c.recurrence_steps,
            ROUTER_LR.to_bits()
        );
        out.push_str(&format!(
            "R\t{:016x}\t{:016x}\t{:016x}\n",
            self.head.recurrence[0].to_bits(),
            self.head.recurrence[1].to_bits(),
            self.head.recurrence[2].to_bits()
        ));
        for (i, row) in self.head.gate.iter().enumerate() {
            out.push_str(&format!(
                "{i}\t{:016x}\t{:016x}\t{:016x}\t{:016x}\t{}\n",
                row[0].to_bits(),
                row[1].to_bits(),
                row[2].to_bits(),
                row[3].to_bits(),
                self.head.touched[i]
            ));
        }
        if rtrl3 {
            out.push_str(RECURRENCE_KIND_RTRL3);
            out.push('\n');
        }
        out
    }

    /// Paired SHA ledger binds router/recurrence weights to exact atlas
    /// snapshot. A mid-write interruption invalidates rather than resuming.
    pub fn checkpoint(&mut self, root: &Path) -> Result<()> {
        self.checkpoint_kind(root, false)
    }

    fn checkpoint_kind(&mut self, root: &Path, rtrl3: bool) -> Result<()> {
        self.atlas.checkpoint(root)?;
        let mut head = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(root.join("mor_anf_head.tsv"))?;
        head.write_all(self.encode_head(rtrl3).as_bytes())?;
        head.sync_all()?;
        let weights_sha = hash_file(&root.join("mor_anf_head.tsv"))?;
        let atlas_sha = hash_file(&root.join("snapshot.tsv"))?;
        let mut manifest = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(root.join("joint.sha256.tsv"))?;
        writeln!(manifest, "{VERSION}\t{atlas_sha}\t{weights_sha}")?;
        manifest.sync_all()?;
        File::open(root)?.sync_all()?;
        Ok(())
    }

    /// Seal the original expert master, MOR router and complete RTLR-V2
    /// recurrent topology/controller in a single linked snapshot.
    pub fn checkpoint_rtlr_v2(&mut self, root: &Path, recurrence: &RtlrElastic) -> Result<()> {
        if !recurrence.is_v2() {
            return Err("RTLR-V2 checkpoint requires a V2 recurrent model".into());
        }
        self.checkpoint(root)?;
        recurrence.checkpoint_v2(root)?;
        Ok(())
    }

    /// Full fail-closed read-only restore. The sparse expert master and
    /// gate are SHA-validated by the established MOR opener, while the
    /// RTLR-V2 joint manifest binds all live/dormant recurrent state.
    pub fn reopen_rtlr_v2(root: &Path, config: SparseConfig) -> Result<(Self, RtlrElastic)> {
        let recurrence = RtlrElastic::reopen_v2(root)?;
        let model = Self::reopen(root, config)?;
        if model.counters().recurrence_steps != recurrence.stats().recurrent_steps
            || model.counters().recurrent_parameter_updates
                != recurrence.stats().recurrent_parameter_changes
        {
            return Err("RTLR-V2 physical MOR/recurrent training counters diverge".into());
        }
        Ok((model, recurrence))
    }

    /// Seal the live RTLR-V2 working directory `work` and publish it as the
    /// next immutable generation of `store` (issue #608). Training can go on
    /// in `work` afterwards: the exclusive seal files are removed from it once
    /// the generation that holds them is durable, or if the commit failed.
    pub fn commit_rtlr_v2_generation(
        &mut self,
        work: &Path,
        recurrence: &RtlrElastic,
        store: &GenerationStore,
    ) -> Result<Commitment> {
        let sealed = self.checkpoint_rtlr_v2(work, recurrence);
        let committed = sealed.and_then(|()| store.commit(work));
        remove_rtlr_v2_seal(work)?;
        committed
    }

    /// Copy the published generation of `store` into the new private
    /// directory `work`, verify it, and reopen the full RTLR-V2 model from
    /// that copy. With `pinned`, the generation must also match a commitment
    /// held outside the store root. Sealed generations are never mutated.
    pub fn resume_rtlr_v2_generation(
        store: &GenerationStore,
        pinned: Option<&Commitment>,
        work: &Path,
        config: SparseConfig,
    ) -> Result<(Self, RtlrElastic, Commitment)> {
        let commitment = match pinned {
            Some(pin) => {
                store.checkout_pinned(pin, work)?;
                pin.clone()
            }
            None => store.checkout(work)?,
        };
        let (model, recurrence) = Self::reopen_rtlr_v2(work, config)?;
        remove_rtlr_v2_seal(work)?;
        Ok((model, recurrence, commitment))
    }

    /// Seal the live RTRL-3 working directory `work` and publish it as the
    /// next immutable generation of `store` (issues #602 and #608). Training
    /// can go on in `work` afterwards: the exclusive seal files are removed
    /// from it once the generation is durable, or if the commit failed.
    pub fn commit_rtrl3_generation(
        &mut self,
        work: &Path,
        recurrence: &ElasticRtrl3,
        store: &GenerationStore,
    ) -> Result<Commitment> {
        let sealed = self.checkpoint_rtrl3(work, recurrence);
        let committed = sealed.and_then(|()| store.commit(work));
        remove_seal(work, &RTRL3_SEAL_FILES)?;
        committed
    }

    /// Copy the published (or `pinned`) generation of `store` into the new
    /// private directory `work`, verify it, and reopen the full RTRL-3 model
    /// (experts, router, recurrence, UORO sketches and RNG) from that copy.
    pub fn resume_rtrl3_generation(
        store: &GenerationStore,
        pinned: Option<&Commitment>,
        work: &Path,
        config: SparseConfig,
    ) -> Result<(Self, ElasticRtrl3, Commitment)> {
        let commitment = match pinned {
            Some(pin) => {
                store.checkout_pinned(pin, work)?;
                pin.clone()
            }
            None => store.checkout(work)?,
        };
        let (model, recurrence) = Self::reopen_rtrl3(work, config)?;
        remove_seal(work, &RTRL3_SEAL_FILES)?;
        Ok((model, recurrence, commitment))
    }

    /// Seal the MOR experts/router and the complete RTRL-3 recurrent state
    /// (see [`ElasticRtrl3::checkpoint_mor`]) in one linked snapshot.
    pub fn checkpoint_rtrl3(&mut self, root: &Path, recurrence: &ElasticRtrl3) -> Result<()> {
        self.checkpoint_rtrl3_counters(recurrence)?;
        // The RTRL-3 kind is sealed in the SHA-bound head *before* the sidecar
        // exists: an interrupted or stripped snapshot then fails closed.
        self.checkpoint_kind(root, true)?;
        recurrence.checkpoint_mor(root)?;
        Ok(())
    }

    fn checkpoint_rtrl3_counters(&self, recurrence: &ElasticRtrl3) -> Result<()> {
        let progress = recurrence.progress();
        if self.counters().recurrence_steps != progress.mor_steps
            || self.counters().recurrent_parameter_updates != progress.mor_parameter_changes
        {
            return Err("RTRL-3 physical MOR/recurrent training counters diverge".into());
        }
        Ok(())
    }

    /// Full fail-closed restore of an RTRL-3 snapshot: the MOR experts and
    /// gate are SHA-validated by the established opener, the RTRL-3 body is
    /// bound to that exact ledger, and the step counters of both must agree.
    /// A plain [`Self::reopen`] refuses such a snapshot rather than silently
    /// falling back to the scalar recurrent head.
    pub fn reopen_rtrl3(root: &Path, config: SparseConfig) -> Result<(Self, ElasticRtrl3)> {
        let (model, rtrl3) = Self::reopen_unchecked(root, config)?;
        if !rtrl3 {
            return Err("snapshot head does not declare RTRL-3 recurrent state".into());
        }
        let recurrence = ElasticRtrl3::reopen_mor(root)?;
        model.checkpoint_rtrl3_counters(&recurrence)?;
        Ok((model, recurrence))
    }

    pub fn reopen(root: &Path, config: SparseConfig) -> Result<Self> {
        let (model, rtrl3) = Self::reopen_unchecked(root, config)?;
        if rtrl3 || fs::symlink_metadata(root.join(RTRL3_MANIFEST_FILE)).is_ok() {
            return Err(
                "snapshot carries RTRL-3 recurrent state; reopen it with reopen_rtrl3".into(),
            );
        }
        Ok(model)
    }

    /// Returns the model and whether its sealed head declares RTRL-3 state.
    fn reopen_unchecked(root: &Path, config: SparseConfig) -> Result<(Self, bool)> {
        if config.pages < 2 {
            return Err("MOR needs at least two pages".into());
        }
        let evidence = fs::read_to_string(root.join("joint.sha256.tsv"))?;
        let signature: Vec<_> = evidence.trim_end().split('\t').collect();
        if signature.len() != 3
            || signature[0] != VERSION
            || signature[1] != hash_file(&root.join("snapshot.tsv"))?
            || signature[2] != hash_file(&root.join("mor_anf_head.tsv"))?
        {
            return Err("router/atlas joint SHA mismatch".into());
        }
        let atlas = SparseGradientAtlas::reopen(root, config)?;
        let text = fs::read_to_string(root.join("mor_anf_head.tsv"))?;
        let mut lines = text.lines();
        let headline = lines.next().ok_or("missing MOR header")?;
        let h: Vec<_> = headline.split('\t').collect();
        if h.len() != 11
            || h[0] != VERSION
            || h[1].parse::<u64>()? != config.pages
            || h[2].parse::<usize>()? != config.max_cached_pages
            || h[3].parse::<u32>()? != config.learning_rate.to_bits()
            || h[10].parse::<u64>()? != ROUTER_LR.to_bits()
        {
            return Err("MOR head config mismatch".into());
        }
        let mut head = Head {
            counters: MorAnfCounters {
                supervised_target_bits: h[4].parse()?,
                routed_expert_updates: h[5].parse()?,
                router_parameter_updates: h[6].parse()?,
                unique_router_parameters: h[7].parse()?,
                recurrent_parameter_updates: h[8].parse()?,
                recurrence_steps: h[9].parse()?,
            },
            ..Head::default()
        };
        let recurrence = lines.next().ok_or("missing RTRL weights")?;
        let r: Vec<_> = recurrence.split('\t').collect();
        if r.len() != 4 || r[0] != "R" {
            return Err("bad RTRL record".into());
        }
        for (dest, val) in head.recurrence.iter_mut().zip(&r[1..]) {
            *dest = f64::from_bits(u64::from_str_radix(val, 16)?);
            if !dest.is_finite() || dest.abs() > 2.0 {
                return Err("bad RTRL weight".into());
            }
        }
        let mut unique = 0u64;
        for (idx, row) in head.gate.iter_mut().enumerate() {
            let record = lines.next().ok_or("short MOR head")?;
            let f: Vec<_> = record.split('\t').collect();
            if f.len() != 6 || f[0].parse::<usize>()? != idx {
                return Err("bad MOR bucket index".into());
            }
            for (dest, val) in row.iter_mut().zip(&f[1..5]) {
                *dest = f64::from_bits(u64::from_str_radix(val, 16)?);
                if !dest.is_finite() || dest.abs() > 4.0 {
                    return Err("bad MOR weight".into());
                }
            }
            head.touched[idx] = f[5].parse()?;
            if head.touched[idx] >= 16 {
                return Err("bad router touch mask".into());
            }
            unique += u64::from(head.touched[idx].count_ones());
        }
        let rtrl3 = match lines.next() {
            None => false,
            Some(RECURRENCE_KIND_RTRL3) => true,
            Some(_) => return Err("unknown MOR head trailing record".into()),
        };
        if lines.next().is_some()
            || unique != head.counters.unique_router_parameters
            || head.counters.routed_expert_updates != head.counters.supervised_target_bits * 2
            || head.counters.supervised_target_bits != head.counters.recurrence_steps * 8
        {
            return Err("router accounting mismatch".into());
        }
        Ok((Self { atlas, head }, rtrl3))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};
    fn path(tag: &str) -> std::path::PathBuf {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("sml-mor-anf-{tag}-{}-{now}", std::process::id()))
    }
    fn config() -> SparseConfig {
        SparseConfig {
            pages: 32,
            max_cached_pages: 2,
            learning_rate: 0.25,
        }
    }

    #[test]
    fn anf_is_nonlinear_and_recurrence_has_correct_eligibility() {
        assert_eq!(anf_monomial(0, 0), -1.0);
        assert_eq!(anf_monomial(1, 1), 1.0);
        assert_eq!(anf_monomial(3, 3), -1.0);
        let params = [0.62, 0.31, 0.17];
        let mut trace = Trace::default();
        let seq = [(0x11, 0x93), (0x9a, 0xf0), (0x12, 0x32), (0x07, 0x14)];
        for (a, b) in seq {
            trace = trace.advance(a, b, &params);
        }
        for k in 0..3 {
            let mut perturbed = params;
            perturbed[k] += 1e-5;
            let mut probe = Trace::default();
            for (a, b) in seq {
                probe = probe.advance(a, b, &perturbed);
            }
            let numeric = (probe.h - trace.h) / 1e-5;
            assert!((trace.dh[k] - numeric).abs() < 2e-5, "parameter {k}");
        }
    }

    /// Bytes drawn from {0x00, 0xFF}: every bit of a target equals its first
    /// bit, so the true conditional law has 1 bit/byte of entropy.
    fn all_or_nothing(n: usize, seed: u64) -> Vec<u8> {
        let mut x = seed | 1;
        (0..n)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                if x >> 63 == 0 {
                    0x00
                } else {
                    0xff
                }
            })
            .collect()
    }

    fn fit_all_or_nothing(factorization: ByteFactorization, tag: &str) -> f64 {
        let root = path(tag);
        let mut model = MorAnfRecurrent::create_with_factorization(
            &root,
            SparseConfig {
                pages: 64,
                max_cached_pages: 4,
                learning_rate: 0.25,
            },
            factorization,
        )
        .unwrap();
        assert_eq!(model.factorization(), factorization);
        let train = all_or_nothing(3000, 0x51);
        let dev = all_or_nothing(1500, 0xd3);
        for _ in 0..4 {
            model.train_document(&train).unwrap();
        }
        let (loss, n) = model.evaluate_document(&dev).unwrap();
        fs::remove_dir_all(root).unwrap();
        loss / n as f64
    }

    #[test]
    fn msb_tree_models_dependence_between_bits_of_one_byte() {
        let independent = fit_all_or_nothing(ByteFactorization::IndependentBits, "indep");
        let tree = fit_all_or_nothing(ByteFactorization::MsbTree, "tree");
        // Independent bits cannot beat 8 x H(1/2) = 8 bits/byte by construction.
        assert!(independent > 7.5, "independent={independent}");
        assert!(tree < 2.0, "tree={tree}");
    }

    #[test]
    fn msb_tree_survives_checkpoint_and_every_trainer_variant() {
        let root = path("tree-ckpt");
        let mut model =
            MorAnfRecurrent::create_with_factorization(&root, config(), ByteFactorization::MsbTree)
                .unwrap();
        let doc: Vec<u8> = (0..300usize)
            .map(|n| if n % 17 < 9 { b'a' } else { b'b' })
            .collect();
        let (before, events) = model.evaluate_document(&doc).unwrap();
        assert!((before / events as f64 - 8.0).abs() < 1e-10);
        model.train_document(&doc).unwrap();
        model.train_document_rtrl_clipped(&doc, 1.0).unwrap();
        model.train_document_bptt(&doc, 64).unwrap();
        model.train_document_hyb2_boundary(&doc, 64).unwrap();
        let (after, _) = model.evaluate_document(&doc).unwrap();
        assert!(after < before * 0.8, "before {before} after {after}");
        // Four trainers, each 8 supervised decisions per predicted byte.
        assert_eq!(model.counters().supervised_target_bits, 4 * (300 - 2) * 8);
        model.checkpoint(&root).unwrap();
        let mut frozen = MorAnfRecurrent::reopen(&root, config()).unwrap();
        assert_eq!(frozen.factorization(), ByteFactorization::MsbTree);
        let (holdout, _) = frozen.evaluate_document(&doc).unwrap();
        assert!((holdout - after).abs() < 1e-9);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn mor_anf_recurrent_learns_and_checkpoint_is_immutable() {
        let root = path("fit");
        let mut train = MorAnfRecurrent::create(&root, config()).unwrap();
        let doc: Vec<u8> = (0..300usize)
            .map(|n| if n % 17 < 9 { b'a' } else { b'b' })
            .collect();
        let (before, n) = train.evaluate_document(&doc).unwrap();
        assert!((before / n as f64 - 8.0).abs() < 1e-10);
        for _ in 0..3 {
            train.train_document(&doc).unwrap();
        }
        let (after, count) = train.evaluate_document(&doc).unwrap();
        assert_eq!(n, count);
        assert!(after < before * 0.8, "before {before} after {after}");
        let m = train.counters();
        assert_eq!(m.supervised_target_bits, 3 * (300 - 2) * 8);
        assert_eq!(m.routed_expert_updates, 2 * m.supervised_target_bits);
        assert!(m.unique_router_parameters > 0);
        assert!(m.recurrent_parameter_updates > 0);
        assert!(train.atlas_counters().distinct_updated_parameters > 0);
        let expert_count = train.atlas_counters().parameter_updates;
        let router_count = train.counters();
        train.checkpoint(&root).unwrap();
        let mut frozen = MorAnfRecurrent::reopen(&root, config()).unwrap();
        let (holdout, _) = frozen.evaluate_document(&doc).unwrap();
        assert!((holdout - after).abs() < 1e-9);
        assert_eq!(frozen.atlas_counters().parameter_updates, expert_count);
        assert_eq!(frozen.counters(), router_count);
        // Read-only evaluation must not update parameters.
        frozen.evaluate_document(&doc).unwrap();
        assert_eq!(frozen.counters(), router_count);
        let mut corrupted = fs::read(root.join("mor_anf_head.tsv")).unwrap();
        corrupted[70] ^= 1;
        fs::write(root.join("mor_anf_head.tsv"), corrupted).unwrap();
        assert!(MorAnfRecurrent::reopen(&root, config()).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn two_candidates_differ_and_invalid_capacity_is_rejected() {
        let root = path("candidates");
        assert!(MorAnfRecurrent::create(
            &root,
            SparseConfig {
                pages: 1,
                ..config()
            }
        )
        .is_err());
        let mut model = MorAnfRecurrent::create(&root, config()).unwrap();
        for a in 0..10u8 {
            let (first, second, _) = model.candidates(a, 123, 7);
            assert_ne!(first, second);
            assert!(first < 32 && second < 32);
        }
        // A 1-byte document cannot reveal a future target.
        assert_eq!(model.train_document(b"A").unwrap().1, 0);
        assert_eq!(model.evaluate_document(b"A").unwrap().1, 0);
        fs::remove_dir_all(root).unwrap();
    }
}

/// Maximum number of consecutive predicted bytes retained for an exact
/// frozen-weight backward pass. Long documents use truncated BPTT windows.
pub const PAGED_BPTT_MAX_BYTES: usize = 512;

fn validate_paged_window(text: &[u8], window_bytes: usize) -> Result<()> {
    if text.len() < 3 || !(1..=PAGED_BPTT_MAX_BYTES).contains(&window_bytes) {
        return Err("invalid document or bounded recurrent window".into());
    }
    Ok(())
}

/// Pre-registered policy for the first mixed online / frozen-window pilot.
/// Three RTRL windows consolidate fast, one BPTT window consolidates a frozen
/// local history; no label is optimized twice and the split is data-independent.
pub const HYBRID_RTRL_WINDOWS: u64 = 3;
pub const HYBRID_CYCLE_WINDOWS: u64 = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HybridWindowCounts {
    pub rtrl_windows: u64,
    pub bptt_windows: u64,
    pub rtrl_target_bits: u64,
    pub bptt_target_bits: u64,
}

/// Loss reduction of one truncated-BPTT window (issue #593).
///
/// `Mean` divides every window gradient by the number of supervised bits
/// (8 per predicted byte) and is the historical behaviour. `Sum` applies the
/// gradient of the summed window loss, i.e. the same objective whose per-bit
/// terms the online RTRL arm applies without averaging.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BpttLossReduction {
    Mean,
    Sum,
}

/// Explicit, predeclared BPTT optimizer policy: loss reduction plus optional
/// L2 gradient-norm clips for the router, recurrent and physical expert
/// parameter groups. A clip rescales the whole group's reduced window
/// gradient when its norm exceeds the bound; it never changes routing
/// addresses or the ANF monomial topology, and learning rates are unchanged.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BpttUpdatePolicy {
    pub reduction: BpttLossReduction,
    pub router_clip_norm: Option<f64>,
    pub recurrent_clip_norm: Option<f64>,
    /// Bound on the norm of the window's per-application expert derivatives.
    pub expert_clip_norm: Option<f64>,
}

impl BpttUpdatePolicy {
    /// Historical behaviour of [`MorAnfRecurrent::train_document_bptt`].
    pub const MEAN_UNCLIPPED: Self = Self {
        reduction: BpttLossReduction::Mean,
        router_clip_norm: None,
        recurrent_clip_norm: None,
        expert_clip_norm: None,
    };

    pub fn validate(self) -> Result<Self> {
        let valid = |clip: Option<f64>| clip.is_none_or(|c| c.is_finite() && c > 0.0);
        if !valid(self.router_clip_norm)
            || !valid(self.recurrent_clip_norm)
            || !valid(self.expert_clip_norm)
        {
            return Err("BPTT clip norms must be finite and positive".into());
        }
        Ok(self)
    }
}

/// Measured gradient magnitudes and clip events of a policy BPTT document.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BpttUpdateStats {
    pub windows: u64,
    pub router_clipped_windows: u64,
    pub recurrent_clipped_windows: u64,
    pub expert_clipped_windows: u64,
    /// Largest pre-clip reduced gradient norm per group over all windows.
    pub max_router_norm: f64,
    pub max_recurrent_norm: f64,
    pub max_expert_norm: f64,
}

impl BpttUpdateStats {
    /// Add another document's or window's statistics: counts are summed
    /// (checked), maximum norms are maxed.
    pub fn accumulate(&mut self, add: Self) -> Result<()> {
        let sum = |a: u64, b: u64| a.checked_add(b).ok_or("BPTT stats overflow");
        self.windows = sum(self.windows, add.windows)?;
        self.router_clipped_windows = sum(self.router_clipped_windows, add.router_clipped_windows)?;
        self.recurrent_clipped_windows = sum(
            self.recurrent_clipped_windows,
            add.recurrent_clipped_windows,
        )?;
        self.expert_clipped_windows = sum(self.expert_clipped_windows, add.expert_clipped_windows)?;
        self.max_router_norm = self.max_router_norm.max(add.max_router_norm);
        self.max_recurrent_norm = self.max_recurrent_norm.max(add.max_recurrent_norm);
        self.max_expert_norm = self.max_expert_norm.max(add.max_expert_norm);
        Ok(())
    }
}

fn l2_norm(values: impl Iterator<Item = f64>) -> f64 {
    values.map(|v| v * v).sum::<f64>().sqrt()
}

/// Scale that brings `norm` down to `clip`, or exactly 1.0 when unclipped.
fn clip_scale(norm: f64, clip: Option<f64>) -> (f64, bool) {
    match clip {
        Some(bound) if norm > bound => (bound / norm, true),
        _ => (1.0, false),
    }
}

struct PagedBpttFrame {
    a: u8,
    b: u8,
    previous_h: f64,
    h: f64,
    decisions: [(usize, bool); 8],
    predictions: Vec<MixturePrediction>,
}

impl MorAnfRecurrent {
    /// Matched control for the bounded BPTT experiment: the established online
    /// RTRL update, reset at exactly the same window boundaries. The two arms
    /// see the same supervised byte positions and 2-byte causal contexts.
    pub fn train_document_rtrl_windowed(
        &mut self,
        text: &[u8],
        window_bytes: usize,
    ) -> Result<(f64, u64)> {
        validate_paged_window(text, window_bytes)?;
        let mut total_loss = 0.0;
        let mut total_events = 0u64;
        for begin in (0..text.len() - 2).step_by(window_bytes) {
            let end = begin.saturating_add(window_bytes).min(text.len() - 2);
            let (loss, events) = self.train_document(&text[begin..end + 2])?;
            total_loss += loss;
            total_events = total_events
                .checked_add(events)
                .ok_or("RTRL event count overflow")?;
        }
        if !total_loss.is_finite() {
            return Err("nonfinite windowed RTRL loss".into());
        }
        Ok((total_loss, total_events))
    }

    /// Mixed optimizer schedule: 3 successive online-RTRL windows followed by
    /// 1 exact truncated-BPTT window, all with identical causal 2-byte input
    /// context and recurrent reset boundaries. No example is replayed.
    ///
    /// This is a mixed *update schedule*, NOT a sum of RTRL+BPTT derivatives
    /// for the same target. It deliberately does not use heldout loss to choose
    /// the mix. Experts, gate and recurrence are one shared physical model.
    pub fn train_document_hybrid_windowed(
        &mut self,
        text: &[u8],
        window_bytes: usize,
    ) -> Result<(f64, u64, HybridWindowCounts)> {
        let (loss, events, counts, _) = self.hybrid_windowed(text, window_bytes, None)?;
        Ok((loss, events, counts))
    }

    /// [`Self::train_document_hybrid_windowed`] whose BPTT windows use an
    /// explicit loss-reduction / clip policy (issue #593). RTRL windows are
    /// unchanged. Returns the aggregated BPTT clip statistics as well.
    pub fn train_document_hybrid_windowed_with_policy(
        &mut self,
        text: &[u8],
        window_bytes: usize,
        policy: BpttUpdatePolicy,
    ) -> Result<(f64, u64, HybridWindowCounts, BpttUpdateStats)> {
        self.hybrid_windowed(text, window_bytes, Some(policy.validate()?))
    }

    fn hybrid_windowed(
        &mut self,
        text: &[u8],
        window_bytes: usize,
        policy: Option<BpttUpdatePolicy>,
    ) -> Result<(f64, u64, HybridWindowCounts, BpttUpdateStats)> {
        validate_paged_window(text, window_bytes)?;
        let mut stats = BpttUpdateStats::default();
        let mut loss_total = 0.0;
        let mut events_total = 0u64;
        let mut counts = HybridWindowCounts::default();
        for (index, begin) in (0..text.len() - 2).step_by(window_bytes).enumerate() {
            let end = begin.saturating_add(window_bytes).min(text.len() - 2);
            let context = &text[begin..end + 2];
            let do_bptt = u64::try_from(index)? % HYBRID_CYCLE_WINDOWS == HYBRID_CYCLE_WINDOWS - 1;
            let (loss, events) = if do_bptt {
                match policy {
                    // `None` keeps the historical trainer bit for bit.
                    None => self.train_document_bptt(context, window_bytes)?,
                    Some(policy) => {
                        let (loss, events, window) =
                            self.train_document_bptt_with_policy(context, window_bytes, policy)?;
                        stats.accumulate(window)?;
                        (loss, events)
                    }
                }
            } else {
                self.train_document(context)?
            };
            if !loss.is_finite() || events != u64::try_from(end - begin)? {
                return Err("invalid hybrid window exposure or loss".into());
            }
            let targets = events.checked_mul(8).ok_or("hybrid target overflow")?;
            if do_bptt {
                counts.bptt_windows = counts
                    .bptt_windows
                    .checked_add(1)
                    .ok_or("hybrid BPTT windows overflow")?;
                counts.bptt_target_bits = counts
                    .bptt_target_bits
                    .checked_add(targets)
                    .ok_or("hybrid BPTT targets overflow")?;
            } else {
                counts.rtrl_windows = counts
                    .rtrl_windows
                    .checked_add(1)
                    .ok_or("hybrid RTRL windows overflow")?;
                counts.rtrl_target_bits = counts
                    .rtrl_target_bits
                    .checked_add(targets)
                    .ok_or("hybrid RTRL targets overflow")?;
            }
            events_total = events_total
                .checked_add(events)
                .ok_or("hybrid events overflow")?;
            loss_total += loss;
        }
        if !loss_total.is_finite() || events_total != u64::try_from(text.len() - 2)? {
            return Err("invalid hybrid document aggregate".into());
        }
        Ok((loss_total, events_total, counts, stats))
    }

    /// Read-only heldout evaluator with the **same recurrent reset boundaries**
    /// for both online RTRL and truncated BPTT, without changing learned
    /// parameters. Only the read cache's page-load counters may advance.
    pub fn evaluate_document_windowed(
        &mut self,
        text: &[u8],
        window_bytes: usize,
    ) -> Result<(f64, u64)> {
        validate_paged_window(text, window_bytes)?;
        let mut total_loss = 0.0;
        let mut total_events = 0u64;
        for begin in (0..text.len() - 2).step_by(window_bytes) {
            let end = begin.saturating_add(window_bytes).min(text.len() - 2);
            let (loss, events) = self.evaluate_document(&text[begin..end + 2])?;
            total_loss += loss;
            total_events = total_events
                .checked_add(events)
                .ok_or("heldout event count overflow")?;
        }
        if !total_loss.is_finite() {
            return Err("nonfinite windowed heldout loss".into());
        }
        Ok((total_loss, total_events))
    }

    /// Train the *existing physical paged experts* and learned MOR/RTRL head
    /// under a single truncated sequence BPTT objective. Every window first
    /// freezes both expert predictions and every recurrent state, then computes
    /// the full backward pass before applying ANY parameter updates.
    ///
    /// The address-to-candidate mapping and ANF monomial topology remain fixed.
    /// No claim of learned discrete routing, 25B training, or chat readiness.
    /// The recurrent state resets at every document AND truncation boundary.
    /// The result is summed binary cross-entropy in bits and predicted bytes.
    pub fn train_document_bptt(&mut self, text: &[u8], window_bytes: usize) -> Result<(f64, u64)> {
        let (loss, events, _) = self.train_document_bptt_with_policy(
            text,
            window_bytes,
            BpttUpdatePolicy::MEAN_UNCLIPPED,
        )?;
        Ok((loss, events))
    }

    /// [`Self::train_document_bptt`] under an explicit loss-reduction and
    /// gradient-clip policy (issue #593). `MEAN_UNCLIPPED` is bit-identical
    /// to the historical trainer. Returns summed loss in bits, predicted
    /// bytes and the measured per-group gradient norms and clip events.
    pub fn train_document_bptt_with_policy(
        &mut self,
        text: &[u8],
        window_bytes: usize,
        policy: BpttUpdatePolicy,
    ) -> Result<(f64, u64, BpttUpdateStats)> {
        let policy = policy.validate()?;
        if text.len() < 3 || !(1..=PAGED_BPTT_MAX_BYTES).contains(&window_bytes) {
            return Err("invalid BPTT document length or bounded window".into());
        }
        let mut stats = BpttUpdateStats::default();
        let mut total_loss = 0.0;
        let mut total_events = 0u64;
        let predicted_bytes = text.len() - 2;
        for begin in (0..predicted_bytes).step_by(window_bytes) {
            let end = begin.saturating_add(window_bytes).min(predicted_bytes);
            let mut trace = Trace::default();
            let mut frames = Vec::with_capacity(end - begin);

            // Frozen-parameter forward pass: neither head nor atlas learns yet.
            for position in begin..end {
                let a = text[position];
                let b = text[position + 1];
                let previous_h = trace.h;
                trace = trace.advance(a, b, &self.head.recurrence);
                let decisions = self.decisions(text[position + 2]);
                let mut predictions = Vec::with_capacity(8);
                for (bit, _) in decisions {
                    predictions.push(self.prediction(a, b, bit, trace)?);
                }
                frames.push(PagedBpttFrame {
                    a,
                    b,
                    previous_h,
                    h: trace.h,
                    decisions,
                    predictions,
                });
            }

            let mut gate_grad = [[0.0f64; GATE_FEATURES]; BUCKETS];
            let mut recurrent_grad = [0.0f64; 3];
            // All sparse gradients refer to the same frozen atlas snapshot.
            let mut expert_grad = Vec::with_capacity(frames.len() * 16);
            let mut next_state_credit = 0.0f64;
            let mut window_loss_nats = 0.0f64;

            for frame in frames.iter().rev() {
                let mut state_credit = next_state_credit;
                for (pred, &(bit, label)) in frame.predictions.iter().zip(&frame.decisions) {
                    let y = f64::from(u8::from(label));
                    let p = pred.p.clamp(1e-12, 1.0 - 1e-12);
                    window_loss_nats -= y * p.ln() + (1.0 - y) * (1.0 - p).ln();
                    let dl_dp = (p - y) / (p * (1.0 - p));
                    let dl_dgate = dl_dp * (pred.p0 - pred.p1) * pred.gate * (1.0 - pred.gate);
                    let dl_dexpert0 = dl_dp * pred.gate * pred.p0 * (1.0 - pred.p0) / 4.0;
                    let dl_dexpert1 = dl_dp * (1.0 - pred.gate) * pred.p1 * (1.0 - pred.p1) / 4.0;

                    for (feature, &value) in pred.features.iter().enumerate() {
                        gate_grad[pred.bucket][feature] += dl_dgate * value;
                    }
                    // The gate is the sole path from expert loss to recurrent
                    // state. Its hidden coefficient is read before any update.
                    state_credit += dl_dgate * self.head.gate[pred.bucket][2];
                    expert_grad.push((pred.first, frame.a, frame.b, bit, dl_dexpert0));
                    expert_grad.push((pred.second, frame.a, frame.b, bit, dl_dexpert1));
                }

                let dz = state_credit * (1.0 - frame.h * frame.h);
                recurrent_grad[0] += dz * frame.previous_h;
                recurrent_grad[1] += dz * signal(frame.b);
                recurrent_grad[2] += dz * anf_monomial(frame.a, frame.b);
                next_state_credit = dz * self.head.recurrence[0];
            }

            let denom = match policy.reduction {
                BpttLossReduction::Mean => (frames.len() * 8) as f64,
                BpttLossReduction::Sum => 1.0,
            };
            let router_norm = l2_norm(gate_grad.iter().flatten().map(|g| g / denom));
            let recurrent_norm = l2_norm(recurrent_grad.iter().map(|g| g / denom));
            let expert_norm = l2_norm(expert_grad.iter().map(|entry| entry.4 / denom));
            let (router_scale, router_clipped) = clip_scale(router_norm, policy.router_clip_norm);
            let (recurrent_scale, recurrent_clipped) =
                clip_scale(recurrent_norm, policy.recurrent_clip_norm);
            let (expert_scale, expert_clipped) = clip_scale(expert_norm, policy.expert_clip_norm);
            // Unclipped groups keep the historical `g / denom` arithmetic.
            let scaled = |gradient: f64, scale: f64, clipped: bool| {
                if clipped {
                    gradient / denom * scale
                } else {
                    gradient / denom
                }
            };
            // Unclipped learning-rate steps keep the historical `lr * g / denom`
            // evaluation order, so MEAN_UNCLIPPED trajectories are bit-identical.
            let step = |lr: f64, gradient: f64, scale: f64, clipped: bool| {
                if clipped {
                    lr * (gradient / denom * scale)
                } else {
                    lr * gradient / denom
                }
            };
            if !window_loss_nats.is_finite()
                || !router_norm.is_finite()
                || !recurrent_norm.is_finite()
                || !expert_norm.is_finite()
                || !expert_grad.iter().all(|entry| {
                    let normalized = scaled(entry.4, expert_scale, expert_clipped);
                    normalized.is_finite() && normalized.abs() <= 32.0
                })
            {
                return Err("nonfinite or unbounded BPTT gradient".into());
            }

            // Preflight overflow before touching any trainable parameter.
            let steps = u64::try_from(frames.len())?;
            let targets = steps.checked_mul(8).ok_or("BPTT target overflow")?;
            let updated_targets = self
                .head
                .counters
                .supervised_target_bits
                .checked_add(targets)
                .ok_or("BPTT supervised count overflow")?;
            let updated_experts = self
                .head
                .counters
                .routed_expert_updates
                .checked_add(targets.checked_mul(2).ok_or("BPTT expert count overflow")?)
                .ok_or("BPTT expert count overflow")?;
            let updated_steps = self
                .head
                .counters
                .recurrence_steps
                .checked_add(steps)
                .ok_or("BPTT recurrence count overflow")?;

            // Physical disk-page updates, not synthetic capacity accounting.
            for (page, a, b, bit, derivative) in expert_grad {
                self.atlas.apply_expert_gradient(
                    page,
                    a,
                    b,
                    bit,
                    scaled(derivative, expert_scale, expert_clipped),
                )?;
            }
            for (bucket, derivatives) in gate_grad.iter().enumerate() {
                for (feature, &derivative) in derivatives.iter().enumerate() {
                    let before = self.head.gate[bucket][feature];
                    let after = (before
                        - step(ROUTER_LR, derivative, router_scale, router_clipped))
                    .clamp(-4.0, 4.0);
                    if after != before {
                        let mask = 1u8 << feature;
                        if self.head.touched[bucket] & mask == 0 {
                            self.head.touched[bucket] |= mask;
                            self.head.counters.unique_router_parameters += 1;
                        }
                        self.head.counters.router_parameter_updates += 1;
                    }
                    self.head.gate[bucket][feature] = after;
                }
            }
            for (index, &derivative) in recurrent_grad.iter().enumerate() {
                let before = self.head.recurrence[index];
                let after = (before
                    - step(RECURRENT_LR, derivative, recurrent_scale, recurrent_clipped))
                .clamp(-2.0, 2.0);
                if after != before {
                    self.head.counters.recurrent_parameter_updates += 1;
                }
                self.head.recurrence[index] = after;
            }
            self.head.counters.supervised_target_bits = updated_targets;
            self.head.counters.routed_expert_updates = updated_experts;
            self.head.counters.recurrence_steps = updated_steps;
            total_loss += window_loss_nats / std::f64::consts::LN_2;
            total_events = total_events
                .checked_add(steps)
                .ok_or("BPTT document event overflow")?;
            stats.windows += 1;
            stats.router_clipped_windows += u64::from(router_clipped);
            stats.recurrent_clipped_windows += u64::from(recurrent_clipped);
            stats.expert_clipped_windows += u64::from(expert_clipped);
            stats.max_router_norm = stats.max_router_norm.max(router_norm);
            stats.max_recurrent_norm = stats.max_recurrent_norm.max(recurrent_norm);
            stats.max_expert_norm = stats.max_expert_norm.max(expert_norm);
        }
        if !total_loss.is_finite() {
            return Err("nonfinite BPTT total loss".into());
        }
        Ok((total_loss, total_events, stats))
    }
    /// HYB-2: reverse-mode adjoints within a bounded block, plus forward-mode
    /// RTRL sensitivities carried across blocks for the block-entry state.
    /// The boundary term is (dL/dh_entry) * (dh_entry/dtheta) and is added
    /// exactly once to the locally unrolled recurrent-parameter gradient.
    ///
    /// Frozen-parameter derivatives match full BPTT; the online optimizer
    /// below intentionally changes weights per window, so inherited
    /// sensitivities across updates are *approximate*, not an exact gradient
    /// of the evolving-parameter training trajectory. Gates and atlas experts
    /// use the existing frozen-window gradients and actual disk page updates.
    /// Unlike HYB-1, recurrence state is NOT reset at window boundaries.
    pub fn train_document_hyb2_boundary(
        &mut self,
        text: &[u8],
        window_bytes: usize,
    ) -> Result<(f64, u64)> {
        if text.len() < 3 || !(1..=PAGED_BPTT_MAX_BYTES).contains(&window_bytes) {
            return Err("invalid HYB2 document length or bounded window".into());
        }
        // Boundary state and forward sensitivities survive truncation. They
        // are exact for a frozen model. With per-block weight updates these
        // sensitivities are eligibility approximations (not an exact replay).
        let mut boundary = Trace::default();
        let mut total_loss = 0.0;
        let mut total_events = 0u64;
        let predicted_bytes = text.len() - 2;
        for begin in (0..predicted_bytes).step_by(window_bytes) {
            let end = begin.saturating_add(window_bytes).min(predicted_bytes);
            let mut trace = boundary;
            let mut frames = Vec::with_capacity(end - begin);

            // Frozen-parameter forward pass: neither head nor atlas learns yet.
            for position in begin..end {
                let a = text[position];
                let b = text[position + 1];
                let previous_h = trace.h;
                trace = trace.advance(a, b, &self.head.recurrence);
                let decisions = self.decisions(text[position + 2]);
                let mut predictions = Vec::with_capacity(8);
                for (bit, _) in decisions {
                    predictions.push(self.prediction(a, b, bit, trace)?);
                }
                frames.push(PagedBpttFrame {
                    a,
                    b,
                    previous_h,
                    h: trace.h,
                    decisions,
                    predictions,
                });
            }

            let mut gate_grad = [[0.0f64; GATE_FEATURES]; BUCKETS];
            let mut recurrent_grad = [0.0f64; 3];
            // All sparse gradients refer to the same frozen atlas snapshot.
            let mut expert_grad = Vec::with_capacity(frames.len() * 16);
            let mut next_state_credit = 0.0f64;
            let mut window_loss_nats = 0.0f64;

            for frame in frames.iter().rev() {
                let mut state_credit = next_state_credit;
                for (pred, &(bit, label)) in frame.predictions.iter().zip(&frame.decisions) {
                    let y = f64::from(u8::from(label));
                    let p = pred.p.clamp(1e-12, 1.0 - 1e-12);
                    window_loss_nats -= y * p.ln() + (1.0 - y) * (1.0 - p).ln();
                    let dl_dp = (p - y) / (p * (1.0 - p));
                    let dl_dgate = dl_dp * (pred.p0 - pred.p1) * pred.gate * (1.0 - pred.gate);
                    let dl_dexpert0 = dl_dp * pred.gate * pred.p0 * (1.0 - pred.p0) / 4.0;
                    let dl_dexpert1 = dl_dp * (1.0 - pred.gate) * pred.p1 * (1.0 - pred.p1) / 4.0;

                    for (feature, &value) in pred.features.iter().enumerate() {
                        gate_grad[pred.bucket][feature] += dl_dgate * value;
                    }
                    // The gate is the sole path from expert loss to recurrent
                    // state. Its hidden coefficient is read before any update.
                    state_credit += dl_dgate * self.head.gate[pred.bucket][2];
                    expert_grad.push((pred.first, frame.a, frame.b, bit, dl_dexpert0));
                    expert_grad.push((pred.second, frame.a, frame.b, bit, dl_dexpert1));
                }

                let dz = state_credit * (1.0 - frame.h * frame.h);
                recurrent_grad[0] += dz * frame.previous_h;
                recurrent_grad[1] += dz * signal(frame.b);
                recurrent_grad[2] += dz * anf_monomial(frame.a, frame.b);
                next_state_credit = dz * self.head.recurrence[0];
            }

            // Reverse-mode adjoint of the block's entry state times its
            // inherited RTRL forward-mode Jacobian: credit for *all* history
            // before the current truncated block, exactly once.
            for (gradient, sensitivity) in recurrent_grad.iter_mut().zip(boundary.dh) {
                *gradient += next_state_credit * sensitivity;
            }
            // Advance both causal state and eligibility, without replaying
            // source bytes. Weight changes after this window make later
            // inherited eligibilities an online approximation.
            boundary = trace;
            let denom = (frames.len() * 8) as f64;
            if !window_loss_nats.is_finite()
                || !recurrent_grad.iter().all(|gradient| gradient.is_finite())
                || !gate_grad
                    .iter()
                    .flatten()
                    .all(|gradient| gradient.is_finite())
                || !expert_grad.iter().all(|entry| {
                    let normalized = entry.4 / denom;
                    normalized.is_finite() && normalized.abs() <= 32.0
                })
            {
                return Err("nonfinite or unbounded BPTT gradient".into());
            }

            // Preflight overflow before touching any trainable parameter.
            let steps = u64::try_from(frames.len())?;
            let targets = steps.checked_mul(8).ok_or("BPTT target overflow")?;
            let updated_targets = self
                .head
                .counters
                .supervised_target_bits
                .checked_add(targets)
                .ok_or("BPTT supervised count overflow")?;
            let updated_experts = self
                .head
                .counters
                .routed_expert_updates
                .checked_add(targets.checked_mul(2).ok_or("BPTT expert count overflow")?)
                .ok_or("BPTT expert count overflow")?;
            let updated_steps = self
                .head
                .counters
                .recurrence_steps
                .checked_add(steps)
                .ok_or("BPTT recurrence count overflow")?;

            // Physical disk-page updates, not synthetic capacity accounting.
            for (page, a, b, bit, derivative) in expert_grad {
                self.atlas
                    .apply_expert_gradient(page, a, b, bit, derivative / denom)?;
            }
            for (bucket, derivatives) in gate_grad.iter().enumerate() {
                for (feature, &derivative) in derivatives.iter().enumerate() {
                    let before = self.head.gate[bucket][feature];
                    let after = (before - ROUTER_LR * derivative / denom).clamp(-4.0, 4.0);
                    if after != before {
                        let mask = 1u8 << feature;
                        if self.head.touched[bucket] & mask == 0 {
                            self.head.touched[bucket] |= mask;
                            self.head.counters.unique_router_parameters += 1;
                        }
                        self.head.counters.router_parameter_updates += 1;
                    }
                    self.head.gate[bucket][feature] = after;
                }
            }
            for (index, &derivative) in recurrent_grad.iter().enumerate() {
                let before = self.head.recurrence[index];
                let after = (before - RECURRENT_LR * derivative / denom).clamp(-2.0, 2.0);
                if after != before {
                    self.head.counters.recurrent_parameter_updates += 1;
                }
                self.head.recurrence[index] = after;
            }
            self.head.counters.supervised_target_bits = updated_targets;
            self.head.counters.routed_expert_updates = updated_experts;
            self.head.counters.recurrence_steps = updated_steps;
            total_loss += window_loss_nats / std::f64::consts::LN_2;
            total_events = total_events
                .checked_add(steps)
                .ok_or("BPTT document event overflow")?;
        }
        if !total_loss.is_finite() {
            return Err("nonfinite HYB2 total loss".into());
        }
        Ok((total_loss, total_events))
    }
}

#[cfg(test)]
mod paged_bptt_tests {

    // ---- issue #595: HYB-2 exact block-boundary hybrid ----

    const HYB_TEXT: &[u8] =
        b"abcabd\x00\xffzq the quick brown fox; abcabd\x7f\x80 jumps over 0123 abcabd zz";

    fn hyb_model() -> (MorAnfRecurrent, std::path::PathBuf) {
        let (mut m, root) = model();
        // Train a little so the router readout of h is non-trivial, then use
        // a long-memory recurrence (w0 close to 1) for multi-block credit.
        for _ in 0..3 {
            m.train_document(HYB_TEXT).unwrap();
        }
        m.head.recurrence = [0.97, 0.4, 0.3];
        for row in m.head.gate.iter_mut() {
            row[2] = 1.5;
        }
        (m, root)
    }

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol * (1.0 + a.abs().max(b.abs()))
    }

    #[test]
    fn hybrid_frozen_gradient_equals_bptt_rtrl_and_finite_differences() {
        let (mut m, root) = hyb_model();
        let head = m.encode_head(false);
        let counters = m.counters();
        let updates = m.atlas_counters().parameter_updates;
        let reference = m
            .frozen_recurrence_gradients(HYB_TEXT, HYB_TEXT.len())
            .unwrap();
        assert!(
            reference.bptt.iter().all(|g| g.abs() > 1e-6),
            "{reference:?}"
        );
        for block in [1, 2, 3, 4, 7, 16, HYB_TEXT.len()] {
            let g = m.frozen_recurrence_gradients(HYB_TEXT, block).unwrap();
            assert_eq!(g.loss_nats.to_bits(), reference.loss_nats.to_bits());
            assert_eq!(g.blocks, (HYB_TEXT.len() as u64 - 2).div_ceil(block as u64));
            for k in 0..3 {
                assert!(close(g.hybrid[k], g.bptt[k], 1e-9), "block {block}: {g:?}");
                assert!(close(g.rtrl[k], g.bptt[k], 1e-9), "block {block}: {g:?}");
            }
        }
        // Central finite differences of the frozen document loss.
        let eps = 1e-6;
        for k in 0..3 {
            let base = m.head.recurrence;
            m.head.recurrence[k] = base[k] + eps;
            let up = m
                .frozen_recurrence_gradients(HYB_TEXT, 4)
                .unwrap()
                .loss_nats;
            m.head.recurrence[k] = base[k] - eps;
            let down = m
                .frozen_recurrence_gradients(HYB_TEXT, 4)
                .unwrap()
                .loss_nats;
            m.head.recurrence = base;
            let numeric = (up - down) / (2.0 * eps);
            assert!(
                close(numeric, reference.bptt[k], 1e-5),
                "param {k}: numeric {numeric} vs {}",
                reference.bptt[k]
            );
        }
        // Strictly read-only: weights, counters and expert updates unchanged.
        assert_eq!(m.encode_head(false), head);
        assert_eq!(m.counters(), counters);
        assert_eq!(m.atlas_counters().parameter_updates, updates);
        drop(m);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn hybrid_detects_reset_or_double_counted_boundary_credit() {
        let (mut m, root) = hyb_model();
        let block = 4;
        // The recurrence carries a real dependency across at least 3 blocks:
        // changing only the first input byte still moves h 4 blocks later.
        let mut changed = HYB_TEXT.to_vec();
        changed[1] ^= 0xff;
        let (mut a, mut b) = (Trace::default(), Trace::default());
        let w = m.head.recurrence;
        for (t, (x, y)) in HYB_TEXT.windows(3).zip(changed.windows(3)).enumerate() {
            a = a.advance(x[0], x[1], &w);
            b = b.advance(y[0], y[1], &w);
            if t == 4 * block {
                assert!(
                    (a.h - b.h).abs() > 1e-4,
                    "dependency vanished: {}",
                    a.h - b.h
                );
            }
        }
        let exact = m.frozen_recurrence_gradients(HYB_TEXT, block).unwrap();
        for fault in [HybridBoundary::ResetJ, HybridBoundary::DoubleCount] {
            let wrong = m
                .frozen_recurrence_gradients_with(HYB_TEXT, block, fault)
                .unwrap();
            // The faulty variants agree on loss and on the BPTT reference ...
            assert_eq!(wrong.bptt, exact.bptt);
            // ... but their hybrid gradient visibly misses the reference.
            let error = (0..3)
                .map(|k| (wrong.hybrid[k] - exact.bptt[k]).abs())
                .fold(0.0, f64::max);
            assert!(error > 1e-4, "{fault:?} not detected: {error}");
            assert!((0..3).any(|k| !close(wrong.hybrid[k], exact.bptt[k], 1e-7)));
        }
        assert!(m.frozen_recurrence_gradients(HYB_TEXT, 0).is_err());
        assert!(m.frozen_recurrence_gradients(b"ab", 4).is_err());
        drop(m);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn bptt_mean_unclipped_trajectory_matches_historical_trainer() {
        let (mut m, root) = model();
        let text = b"abcddcbaabcddcbaabcddcba";
        let mut losses = Vec::new();
        for _ in 0..3 {
            losses.push(m.train_document_bptt(text, 32).unwrap().0.to_bits());
            losses.push(m.train_document_bptt(&text[3..], 7).unwrap().0.to_bits());
        }
        m.checkpoint(&root).unwrap();
        let head = hash_file(&root.join("mor_anf_head.tsv")).unwrap();
        let atlas = hash_file(&root.join("snapshot.tsv")).unwrap();
        // Recorded from the trainer before BpttUpdatePolicy existed (main at
        // e59e37f): the default path must reproduce old trajectories exactly.
        assert_eq!(
            losses,
            [
                0x4066_0000_0000_000a,
                0x4062_f94d_f866_5e76,
                0x4065_eeec_7463_d8e2,
                0x4062_ea5c_c067_0b52,
                0x4065_ddeb_fd33_3878,
                0x4062_db7c_8698_967f,
            ]
        );
        assert_eq!(
            head,
            "4a9c004d5f7f9e08cc868b361fbd15e94f33f1495d030a2b7f2958615940295d"
        );
        assert_eq!(
            atlas,
            "19efe381a781c097954545c78800ea1c90adaac03fd94168ea55d8fe52be835a"
        );
        drop(m);
        fs::remove_dir_all(root).unwrap();
    }
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn model() -> (MorAnfRecurrent, std::path::PathBuf) {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("sml-paged-bptt-{}-{now}", std::process::id()));
        let model = MorAnfRecurrent::create(
            &root,
            SparseConfig {
                pages: 32,
                max_cached_pages: 3,
                learning_rate: 0.25,
            },
        )
        .unwrap();
        (model, root)
    }

    #[test]
    fn trainable_paged_experts_and_bptt_head_improve_supervised_loss() {
        let (mut model, root) = model();
        let document: Vec<u8> = (0..98)
            .map(|i| if i % 5 < 3 { b'a' } else { b'b' })
            .collect();
        let (before, events) = model.evaluate_document(&document).unwrap();
        assert_eq!(events, 96);
        for _ in 0..16 {
            let (_, trained_events) = model.train_document_bptt(&document, 32).unwrap();
            assert_eq!(trained_events, events);
        }
        let (after, _) = model.evaluate_document(&document).unwrap();
        assert!(after < before, "before={before} after={after}");
        let head = model.counters();
        let atlas = model.atlas_counters();
        assert_eq!(head.supervised_target_bits, 16 * 96 * 8);
        assert_eq!(head.routed_expert_updates, 2 * head.supervised_target_bits);
        assert_eq!(head.recurrence_steps, 16 * 96);
        assert!(head.router_parameter_updates > 0);
        assert!(head.recurrent_parameter_updates > 0);
        assert!(atlas.distinct_updated_parameters > 0);
        assert_eq!(atlas.supervised_bits, head.routed_expert_updates);
        drop(model);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn recurrent_bptt_gradient_matches_finite_difference_on_paged_experts() {
        let (mut model, root) = model();
        let warmup = b"abcddcbaabcddcbaabcddcba";
        for _ in 0..8 {
            model.train_document_bptt(warmup, 32).unwrap();
        }
        let probe = b"abacabadabacaba";
        let epsilon = 1e-5;
        let original = model.head.recurrence[1];

        model.head.recurrence[1] = original + epsilon;
        let (plus, events) = model.evaluate_document(probe).unwrap();
        model.head.recurrence[1] = original - epsilon;
        let (minus, _) = model.evaluate_document(probe).unwrap();
        model.head.recurrence[1] = original;

        let numerical =
            (plus - minus) / (2.0 * epsilon) * std::f64::consts::LN_2 / (events * 8) as f64;
        model.train_document_bptt(probe, 512).unwrap();
        let analytical = (original - model.head.recurrence[1]) / RECURRENT_LR;
        assert!(
            (analytical - numerical).abs() < 1e-6,
            "analytical={analytical} numerical={numerical}"
        );
        drop(model);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rtlr_elastic_single_cell_is_identical_to_original_paged_rtrl2() {
        use crate::rtlr_elastic::RtlrElasticConfig;
        let (mut baseline, path_old) = model();
        let (mut joined, path_new) = model();
        let mut recurrence = RtlrElastic::new(RtlrElasticConfig {
            max_active: 1,
            learning_rate: 0.005,
            grow_above_bpc: 4.1,
            shrink_below_bpc: 3.8,
            patience: 2,
            warmup_documents: 2,
            seed: 17,
        })
        .unwrap();
        let text = b"ababaccccccabababababaadddabbccaaadadadadab";
        let (old_loss, old_events) = baseline.train_document(text).unwrap();
        let (new_loss, new_events) = joined
            .train_document_rtlr_elastic_paged(text, &mut recurrence)
            .unwrap();
        assert_eq!(old_loss, new_loss);
        assert_eq!(old_events, new_events);
        assert_eq!(baseline.counters(), joined.counters());
        assert_eq!(
            baseline.atlas_counters().parameter_updates,
            joined.atlas_counters().parameter_updates
        );
        let (old_dev, old_eval_events) = baseline.evaluate_document(text).unwrap();
        let counts = joined.counters();
        let stats = recurrence.stats();
        let (new_dev, new_eval_events) = joined
            .evaluate_document_rtlr_elastic_paged(text, &recurrence)
            .unwrap();
        assert_eq!(old_dev, new_dev);
        assert_eq!(old_eval_events, new_eval_events);
        assert_eq!(counts, joined.counters());
        assert_eq!(stats, recurrence.stats());
        drop(baseline);
        drop(joined);
        fs::remove_dir_all(path_old).unwrap();
        fs::remove_dir_all(path_new).unwrap();
    }

    #[test]
    fn rtlr_v2_integrated_physical_checkpoint_roundtrip_and_corruption_gates() {
        use crate::rtlr_elastic::{RtlrElasticConfig, RtlrV2Policy};
        let (mut model, root) = model();
        let policy = RtlrV2Policy {
            ewma_alpha: 0.25,
            plateau_tolerance_bpc: 0.05,
            marginal_cost_bpc_per_cell: 0.001,
        };
        let mut rt = RtlrElastic::new_v2(
            RtlrElasticConfig {
                max_active: 4,
                learning_rate: 0.005,
                grow_above_bpc: 4.1,
                shrink_below_bpc: 3.8,
                patience: 1,
                warmup_documents: 1,
                seed: 17,
            },
            policy,
            &root.join("rtlr_v2_dormant"),
        )
        .unwrap();
        let doc = b"ababaccccccabababababaadddabbccaaadadadadab";
        for _ in 0..4 {
            model.train_document_rtlr_v2_paged(doc, &mut rt).unwrap();
        }
        // Force a real SHA-checked, non-empty dormant bank with one live
        // anchor, while retaining trained recurrent weights.
        for _ in 0..8 {
            if rt.active() > 1 {
                break;
            }
            rt.observe_train_document_v2(7.9, 7.9).unwrap();
        }
        assert!(rt.active() > 1);
        for _ in 0..8 {
            if rt.active() == 1 {
                break;
            }
            rt.observe_train_document_v2(6.0, 5.0).unwrap();
        }
        assert_eq!(rt.active(), 1);
        assert!(root.join("rtlr_v2_dormant/cell-001.tsv").is_file());
        let (baseline, count) = model
            .evaluate_document_rtlr_elastic_paged(doc, &rt)
            .unwrap();
        let original_counters = model.counters();
        let original_stats = rt.stats();
        model.checkpoint_rtlr_v2(&root, &rt).unwrap();
        let (mut reopened, restored) =
            MorAnfRecurrent::reopen_rtlr_v2(&root, model.atlas.config()).unwrap();
        let (after, events) = reopened
            .evaluate_document_rtlr_elastic_paged(doc, &restored)
            .unwrap();
        assert_eq!(baseline, after);
        assert_eq!(count, events);
        assert_eq!(original_counters, reopened.counters());
        assert_eq!(original_stats, restored.stats());
        assert_eq!(restored.active(), rt.active());
        let recurrent_data = fs::read(root.join("rtlr_v2_full.tsv")).unwrap();
        fs::write(root.join("rtlr_v2_full.tsv"), b"corrupted").unwrap();
        assert!(MorAnfRecurrent::reopen_rtlr_v2(&root, model.atlas.config()).is_err());
        fs::write(root.join("rtlr_v2_full.tsv"), &recurrent_data).unwrap();
        let bank_file = root.join("rtlr_v2_dormant/cell-001.tsv");
        let parked = fs::read(&bank_file).unwrap();
        fs::write(&bank_file, b"tampered").unwrap();
        assert!(MorAnfRecurrent::reopen_rtlr_v2(&root, model.atlas.config()).is_err());
        fs::write(&bank_file, parked).unwrap();
        let head = fs::read(root.join("mor_anf_head.tsv")).unwrap();
        fs::write(root.join("mor_anf_head.tsv"), b"wrong gate").unwrap();
        assert!(MorAnfRecurrent::reopen_rtlr_v2(&root, model.atlas.config()).is_err());
        fs::write(root.join("mor_anf_head.tsv"), head).unwrap();
        let (mut final_model, final_recurrence) =
            MorAnfRecurrent::reopen_rtlr_v2(&root, model.atlas.config()).unwrap();
        let (again, _) = final_model
            .evaluate_document_rtlr_elastic_paged(doc, &final_recurrence)
            .unwrap();
        assert_eq!(again, baseline);
        drop(final_model);
        drop(reopened);
        drop(model);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rtlr_v2_paged_shared_experts_exact_scalar_control_and_shadow_only_train() {
        use crate::rtlr_elastic::{RtlrElasticConfig, RtlrV2Policy};
        let (mut baseline, root_baseline) = model();
        let (mut joined, root_v2) = model();
        let bank = root_v2.join("rtlr_v2_bank");
        let mut recurrent = RtlrElastic::new_v2(
            RtlrElasticConfig {
                max_active: 1,
                learning_rate: 0.005,
                grow_above_bpc: 4.1,
                shrink_below_bpc: 3.8,
                patience: 2,
                warmup_documents: 2,
                seed: 17,
            },
            RtlrV2Policy {
                ewma_alpha: 0.25,
                plateau_tolerance_bpc: 0.05,
                marginal_cost_bpc_per_cell: 0.001,
            },
            &bank,
        )
        .unwrap();
        let text = b"ababaccccccabababababaadddabbccaaadadadadab";
        let (a, a_events) = baseline.train_document(text).unwrap();
        let (b, b_events) = joined
            .train_document_rtlr_v2_paged(text, &mut recurrent)
            .unwrap();
        assert_eq!(a, b);
        assert_eq!(a_events, b_events);
        assert_eq!(baseline.counters(), joined.counters());
        assert_eq!(
            baseline.atlas_counters().parameter_updates,
            joined.atlas_counters().parameter_updates
        );
        let (ea, ean) = baseline.evaluate_document(text).unwrap();
        let stats = recurrent.stats();
        let (eb, ebn) = joined
            .evaluate_document_rtlr_elastic_paged(text, &recurrent)
            .unwrap();
        assert_eq!(ea, eb);
        assert_eq!(ean, ebn);
        assert_eq!(stats, recurrent.stats());
        assert_eq!(stats.train_shadow_documents, 1);
        drop(baseline);
        drop(joined);
        fs::remove_dir_all(root_baseline).unwrap();
        fs::remove_dir_all(root_v2).unwrap();
    }

    #[test]
    fn rtlr_elastic_dynamic_states_use_real_expert_pages_read_only_dev() {
        use crate::rtlr_elastic::RtlrElasticConfig;
        let (mut model, root) = model();
        let mut recurrence = RtlrElastic::new(RtlrElasticConfig {
            max_active: 4,
            learning_rate: 0.005,
            grow_above_bpc: 0.05,
            shrink_below_bpc: 0.01,
            patience: 1,
            warmup_documents: 0,
            seed: 17,
        })
        .unwrap();
        let text = b"abcabcabcabcabcabcabcabcabcabcabcabcabcabc";
        for _ in 0..5 {
            let (loss, events) = model
                .train_document_rtlr_elastic_paged(text, &mut recurrence)
                .unwrap();
            assert!(loss.is_finite());
            assert_eq!(events, (text.len() - 2) as u64);
        }
        assert_eq!(recurrence.active(), 4);
        assert_eq!(recurrence.stats().grown, 3);
        let counters = model.counters();
        assert!(counters.unique_router_parameters > 0);
        assert!(counters.recurrent_parameter_updates > 0);
        assert!(model.atlas_counters().distinct_updated_parameters > 0);
        let (first, _) = model
            .evaluate_document_rtlr_elastic_paged(text, &recurrence)
            .unwrap();
        let (second, _) = model
            .evaluate_document_rtlr_elastic_paged(text, &recurrence)
            .unwrap();
        assert_eq!(first, second);
        assert_eq!(counters, model.counters());
        drop(model);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn msb_tree_rtrl3_scalar_paged_still_matches_the_scalar_trainer_exactly() {
        use crate::rtrl3_elastic::Rtrl3Config;
        let make = |tag: &str| {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let root = std::env::temp_dir().join(format!("sml-{tag}-{}-{now}", std::process::id()));
            let model = MorAnfRecurrent::create_with_factorization(
                &root,
                SparseConfig {
                    pages: 32,
                    max_cached_pages: 3,
                    learning_rate: 0.25,
                },
                ByteFactorization::MsbTree,
            )
            .unwrap();
            (model, root)
        };
        let (mut reference, path_ref) = make("tree-ref");
        let (mut joined, path_joined) = make("tree-joined");
        let mut recurrence = ElasticRtrl3::for_mor(Rtrl3Config {
            hidden: 1,
            mixing_rank: 0,
            eligibility_rank: 1,
            learning_rate: 0.005,
            recurrent_clip_norm: 1e30,
            seed: 11,
        })
        .unwrap();
        let text = b"ababaccccccabababababaadddabbccaaadadadadab";
        let (loss_old, events_old) = reference.train_document(text).unwrap();
        let (loss_new, events_new, clipped) = joined
            .train_document_rtrl3_paged(text, &mut recurrence)
            .unwrap();
        assert_eq!(loss_old, loss_new);
        assert_eq!(events_old, events_new);
        assert_eq!(clipped, 0);
        assert_eq!(reference.counters(), joined.counters());
        let (read_old, count_old) = reference.evaluate_document(text).unwrap();
        let (read_new, count_new) = joined
            .evaluate_document_rtrl3_paged(text, &recurrence)
            .unwrap();
        assert_eq!(read_old, read_new);
        assert_eq!(count_old, count_new);
        drop(reference);
        drop(joined);
        fs::remove_dir_all(path_ref).unwrap();
        fs::remove_dir_all(path_joined).unwrap();
    }

    #[test]
    fn rtrl3_scalar_paged_matches_rtrl2_shared_experts_and_router_exactly() {
        use crate::rtrl3_elastic::Rtrl3Config;
        let (mut reference, path_ref) = model();
        let (mut joined, path_joined) = model();
        let mut recurrence = ElasticRtrl3::for_mor(Rtrl3Config {
            hidden: 1,
            mixing_rank: 0,
            eligibility_rank: 1,
            learning_rate: 0.005,
            recurrent_clip_norm: 1e30,
            seed: 11,
        })
        .unwrap();
        let text = b"ababaccccccabababababaadddabbccaaadadadadab";
        let (loss_old, events_old) = reference.train_document(text).unwrap();
        let (loss_new, events_new, clipped) = joined
            .train_document_rtrl3_paged(text, &mut recurrence)
            .unwrap();
        assert_eq!(loss_old, loss_new);
        assert_eq!(events_old, events_new);
        assert_eq!(clipped, 0);
        assert_eq!(reference.counters(), joined.counters());
        assert_eq!(
            reference.atlas_counters().parameter_updates,
            joined.atlas_counters().parameter_updates
        );
        let (read_old, count_old) = reference.evaluate_document(text).unwrap();
        let before = joined.counters();
        let (read_new, count_new) = joined
            .evaluate_document_rtrl3_paged(text, &recurrence)
            .unwrap();
        assert_eq!(read_old, read_new);
        assert_eq!(count_old, count_new);
        assert_eq!(joined.counters(), before);
        drop(reference);
        drop(joined);
        fs::remove_dir_all(path_ref).unwrap();
        fs::remove_dir_all(path_joined).unwrap();
    }

    fn config_paged() -> SparseConfig {
        SparseConfig {
            pages: 32,
            max_cached_pages: 3,
            learning_rate: 0.25,
        }
    }

    fn path(tag: &str) -> std::path::PathBuf {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("sml-mor-{tag}-{}-{now}", std::process::id()))
    }

    fn copy_tree(from: &Path, to: &Path) {
        fs::create_dir_all(to).unwrap();
        for entry in fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            let target = to.join(entry.file_name());
            if entry.file_type().unwrap().is_dir() {
                copy_tree(&entry.path(), &target);
            } else {
                fs::copy(entry.path(), target).unwrap();
            }
        }
    }

    fn rtrl3_multistate() -> ElasticRtrl3 {
        use crate::rtrl3_elastic::Rtrl3Config;
        ElasticRtrl3::for_mor(Rtrl3Config {
            hidden: 8,
            mixing_rank: 2,
            eligibility_rank: 2,
            learning_rate: 0.005,
            recurrent_clip_norm: 1e30,
            seed: 11,
        })
        .unwrap()
    }

    fn resign_rtrl3(root: &Path, body: &str) {
        use crate::rtrl3_elastic::{RTRL3_CHECKPOINT_FILE, RTRL3_MANIFEST_FILE};
        let sha = |bytes: &[u8]| {
            let mut d = Sha256::default();
            d.update(bytes);
            hex(&d.finish())
        };
        let joint = fs::read(root.join("joint.sha256.tsv")).unwrap();
        fs::write(root.join(RTRL3_CHECKPOINT_FILE), body).unwrap();
        fs::write(
            root.join(RTRL3_MANIFEST_FILE),
            format!(
                "RTRL3_MOR_JOIN_V1\t{}\t{}\n",
                sha(&joint),
                sha(body.as_bytes())
            ),
        )
        .unwrap();
    }

    /// Issue #602: the full RTRL-3 state round-trips through the sealed MOR
    /// snapshot, read-only evaluation is bit-identical, and continued
    /// training resumes bit-exactly (RNG and UORO sketches included).
    #[test]
    fn rtrl3_checkpoint_roundtrip_is_bit_exact_for_eval_and_continued_training() {
        let train = b"abaabbacacababbccbcabcabcbbacabaaacabbbbcabaaabbbcc";
        let heldout = b"cabbacbacabcbbbacacbbaacbbcabcacabbacbacaaabbcabc";
        let (mut model, root) = model();
        let mut recurrent = rtrl3_multistate();
        model
            .train_document_rtrl3_paged(train, &mut recurrent)
            .unwrap();
        model.checkpoint_rtrl3(&root, &recurrent).unwrap();
        let (mut reopened, reopened_recurrent) =
            MorAnfRecurrent::reopen_rtrl3(&root, config_paged()).unwrap();
        assert_eq!(reopened_recurrent.progress(), recurrent.progress());
        assert_eq!(reopened.counters(), model.counters());

        let (before, events) = model
            .evaluate_document_rtrl3_paged(heldout, &recurrent)
            .unwrap();
        let (after, reopened_events) = reopened
            .evaluate_document_rtrl3_paged(heldout, &reopened_recurrent)
            .unwrap();
        assert_eq!(events, reopened_events);
        assert_eq!(before.to_bits(), after.to_bits());

        // Continued training of the recurrent cell alone (standalone readout)
        // must follow the identical stochastic trajectory.
        let mut a = recurrent.clone();
        let mut b = reopened_recurrent.clone();
        let ma = a.train_document(heldout).unwrap();
        let mb = b.train_document(heldout).unwrap();
        assert_eq!(ma.logloss_bits.to_bits(), mb.logloss_bits.to_bits());
        assert_eq!(
            a.evaluate_document(train).unwrap().0.to_bits(),
            b.evaluate_document(train).unwrap().0.to_bits()
        );

        // Continued MOR training: the same restored experts/router (an
        // independent copy of the sealed snapshot) driven by the restored
        // RTRL-3 state and by the original in-memory state stay identical.
        drop(reopened);
        let copy = path("rtrl3-copy");
        copy_tree(&root, &copy);
        let (mut left, _) = MorAnfRecurrent::reopen_rtrl3(&copy, config_paged()).unwrap();
        let (mut right, mut restored) =
            MorAnfRecurrent::reopen_rtrl3(&root, config_paged()).unwrap();
        let mut original = recurrent.clone();
        let (la, _, _) = left
            .train_document_rtrl3_paged(heldout, &mut original)
            .unwrap();
        let (lb, _, _) = right
            .train_document_rtrl3_paged(heldout, &mut restored)
            .unwrap();
        assert_eq!(la.to_bits(), lb.to_bits());
        assert_eq!(original.progress(), restored.progress());
        assert_eq!(
            left.evaluate_document_rtrl3_paged(train, &original)
                .unwrap()
                .0
                .to_bits(),
            right
                .evaluate_document_rtrl3_paged(train, &restored)
                .unwrap()
                .0
                .to_bits()
        );
        drop((left, right));
        fs::remove_dir_all(copy).unwrap();
        drop(model);
        fs::remove_dir_all(root).unwrap();
    }

    /// Issue #602: every malformed, replayed or mismatched RTRL-3 sidecar is
    /// refused, and a plain reopen never silently drops the RTRL-3 state.
    #[test]
    fn rtrl3_checkpoint_rejects_tampering_replay_and_silent_fallback() {
        use crate::rtrl3_elastic::{RTRL3_CHECKPOINT_FILE, RTRL3_MANIFEST_FILE};
        let text = b"abaabbacacababbccbcabcabcbbacabaaacabbbbcabaaabbbcc";
        let (mut mor, root) = model();
        let mut recurrent = rtrl3_multistate();
        mor.train_document_rtrl3_paged(text, &mut recurrent)
            .unwrap();
        mor.checkpoint_rtrl3(&root, &recurrent).unwrap();
        let reopen = || MorAnfRecurrent::reopen_rtrl3(&root, config_paged());
        assert!(reopen().is_ok());
        assert!(
            MorAnfRecurrent::reopen(&root, config_paged()).is_err(),
            "plain reopen must not fall back to the scalar head"
        );
        // Checkpoint files are never overwritten.
        assert!(recurrent.checkpoint_mor(&root).is_err());

        let body_path = root.join(RTRL3_CHECKPOINT_FILE);
        let manifest_path = root.join(RTRL3_MANIFEST_FILE);
        let body = fs::read_to_string(&body_path).unwrap();
        let manifest = fs::read(&manifest_path).unwrap();
        let restore = || {
            fs::write(&body_path, &body).unwrap();
            fs::write(&manifest_path, &manifest).unwrap();
        };

        // Altered byte, truncation and missing files are caught by the SHA.
        let mut flipped = body.clone().into_bytes();
        flipped[body.len() / 2] ^= 1;
        fs::write(&body_path, flipped).unwrap();
        assert!(reopen().is_err());
        fs::write(&body_path, &body[..body.len() - 10]).unwrap();
        assert!(reopen().is_err());
        fs::remove_file(&body_path).unwrap();
        assert!(reopen().is_err());
        restore();
        fs::remove_file(&manifest_path).unwrap();
        assert!(reopen().is_err());
        // Review finding on #1114: a stripped (or never published) RTRL-3
        // manifest/body must not let plain reopen fall back to the scalar
        // head, because the RTRL-3 kind is sealed inside the SHA-bound head.
        fs::remove_file(&body_path).unwrap();
        assert!(
            MorAnfRecurrent::reopen(&root, config_paged()).is_err(),
            "stripped RTRL-3 snapshot must not reopen as scalar"
        );
        restore();

        // Re-signed bodies are still parsed fail-closed.
        let cases = [
            body.replacen("RTRL3_MOR_FULL_V1", "RTRL3_MOR_FULL_V2", 1),
            body.replacen("\nC\t8\t", "\nC\t9\t", 1),
            body.replacen("\nEND\n", "\n", 1),
            body.replacen("\nEND\n", "\nL\t8\t0\t0\t0\nEND\n", 1),
            {
                let start = body.find("\nH\t").unwrap() + 3;
                let mut b = body.clone();
                b.replace_range(start..start + 16, &format!("{:016x}", f64::NAN.to_bits()));
                b
            },
            {
                let start = body.find("\nX\t").unwrap() + 3;
                let mut b = body.clone();
                b.replace_range(start..start + 4, "0000");
                b
            },
        ];
        for (i, case) in cases.iter().enumerate() {
            assert_ne!(case, &body, "case {i} did not change the body");
            resign_rtrl3(&root, case);
            assert!(reopen().is_err(), "re-signed case {i} was admitted");
            restore();
        }
        assert!(reopen().is_ok());

        // A sidecar replayed from another snapshot is bound to another ledger.
        let (mut other, other_root) = model();
        let mut other_recurrent = rtrl3_multistate();
        other
            .train_document_rtrl3_paged(b"cbacbacbbbacabcabcabacbabcbacbabca", &mut other_recurrent)
            .unwrap();
        other
            .checkpoint_rtrl3(&other_root, &other_recurrent)
            .unwrap();
        fs::copy(other_root.join(RTRL3_CHECKPOINT_FILE), &body_path).unwrap();
        fs::copy(other_root.join(RTRL3_MANIFEST_FILE), &manifest_path).unwrap();
        assert!(reopen().is_err());
        restore();

        // Interrupted checkpoint: the MOR snapshot is sealed as RTRL-3 but the
        // sidecar was never published. Neither opener admits it.
        let (mut interrupted, interrupted_root) = model();
        let mut interrupted_recurrent = rtrl3_multistate();
        interrupted
            .train_document_rtrl3_paged(text, &mut interrupted_recurrent)
            .unwrap();
        interrupted
            .checkpoint_kind(&interrupted_root, true)
            .unwrap();
        assert!(MorAnfRecurrent::reopen(&interrupted_root, config_paged()).is_err());
        assert!(MorAnfRecurrent::reopen_rtrl3(&interrupted_root, config_paged()).is_err());
        drop(interrupted);
        fs::remove_dir_all(interrupted_root).unwrap();

        // Divergent training counters are refused before anything is written.
        mor.train_document(text).unwrap();
        let fresh = path("rtrl3-diverged");
        fs::create_dir_all(&fresh).unwrap();
        assert!(mor.checkpoint_rtrl3(&fresh, &recurrent).is_err());
        drop((mor, other));
        fs::remove_dir_all(root).unwrap();
        fs::remove_dir_all(other_root).unwrap();
        fs::remove_dir_all(fresh).unwrap();
    }

    #[test]
    fn rtrl3_multistate_updates_real_physical_experts_and_gate() {
        use crate::rtrl3_elastic::Rtrl3Config;
        let (mut model, root) = model();
        let mut recurrent = ElasticRtrl3::for_mor(Rtrl3Config {
            hidden: 8,
            mixing_rank: 2,
            eligibility_rank: 2,
            learning_rate: 0.005,
            recurrent_clip_norm: 1e30,
            seed: 11,
        })
        .unwrap();
        let text = b"abaabbacacababbccbcabcabcbbacabaaacabbbbcabaaabbbcc";
        let (loss, events, clipped) = model
            .train_document_rtrl3_paged(text, &mut recurrent)
            .unwrap();
        assert!(loss.is_finite());
        assert_eq!(events, (text.len() - 2) as u64);
        assert_eq!(clipped, 0);
        let counts = model.counters();
        assert_eq!(counts.supervised_target_bits, events * 8);
        assert_eq!(counts.routed_expert_updates, events * 16);
        assert!(counts.unique_router_parameters > 0);
        assert!(model.atlas_counters().distinct_updated_parameters > 0);
        assert!(counts.recurrent_parameter_updates > 0);
        let (_, read_events) = model
            .evaluate_document_rtrl3_paged(text, &recurrent)
            .unwrap();
        assert_eq!(read_events, events);
        assert_eq!(counts, model.counters());
        drop(model);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rtrl2_unclipped_matches_original_continuous_rtrl_byte_for_byte() {
        let (mut old, old_dir) = model();
        let (mut evolved, new_dir) = model();
        let sample = b"independent sample for exact online continuous RTRL comparison";
        let (old_loss, old_events) = old.train_document(sample).unwrap();
        let (new_loss, new_events, stats) =
            evolved.train_document_rtrl_clipped(sample, 1e30).unwrap();
        assert!((old_loss - new_loss).abs() < 1e-12);
        assert_eq!(old_events, new_events);
        assert_eq!(stats.predicted_bytes, old_events);
        assert_eq!(stats.clipped_steps, 0);
        assert_eq!(old.counters(), evolved.counters());
        assert_eq!(old.encode_head(false), evolved.encode_head(false));
        let (old_eval, _) = old.evaluate_document(sample).unwrap();
        let (new_eval, _) = evolved.evaluate_document(sample).unwrap();
        assert!((old_eval - new_eval).abs() < 1e-12);
        drop(old);
        drop(evolved);
        fs::remove_dir_all(old_dir).unwrap();
        fs::remove_dir_all(new_dir).unwrap();
    }

    #[test]
    fn rtrl2_aggressive_clip_bounds_online_recurrent_gradient() {
        let (mut clipped, root) = model();
        let sample = b"abababaabbacababcccaccbbbaaaacabbbabababaaaaaabbb";
        let (loss, events, stats) = clipped.train_document_rtrl_clipped(sample, 1e-12).unwrap();
        assert!(loss.is_finite());
        assert_eq!(events, (sample.len() - 2) as u64);
        assert!(stats.clipped_steps > 0);
        assert!(stats.max_gradient_norm > 1e-12);
        assert!(stats.sum_gradient_norm.is_finite());
        assert_eq!(clipped.counters().supervised_target_bits, events * 8);
        assert_eq!(clipped.counters().routed_expert_updates, events * 16);
        assert!(clipped.atlas_counters().distinct_updated_parameters > 0);
        let before = clipped.counters();
        let (_, read_events) = clipped.evaluate_document(sample).unwrap();
        assert_eq!(read_events, events);
        assert_eq!(before, clipped.counters());
        drop(clipped);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rtrl2_rejects_invalid_norms_without_mutating_parameters() {
        let (mut model, root) = model();
        for norm in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert!(model.train_document_rtrl_clipped(b"abcd", norm).is_err());
        }
        assert!(model.train_document_rtrl_clipped(b"ab", 1.0).is_err());
        assert_eq!(model.counters(), MorAnfCounters::default());
        assert_eq!(model.atlas_counters().distinct_updated_parameters, 0);
        drop(model);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn matched_windowed_rtrl_has_identical_contexts_and_exact_event_counts() {
        let (mut grouped, root_a) = model();
        let (mut manual, root_b) = model();
        let text = b"twelve sample bytes of causal recurrent testing";
        let (group_loss, grouped_events) = grouped.train_document_rtrl_windowed(text, 7).unwrap();
        let mut manual_loss = 0.0;
        let mut manual_events = 0;
        for begin in (0..text.len() - 2).step_by(7) {
            let end = (begin + 7).min(text.len() - 2);
            let (loss, events) = manual.train_document(&text[begin..end + 2]).unwrap();
            manual_loss += loss;
            manual_events += events;
        }
        assert_eq!(grouped_events, (text.len() - 2) as u64);
        assert_eq!(manual_events, grouped_events);
        assert!((manual_loss - group_loss).abs() < 1e-10);
        assert_eq!(grouped.counters(), manual.counters());
        assert_eq!(
            grouped.atlas_counters().distinct_updated_parameters,
            manual.atlas_counters().distinct_updated_parameters
        );
        let before = grouped.counters();
        let atlas_before = grouped.atlas_counters().distinct_updated_parameters;
        let (evaluation, events) = grouped.evaluate_document_windowed(text, 7).unwrap();
        assert!(evaluation.is_finite());
        assert_eq!(events, grouped_events);
        assert_eq!(grouped.counters(), before);
        assert_eq!(
            grouped.atlas_counters().distinct_updated_parameters,
            atlas_before
        );
        assert!(grouped.train_document_rtrl_windowed(text, 0).is_err());
        assert!(grouped
            .evaluate_document_windowed(text, PAGED_BPTT_MAX_BYTES + 1)
            .is_err());
        drop(grouped);
        drop(manual);
        fs::remove_dir_all(root_a).unwrap();
        fs::remove_dir_all(root_b).unwrap();
    }

    #[test]
    fn matched_bptt_and_rtrl_expose_equal_targets_for_same_windows() {
        let (mut bptt, root_a) = model();
        let (mut rtrl, root_b) = model();
        let text = b"abababccababbcbcabababcabc";
        let (_, bptt_count) = bptt.train_document_bptt(text, 8).unwrap();
        let (_, rtrl_count) = rtrl.train_document_rtrl_windowed(text, 8).unwrap();
        assert_eq!(bptt_count, rtrl_count);
        assert_eq!(bptt_count, (text.len() - 2) as u64);
        assert_eq!(
            bptt.counters().supervised_target_bits,
            rtrl.counters().supervised_target_bits
        );
        assert_eq!(
            bptt.counters().routed_expert_updates,
            rtrl.counters().routed_expert_updates
        );
        drop(bptt);
        drop(rtrl);
        fs::remove_dir_all(root_a).unwrap();
        fs::remove_dir_all(root_b).unwrap();
    }

    #[test]
    fn hybrid_schedule_matches_explicit_online_bptt_sequence() {
        let (mut hybrid, first) = model();
        let (mut explicit, second) = model();
        let text = b"abaabbacacababbccbcabcabcbbacabaaacabbbbcabaaabbbcc";
        let bytes_per_window = 8;
        let (loss, events, counts) = hybrid
            .train_document_hybrid_windowed(text, bytes_per_window)
            .unwrap();
        let mut control_loss = 0.0;
        let mut control_events = 0u64;
        for (index, begin) in (0..text.len() - 2).step_by(bytes_per_window).enumerate() {
            let end = (begin + bytes_per_window).min(text.len() - 2);
            let slice = &text[begin..end + 2];
            let (local_loss, n) =
                if index % HYBRID_CYCLE_WINDOWS as usize == HYBRID_CYCLE_WINDOWS as usize - 1 {
                    explicit
                        .train_document_bptt(slice, bytes_per_window)
                        .unwrap()
                } else {
                    explicit.train_document(slice).unwrap()
                };
            control_loss += local_loss;
            control_events += n;
        }
        assert_eq!(events, control_events);
        assert_eq!(events, (text.len() - 2) as u64);
        assert!((loss - control_loss).abs() < 1e-9);
        assert_eq!(
            counts.rtrl_target_bits + counts.bptt_target_bits,
            events * 8
        );
        assert!(counts.rtrl_windows > 0 && counts.bptt_windows > 0);
        assert_eq!(hybrid.counters(), explicit.counters());
        assert_eq!(
            hybrid.atlas_counters().distinct_updated_parameters,
            explicit.atlas_counters().distinct_updated_parameters
        );
        assert!(hybrid.atlas_counters().distinct_updated_parameters > 0);
        let previous = hybrid.counters();
        let (_, holdout_events) = hybrid
            .evaluate_document_windowed(text, bytes_per_window)
            .unwrap();
        assert_eq!(holdout_events, events);
        assert_eq!(hybrid.counters(), previous);
        drop(hybrid);
        drop(explicit);
        fs::remove_dir_all(first).unwrap();
        fs::remove_dir_all(second).unwrap();
    }

    #[test]
    fn hybrid_rejects_invalid_windows_without_parameter_updates() {
        let (mut model, root) = model();
        assert!(model.train_document_hybrid_windowed(b"ab", 8).is_err());
        assert!(model.train_document_hybrid_windowed(b"abcd", 0).is_err());
        assert!(model
            .train_document_hybrid_windowed(b"abcd", PAGED_BPTT_MAX_BYTES + 1)
            .is_err());
        assert_eq!(model.counters(), MorAnfCounters::default());
        assert_eq!(model.atlas_counters().distinct_updated_parameters, 0);
        drop(model);
        fs::remove_dir_all(root).unwrap();
    }

    // Test the *frozen-parameter mathematical identity* independently of the
    // online atlas optimizer, which changes parameters between blocks.
    fn toy_target(index: usize) -> f64 {
        if index % 7 < 3 {
            0.36
        } else {
            -0.19
        }
    }

    fn toy_data() -> Vec<(u8, u8)> {
        (0..48)
            .map(|i| (((i * 17 + 31) % 256) as u8, ((i * 11 + 79) % 256) as u8))
            .collect()
    }

    fn toy_loss(weights: &[f64; 3], data: &[(u8, u8)]) -> f64 {
        let mut trace = Trace::default();
        let mut total = 0.0;
        for (index, &(a, b)) in data.iter().enumerate() {
            trace = trace.advance(a, b, weights);
            let difference = trace.h - toy_target(index);
            total += difference * difference / 2.0;
        }
        total
    }

    fn toy_reference_full_bptt(weights: &[f64; 3], data: &[(u8, u8)]) -> [f64; 3] {
        let mut trace = Trace::default();
        let mut frames = Vec::new();
        for (index, &(a, b)) in data.iter().enumerate() {
            let previous = trace.h;
            trace = trace.advance(a, b, weights);
            frames.push((previous, trace.h, a, b, toy_target(index)));
        }
        let mut gradient = [0.0; 3];
        let mut credit = 0.0;
        for &(previous, h, a, b, target) in frames.iter().rev() {
            let dz = (h - target + credit) * (1.0 - h * h);
            gradient[0] += dz * previous;
            gradient[1] += dz * signal(b);
            gradient[2] += dz * anf_monomial(a, b);
            credit = dz * weights[0];
        }
        gradient
    }

    fn toy_hyb2_gradient(
        weights: &[f64; 3],
        data: &[(u8, u8)],
        block: usize,
        use_boundary_credit: bool,
    ) -> [f64; 3] {
        let mut boundary = Trace::default();
        let mut gradient = [0.0; 3];
        for (chunk_index, chunk) in data.chunks(block).enumerate() {
            let entry = boundary;
            let mut frames = Vec::with_capacity(chunk.len());
            for (index, &(a, b)) in chunk.iter().enumerate() {
                let previous = boundary.h;
                boundary = boundary.advance(a, b, weights);
                frames.push((
                    previous,
                    boundary.h,
                    a,
                    b,
                    toy_target(chunk_index * block + index),
                ));
            }
            let mut credit = 0.0;
            for &(previous, h, a, b, target) in frames.iter().rev() {
                let dz = (h - target + credit) * (1.0 - h * h);
                gradient[0] += dz * previous;
                gradient[1] += dz * signal(b);
                gradient[2] += dz * anf_monomial(a, b);
                credit = dz * weights[0];
            }
            if use_boundary_credit {
                for (gradient_value, sensitivity) in gradient.iter_mut().zip(entry.dh) {
                    *gradient_value += credit * sensitivity;
                }
            }
        }
        gradient
    }

    #[test]
    fn hyb2_frozen_boundary_gradients_equal_full_bptt_rtrl_and_finite_differences() {
        let weights = [0.93, 0.03, 0.02];
        let data = toy_data();
        let full = toy_reference_full_bptt(&weights, &data);
        let hybrid = toy_hyb2_gradient(&weights, &data, 5, true);
        let truncated = toy_hyb2_gradient(&weights, &data, 5, false);
        let mut missing_boundary_norm = 0.0;
        for k in 0..3 {
            let numerical = {
                let mut high = weights;
                let mut low = weights;
                high[k] += 1e-6;
                low[k] -= 1e-6;
                (toy_loss(&high, &data) - toy_loss(&low, &data)) / 2e-6
            };
            assert!((hybrid[k] - full[k]).abs() < 1e-9);
            assert!((hybrid[k] - numerical).abs() < 1e-6);
            // Exact online RTRL sensitivity at frozen parameters is the
            // same total gradient for the readout loss.
            let mut trace = Trace::default();
            let mut forward = 0.0;
            for (index, &(a, b)) in data.iter().enumerate() {
                trace = trace.advance(a, b, &weights);
                forward += (trace.h - toy_target(index)) * trace.dh[k];
            }
            assert!((hybrid[k] - forward).abs() < 1e-9);
            missing_boundary_norm += (truncated[k] - full[k]).abs();
        }
        assert!(missing_boundary_norm > 0.01, "boundary credit must matter");
    }

    #[test]
    fn hyb2_physical_paged_training_updates_without_double_counting() {
        let (mut model, root) = model();
        let document: Vec<u8> = (0..74)
            .map(|i| if i % 4 == 0 { b'a' } else { b'b' })
            .collect();
        let (loss, events) = model.train_document_hyb2_boundary(&document, 5).unwrap();
        assert!(loss.is_finite() && loss > 0.0);
        assert_eq!(events, (document.len() - 2) as u64);
        assert_eq!(model.counters().supervised_target_bits, events * 8);
        assert_eq!(model.counters().routed_expert_updates, events * 16);
        assert_eq!(model.counters().recurrence_steps, events);
        assert!(model.counters().recurrent_parameter_updates > 0);
        assert!(model.atlas_counters().distinct_updated_parameters > 0);
        assert!(model.train_document_hyb2_boundary(b"ab", 5).is_err());
        assert!(model.train_document_hyb2_boundary(b"abc", 513).is_err());
        let before = model.counters();
        let (_, count) = model.evaluate_document(&document).unwrap();
        assert_eq!(count, events);
        assert_eq!(model.counters(), before);
        drop(model);
        fs::remove_dir_all(root).unwrap();
    }

    /// Deterministic warm-up so gate and recurrence carry non-zero credit.
    fn warm_up(m: &mut MorAnfRecurrent) {
        for _ in 0..8 {
            m.train_document_bptt(b"abcddcbaabcddcbaabcddcba", 32)
                .unwrap();
        }
    }

    /// Issue #593 (criterion 1): the summed-window BPTT gradient applied to
    /// the recurrence and to the router equals a central finite difference of
    /// the frozen-parameter window loss, and the mean policy is exactly that
    /// gradient divided by the 8 * bytes supervised bits.
    #[test]
    fn bptt_sum_and_mean_gradients_match_finite_differences() {
        let text = b"abcabbacbbcaacbabcacbbacabcbacab";
        let bits = ((text.len() - 2) * 8) as f64;
        let sum = BpttUpdatePolicy {
            reduction: BpttLossReduction::Sum,
            ..BpttUpdatePolicy::MEAN_UNCLIPPED
        };

        // Frozen-parameter loss in nats as a function of one coordinate.
        let (mut probe, probe_root) = model();
        warm_up(&mut probe);
        let gate0 = probe.head.gate;
        let theta0 = probe.head.recurrence;
        let loss_nats =
            |m: &mut MorAnfRecurrent| m.evaluate_document(text).unwrap().0 * std::f64::consts::LN_2;
        let eps = 1e-6;
        let mut fd_recurrent = [0.0; 3];
        for (k, fd) in fd_recurrent.iter_mut().enumerate() {
            probe.head.recurrence[k] = theta0[k] + eps;
            let up = loss_nats(&mut probe);
            probe.head.recurrence[k] = theta0[k] - eps;
            let down = loss_nats(&mut probe);
            probe.head.recurrence = theta0;
            *fd = (up - down) / (2.0 * eps);
        }
        let bucket = probe
            .candidates(text[0], text[1], probe.decisions(text[2])[0].0)
            .2;
        probe.head.gate[bucket][2] = gate0[bucket][2] + eps;
        let up = loss_nats(&mut probe);
        probe.head.gate[bucket][2] = gate0[bucket][2] - eps;
        let down = loss_nats(&mut probe);
        probe.head.gate = gate0;
        let fd_gate = (up - down) / (2.0 * eps);
        drop(probe);
        fs::remove_dir_all(probe_root).unwrap();

        let run = |policy: BpttUpdatePolicy| {
            let (mut m, root) = model();
            warm_up(&mut m);
            let (_, events, stats) = m
                .train_document_bptt_with_policy(text, PAGED_BPTT_MAX_BYTES, policy)
                .unwrap();
            assert_eq!(events, (text.len() - 2) as u64);
            assert_eq!(stats.windows, 1);
            let recurrent: Vec<f64> = (0..3)
                .map(|k| (theta0[k] - m.head.recurrence[k]) / RECURRENT_LR)
                .collect();
            let gate = (gate0[bucket][2] - m.head.gate[bucket][2]) / ROUTER_LR;
            let counters = m.counters();
            drop(m);
            fs::remove_dir_all(root).unwrap();
            (recurrent, gate, counters, stats)
        };
        let (summed, summed_gate, summed_counters, summed_stats) = run(sum);
        let (mean, mean_gate, mean_counters, mean_stats) = run(BpttUpdatePolicy::MEAN_UNCLIPPED);

        assert!(
            fd_recurrent.iter().all(|g| g.abs() > 1e-9),
            "every recurrent coordinate must carry credit: {fd_recurrent:?}"
        );
        let close = |a: f64, b: f64, tol: f64| (a - b).abs() <= tol * (1.0 + a.abs().max(b.abs()));
        for k in 0..3 {
            assert!(
                fd_recurrent[k] != 0.0,
                "recurrent coordinate {k} carries no credit"
            );
            assert!(
                close(summed[k], fd_recurrent[k], 1e-5),
                "sum k={k}: {} vs fd {}",
                summed[k],
                fd_recurrent[k]
            );
            assert!(close(mean[k] * bits, summed[k], 1e-9), "mean k={k}");
        }
        assert!(
            close(summed_gate, fd_gate, 1e-5),
            "{summed_gate} vs {fd_gate}"
        );
        assert!(close(mean_gate * bits, summed_gate, 1e-9));
        assert!(close(
            summed_stats.max_recurrent_norm,
            mean_stats.max_recurrent_norm * bits,
            1e-9
        ));
        // Same supervised exposure and recurrence accounting under both policies.
        assert_eq!(
            summed_counters.supervised_target_bits,
            mean_counters.supervised_target_bits
        );
        assert_eq!(
            summed_counters.routed_expert_updates,
            mean_counters.routed_expert_updates
        );
        assert_eq!(
            summed_counters.recurrence_steps,
            mean_counters.recurrence_steps
        );
    }

    /// Issue #593 (criterion 2): a predeclared clip bounds each group's update
    /// norm exactly, is reported, and invalid clips are refused without mutation.
    #[test]
    fn bptt_policy_clips_each_group_and_rejects_invalid_bounds() {
        let text = b"abcabbacbbcaacbabcacbbacabcbacab";
        let (mut m, root) = model();
        warm_up(&mut m);
        for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            let policy = BpttUpdatePolicy {
                recurrent_clip_norm: Some(bad),
                ..BpttUpdatePolicy::MEAN_UNCLIPPED
            };
            let before = m.counters();
            assert!(m.train_document_bptt_with_policy(text, 64, policy).is_err());
            assert_eq!(before, m.counters());
        }
        let theta0 = m.head.recurrence;
        let gate0 = m.head.gate;
        let clip = 1e-4;
        let policy = BpttUpdatePolicy {
            reduction: BpttLossReduction::Sum,
            router_clip_norm: Some(clip),
            recurrent_clip_norm: Some(clip),
            expert_clip_norm: Some(clip),
        };
        let (_, _, stats) = m
            .train_document_bptt_with_policy(text, PAGED_BPTT_MAX_BYTES, policy)
            .unwrap();
        assert_eq!(stats.windows, 1);
        assert_eq!(stats.recurrent_clipped_windows, 1);
        assert_eq!(stats.router_clipped_windows, 1);
        assert_eq!(stats.expert_clipped_windows, 1);
        assert!(stats.max_recurrent_norm > clip && stats.max_router_norm > clip);
        let recurrent_step =
            l2_norm((0..3).map(|k| (theta0[k] - m.head.recurrence[k]) / RECURRENT_LR));
        assert!(
            (recurrent_step - clip).abs() <= 1e-9 * clip,
            "{recurrent_step}"
        );
        let router_step = l2_norm(
            gate0
                .iter()
                .flatten()
                .zip(m.head.gate.iter().flatten())
                .map(|(before, after)| (before - after) / ROUTER_LR),
        );
        assert!((router_step - clip).abs() <= 1e-6 * clip, "{router_step}");
        drop(m);
        fs::remove_dir_all(root).unwrap();
    }

    /// Issue #593 wired into the hybrid schedule: `MEAN_UNCLIPPED` is the
    /// historical hybrid bit for bit, a predeclared clip is applied and
    /// reported on every BPTT window only, invalid bounds mutate nothing.
    #[test]
    fn hybrid_policy_is_historical_when_unclipped_and_reports_bptt_clips() {
        let text = b"abaabbacacababbccbcabcabcbbacabaaacabbbbcabaaabbbcc";
        let (mut legacy, first) = model();
        let (mut policy_model, second) = model();
        let (loss, events, counts) = legacy.train_document_hybrid_windowed(text, 8).unwrap();
        let (p_loss, p_events, p_counts, stats) = policy_model
            .train_document_hybrid_windowed_with_policy(text, 8, BpttUpdatePolicy::MEAN_UNCLIPPED)
            .unwrap();
        assert_eq!(loss.to_bits(), p_loss.to_bits());
        assert_eq!((events, counts), (p_events, p_counts));
        assert_eq!(legacy.counters(), policy_model.counters());
        assert_eq!(stats.windows, counts.bptt_windows);
        assert_eq!(stats.recurrent_clipped_windows, 0);

        let invalid = BpttUpdatePolicy {
            expert_clip_norm: Some(0.0),
            ..BpttUpdatePolicy::MEAN_UNCLIPPED
        };
        let before = policy_model.counters();
        assert!(policy_model
            .train_document_hybrid_windowed_with_policy(text, 8, invalid)
            .is_err());
        assert_eq!(before, policy_model.counters());

        let clip = 1e-4;
        let tight = BpttUpdatePolicy {
            reduction: BpttLossReduction::Sum,
            router_clip_norm: Some(clip),
            recurrent_clip_norm: Some(clip),
            expert_clip_norm: Some(clip),
        };
        let (_, _, tight_counts, tight_stats) = policy_model
            .train_document_hybrid_windowed_with_policy(text, 8, tight)
            .unwrap();
        assert!(tight_counts.bptt_windows > 0);
        assert_eq!(tight_stats.windows, tight_counts.bptt_windows);
        assert_eq!(tight_stats.recurrent_clipped_windows, tight_stats.windows);
        assert!(tight_stats.max_recurrent_norm > clip);
        drop((legacy, policy_model));
        fs::remove_dir_all(first).unwrap();
        fs::remove_dir_all(second).unwrap();
    }

    #[test]
    fn bptt_rejects_unbounded_windows_without_mutation() {
        let (mut model, root) = model();
        let before = model.counters();
        assert!(model.train_document_bptt(b"ab", 8).is_err());
        assert!(model.train_document_bptt(b"abc", 0).is_err());
        assert!(model
            .train_document_bptt(b"abcd", PAGED_BPTT_MAX_BYTES + 1)
            .is_err());
        assert_eq!(before, model.counters());
        assert_eq!(model.atlas_counters().distinct_updated_parameters, 0);
        drop(model);
        fs::remove_dir_all(root).unwrap();
    }

    // ---- issue #608: generations and independent-process resume ----

    const RESUME_DOCS: [&[u8]; 5] = [
        b"ababaccccccabababababaadddabbccaaadadadadab",
        b"the cat sat on the mat; the cat sat on the hat.",
        b"zzzzqzzzzqzzzzqababababqqqqqzzzzqzzzz",
        b"ababaccccccabababababaadddabbccaaadadadadab",
        b"0101101101011101001011101001010010111010",
    ];
    const RESUME_EXTRA: &[u8] = b"the mat sat on the cat; ababab zzzz q.";
    const RESUME_HOLDOUT: &[u8] = b"a cat, a hat, a mat: abab zzzq 0101.";

    fn rtlr_resume_policy() -> crate::generation_store::GenerationPolicy {
        crate::generation_store::GenerationPolicy {
            quota_bytes: 1 << 30,
            keep_generations: 3,
        }
    }

    fn rtlr_resume_fresh(work: &Path) -> (MorAnfRecurrent, RtlrElastic) {
        use crate::rtlr_elastic::{RtlrElasticConfig, RtlrV2Policy};
        let model = MorAnfRecurrent::create(work, config_paged()).unwrap();
        let recurrence = RtlrElastic::new_v2(
            RtlrElasticConfig {
                max_active: 4,
                learning_rate: 0.005,
                grow_above_bpc: 4.1,
                shrink_below_bpc: 3.8,
                patience: 1,
                warmup_documents: 1,
                seed: 17,
            },
            RtlrV2Policy {
                ewma_alpha: 0.25,
                plateau_tolerance_bpc: 0.05,
                marginal_cost_bpc_per_cell: 0.001,
            },
            &work.join("rtlr_v2_dormant"),
        )
        .unwrap();
        (model, recurrence)
    }

    fn encode_resume(c: &Commitment, loss: f64, events: u64) -> String {
        format!(
            "{}\t{}\t{}\t{:016x}\t{events}\n",
            c.sequence,
            c.manifest_sha256,
            c.payload_bytes,
            loss.to_bits()
        )
    }

    fn decode_resume(text: &str) -> (Commitment, u64, u64) {
        let cols: Vec<_> = text.trim_end().split('\t').collect();
        assert_eq!(cols.len(), 5, "bad child report {text:?}");
        (
            Commitment {
                sequence: cols[0].parse().unwrap(),
                manifest_sha256: cols[1].to_owned(),
                payload_bytes: cols[2].parse().unwrap(),
            },
            u64::from_str_radix(cols[3], 16).unwrap(),
            cols[4].parse().unwrap(),
        )
    }

    fn tree_bytes(root: &Path) -> std::collections::BTreeMap<String, Vec<u8>> {
        fn visit(base: &Path, dir: &Path, out: &mut std::collections::BTreeMap<String, Vec<u8>>) {
            for entry in fs::read_dir(dir).unwrap() {
                let entry = entry.unwrap();
                if entry.file_type().unwrap().is_dir() {
                    visit(base, &entry.path(), out);
                } else {
                    let rel = entry.path().strip_prefix(base).unwrap().to_owned();
                    out.insert(
                        rel.to_string_lossy().into_owned(),
                        fs::read(entry.path()).unwrap(),
                    );
                }
            }
        }
        let mut out = std::collections::BTreeMap::new();
        visit(root, root, &mut out);
        out
    }

    /// Child half of the cross-process test: does nothing unless spawned by
    /// `rtlr_v2_generation_resume_is_bitwise_across_processes`.
    #[test]
    fn rtlr_v2_generation_resume_child() {
        let Ok(store_root) = std::env::var("SML_GEN_RESUME_STORE") else {
            return;
        };
        let var = |name: &str| std::env::var(name).unwrap();
        let store = GenerationStore::open(Path::new(&store_root), rtlr_resume_policy()).unwrap();
        let (pin, _, _) = decode_resume(&fs::read_to_string(var("SML_GEN_RESUME_PIN")).unwrap());
        let work = std::path::PathBuf::from(var("SML_GEN_RESUME_WORK"));
        let doc: usize = var("SML_GEN_RESUME_DOC").parse().unwrap();
        let (mut model, mut recurrence, resumed) =
            MorAnfRecurrent::resume_rtlr_v2_generation(&store, Some(&pin), &work, config_paged())
                .unwrap();
        assert_eq!(resumed, pin);
        let (loss, events) = model
            .train_document_rtlr_v2_paged(RESUME_DOCS[doc], &mut recurrence)
            .unwrap();
        let next = model
            .commit_rtlr_v2_generation(&work, &recurrence, &store)
            .unwrap();
        fs::write(
            var("SML_GEN_RESUME_OUT"),
            encode_resume(&next, loss, events),
        )
        .unwrap();
    }

    #[test]
    fn rtlr_v2_generation_resume_is_bitwise_across_processes() {
        let base = path("gen-resume");
        fs::create_dir(&base).unwrap();
        // Reference: one process, one working directory, no checkpoint.
        let (mut um, mut ur) = rtlr_resume_fresh(&base.join("u"));
        let mut reference = Vec::new();
        for doc in RESUME_DOCS {
            let (loss, events) = um.train_document_rtlr_v2_paged(doc, &mut ur).unwrap();
            reference.push((loss.to_bits(), events));
        }
        // The documents must exercise the elastic topology and the bank.
        assert!(ur.stats().grown > 0, "{:?}", ur.stats());
        assert!(ur.stats().bank_parks > 0, "{:?}", ur.stats());
        let ustore = GenerationStore::open(&base.join("ustore"), rtlr_resume_policy()).unwrap();
        let uc = um
            .commit_rtlr_v2_generation(&base.join("u"), &ur, &ustore)
            .unwrap();

        // Resumed: document 0 here, then one fresh process per document, each
        // reopening the previous sealed generation in its own copied root.
        let store = GenerationStore::open(&base.join("store"), rtlr_resume_policy()).unwrap();
        let (mut m0, mut r0) = rtlr_resume_fresh(&base.join("w0"));
        let (loss, events) = m0
            .train_document_rtlr_v2_paged(RESUME_DOCS[0], &mut r0)
            .unwrap();
        assert_eq!((loss.to_bits(), events), reference[0]);
        let mut pin = m0
            .commit_rtlr_v2_generation(&base.join("w0"), &r0, &store)
            .unwrap();
        drop(m0);
        let exe = std::env::current_exe().unwrap();
        for (doc, expected) in reference.iter().enumerate().skip(1) {
            let pin_file = base.join(format!("pin-{doc}"));
            fs::write(&pin_file, encode_resume(&pin, 0.0, 0)).unwrap();
            let out = base.join(format!("out-{doc}"));
            let status = std::process::Command::new(&exe)
                .args([
                    "sparse_mor_anf_recurrent::paged_bptt_tests::rtlr_v2_generation_resume_child",
                    "--exact",
                    "--test-threads=1",
                    "-q",
                ])
                .env("SML_GEN_RESUME_STORE", base.join("store"))
                .env("SML_GEN_RESUME_PIN", &pin_file)
                .env("SML_GEN_RESUME_WORK", base.join(format!("w{doc}")))
                .env("SML_GEN_RESUME_DOC", doc.to_string())
                .env("SML_GEN_RESUME_OUT", &out)
                .status()
                .unwrap();
            assert!(status.success(), "resume child for document {doc} failed");
            let (next, loss_bits, events) = decode_resume(&fs::read_to_string(&out).unwrap());
            assert_eq!((loss_bits, events), *expected, "document {doc} diverged");
            assert_eq!(next.sequence, pin.sequence + 1);
            pin = next;
        }
        assert_eq!(store.current().unwrap(), Some(pin.clone()));

        // Every sealed byte of the two final generations is identical, except
        // the atlas snapshot's page-cache load counter: page_loads depends on
        // cache residency, which a reopen empties. page_evictions is not
        // persisted at all. Neither changes a weight or a prediction.
        let resumed_tree = base.join("check-resumed");
        let reference_tree = base.join("check-reference");
        store.checkout(&resumed_tree).unwrap();
        ustore.checkout(&reference_tree).unwrap();
        let resumed = tree_bytes(&resumed_tree);
        let uninterrupted = tree_bytes(&reference_tree);
        assert_eq!(
            resumed.keys().collect::<Vec<_>>(),
            uninterrupted.keys().collect::<Vec<_>>()
        );
        assert!(resumed
            .keys()
            .any(|k| k.starts_with("rtlr_v2_dormant/cell-")));
        for (name, bytes) in &uninterrupted {
            match name.as_str() {
                // These bind snapshot.tsv's SHA, so they follow it.
                "snapshot.tsv" | "joint.sha256.tsv" | "rtlr_v2_joint.sha256.tsv" => {}
                _ => assert_eq!(&resumed[name], bytes, "{name} differs after resume"),
            }
        }
        let fields = |raw: &[u8]| -> Vec<String> {
            std::str::from_utf8(raw)
                .unwrap()
                .trim_end()
                .split('\t')
                .map(str::to_owned)
                .collect()
        };
        let (a, b) = (
            fields(&resumed["snapshot.tsv"]),
            fields(&uninterrupted["snapshot.tsv"]),
        );
        for (i, (x, y)) in a.iter().zip(&b).enumerate() {
            if i == 7 {
                assert!(x.parse::<u64>().unwrap() >= y.parse::<u64>().unwrap());
            } else {
                assert_eq!(x, y, "snapshot field {i} differs after resume");
            }
        }

        // Continue both from distinct copied roots in this process: the next
        // update, the next topology decision and a frozen evaluation agree.
        copy_tree(&base.join("store"), &base.join("store-copy"));
        let copy = GenerationStore::open(&base.join("store-copy"), rtlr_resume_policy()).unwrap();
        let (mut rm, mut rr, _) = MorAnfRecurrent::resume_rtlr_v2_generation(
            &copy,
            Some(&pin),
            &base.join("final-resumed"),
            config_paged(),
        )
        .unwrap();
        let (mut fm, mut fr, _) = MorAnfRecurrent::resume_rtlr_v2_generation(
            &ustore,
            Some(&uc),
            &base.join("final-reference"),
            config_paged(),
        )
        .unwrap();
        let next_r = rm
            .train_document_rtlr_v2_paged(RESUME_EXTRA, &mut rr)
            .unwrap();
        let next_f = fm
            .train_document_rtlr_v2_paged(RESUME_EXTRA, &mut fr)
            .unwrap();
        let next_u = um
            .train_document_rtlr_v2_paged(RESUME_EXTRA, &mut ur)
            .unwrap();
        assert_eq!(next_r.0.to_bits(), next_u.0.to_bits());
        assert_eq!(next_f.0.to_bits(), next_u.0.to_bits());
        assert_eq!(rr.active(), ur.active());
        assert_eq!(rr.stats(), ur.stats());
        assert_eq!(rm.counters(), um.counters());
        let eval_r = rm
            .evaluate_document_rtlr_elastic_paged(RESUME_HOLDOUT, &rr)
            .unwrap();
        let eval_u = um
            .evaluate_document_rtlr_elastic_paged(RESUME_HOLDOUT, &ur)
            .unwrap();
        assert_eq!(eval_r.0.to_bits(), eval_u.0.to_bits());
        assert_eq!(eval_r.1, eval_u.1);
        // A pinned resume refuses a store whose pointer moved elsewhere.
        assert!(MorAnfRecurrent::resume_rtlr_v2_generation(
            &copy,
            Some(&uc),
            &base.join("wrong-pin"),
            config_paged(),
        )
        .is_err());
        drop((rm, fm, um));
        fs::remove_dir_all(base).unwrap();
    }

    /// Inference path: the session's next-byte distributions are normalized,
    /// reproduce every evaluator's loss byte by byte, and learn nothing.
    #[test]
    fn inference_session_matches_evaluators_and_is_read_only() {
        use crate::byte_factorization::ByteFactorization;
        let train = b"the cat sat on the mat; the cat sat on the hat. abab abab";
        let held = b"a cat sat on a hat; the mat sat. abab";
        let check =
            |model: &mut MorAnfRecurrent, recurrence: InferenceRecurrence, reference: f64| {
                let counters = model.counters();
                let mut session = model.start_session(recurrence);
                model.session_push(&mut session, held[0]).unwrap();
                assert!(model.next_byte_distribution(&session).is_err());
                model.session_push(&mut session, held[1]).unwrap();
                let mut bits = 0.0f64;
                for &byte in &held[2..] {
                    let dist = model.next_byte_distribution(&session).unwrap();
                    assert!((dist.iter().sum::<f64>() - 1.0).abs() < 1e-9);
                    bits -= dist[usize::from(byte)].log2();
                    model.session_push(&mut session, byte).unwrap();
                }
                assert_eq!(session.bytes(), held.len() as u64);
                assert!(
                    (bits - reference).abs() <= 1e-9 * reference,
                    "{bits} vs {reference}"
                );
                assert_eq!(model.counters(), counters);
            };
        for factorization in [
            ByteFactorization::IndependentBits,
            ByteFactorization::MsbTree,
        ] {
            let root = path("infer-scalar");
            let mut model =
                MorAnfRecurrent::create_with_factorization(&root, config_paged(), factorization)
                    .unwrap();
            model.train_document(train).unwrap();
            let (reference, _) = model.evaluate_document(held).unwrap();
            check(&mut model, InferenceRecurrence::Scalar, reference);
            drop(model);
            fs::remove_dir_all(root).unwrap();
        }
        let (mut model, root) = model();
        let mut recurrent = rtrl3_multistate();
        model
            .train_document_rtrl3_paged(train, &mut recurrent)
            .unwrap();
        let (reference, _) = model
            .evaluate_document_rtrl3_paged(held, &recurrent)
            .unwrap();
        let progress = recurrent.progress();
        check(
            &mut model,
            InferenceRecurrence::Rtrl3(recurrent.clone()),
            reference,
        );
        assert_eq!(recurrent.progress(), progress);
        drop(model);
        fs::remove_dir_all(root).unwrap();

        let work = path("infer-rtlr");
        let (mut model, mut recurrent) = rtlr_resume_fresh(&work);
        for doc in RESUME_DOCS {
            model
                .train_document_rtlr_v2_paged(doc, &mut recurrent)
                .unwrap();
        }
        let (reference, _) = model
            .evaluate_document_rtlr_elastic_paged(held, &recurrent)
            .unwrap();
        check(&mut model, InferenceRecurrence::Rtlr(recurrent), reference);
        drop(model);
        fs::remove_dir_all(work).unwrap();
    }

    /// Issues #602 + #608: RTRL-3 training resumed document by document from
    /// immutable generations, each in a fresh private working copy, follows
    /// the uninterrupted trajectory bit for bit (UORO sketches and RNG too).
    #[test]
    fn rtrl3_generation_resume_is_bitwise() {
        let base = path("rtrl3-gen-resume");
        fs::create_dir(&base).unwrap();
        let mut um = MorAnfRecurrent::create(&base.join("u"), config_paged()).unwrap();
        let mut ur = rtrl3_multistate();
        let mut reference = Vec::new();
        for doc in RESUME_DOCS {
            let (loss, events, _) = um.train_document_rtrl3_paged(doc, &mut ur).unwrap();
            reference.push((loss.to_bits(), events));
        }

        let store = GenerationStore::open(&base.join("store"), rtlr_resume_policy()).unwrap();
        let mut model = MorAnfRecurrent::create(&base.join("w0"), config_paged()).unwrap();
        let mut recurrence = rtrl3_multistate();
        let mut pin = None;
        for (doc, expected) in reference.iter().enumerate() {
            let work = base.join(format!("w{doc}"));
            if doc > 0 {
                let previous: &Commitment = pin.as_ref().unwrap();
                let (m, r, resumed) = MorAnfRecurrent::resume_rtrl3_generation(
                    &store,
                    Some(previous),
                    &work,
                    config_paged(),
                )
                .unwrap();
                assert_eq!(&resumed, previous);
                (model, recurrence) = (m, r);
            }
            let (loss, events, _) = model
                .train_document_rtrl3_paged(RESUME_DOCS[doc], &mut recurrence)
                .unwrap();
            assert_eq!(
                (loss.to_bits(), events),
                *expected,
                "document {doc} diverged"
            );
            let next = model
                .commit_rtrl3_generation(&work, &recurrence, &store)
                .unwrap();
            assert_eq!(next.sequence, doc as u64 + 1);
            // The seal files left the working copy: training could go on.
            assert!(fs::symlink_metadata(work.join(RTRL3_MANIFEST_FILE)).is_err());
            pin = Some(next);
        }
        let pin = pin.unwrap();
        assert_eq!(store.current().unwrap(), Some(pin.clone()));
        assert_eq!(model.counters(), um.counters());
        assert_eq!(recurrence.progress(), ur.progress());

        // A fresh resume of the final generation continues and evaluates
        // exactly like the never-interrupted in-memory model.
        let (mut rm, mut rr, _) = MorAnfRecurrent::resume_rtrl3_generation(
            &store,
            None,
            &base.join("final"),
            config_paged(),
        )
        .unwrap();
        let next_r = rm
            .train_document_rtrl3_paged(RESUME_EXTRA, &mut rr)
            .unwrap();
        let next_u = um
            .train_document_rtrl3_paged(RESUME_EXTRA, &mut ur)
            .unwrap();
        assert_eq!(next_r.0.to_bits(), next_u.0.to_bits());
        assert_eq!(next_r.1, next_u.1);
        let eval_r = rm
            .evaluate_document_rtrl3_paged(RESUME_HOLDOUT, &rr)
            .unwrap();
        let eval_u = um
            .evaluate_document_rtrl3_paged(RESUME_HOLDOUT, &ur)
            .unwrap();
        assert_eq!(eval_r.0.to_bits(), eval_u.0.to_bits());
        assert_eq!(eval_r.1, eval_u.1);

        // An RTRL-3 generation is never reopened as RTLR-V2, and a stale pin
        // is refused.
        assert!(MorAnfRecurrent::resume_rtlr_v2_generation(
            &store,
            None,
            &base.join("wrong-kind"),
            config_paged(),
        )
        .is_err());
        let stale = Commitment {
            sequence: 1,
            ..pin.clone()
        };
        assert!(MorAnfRecurrent::resume_rtrl3_generation(
            &store,
            Some(&stale),
            &base.join("stale-pin"),
            config_paged(),
        )
        .is_err());
        drop((model, rm, um));
        fs::remove_dir_all(base).unwrap();
    }
}

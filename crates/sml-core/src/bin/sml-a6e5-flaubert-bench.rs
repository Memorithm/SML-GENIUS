//! A6-E5 harness: Walsh-proposed conjunction beam, Dirichlet ANF-BACKOFF and
//! log-loss arbiter against the frozen controls, on the frozen Flaubert
//! corpus (docs/A6-E5-SPECTRAL-BEAM-PREREGISTRATION.md,
//! docs/A6-E5-NUMERIC-FROZEN-BEFORE-CODE.md,
//! docs/A6-E5-HARNESS-IMPLEMENTATION-AMENDMENT.md).
//!
//! ```text
//! sml-a6e5-flaubert-bench CORPUS                 # TRAIN + outer VAL, TEST sealed
//! sml-a6e5-flaubert-bench CORPUS --open-test SHA # the single confirmatory TEST
//! sml-a6e5-flaubert-bench --smoke ANY_FILE       # unfrozen smoke, never TEST
//! ```
//!
//! Every label-driven choice (features, hyperparameters, arbiter weights) is
//! made on TRAIN segments or on outer VAL, printed and hashed in
//! `A6_E5_FROZEN` before the first TEST byte is read. Without `--open-test`
//! the TEST split is never scored, and with it TEST opens only if the
//! recomputed frozen SHA-256 equals SHA, the value published by a previous
//! VAL-only run. No SML-25B, generalization or hardware
//! claim follows from any outcome.

use std::{error::Error, time::Instant};

use sml_core::{
    anf_byte_backoff::{ByteBackoffConfig, SparseByteBackoff, BYTE_CLASSES},
    anf_char::{CharSplits, ChunkLayout, LANES},
    anf_e5_logloss_arbiter::{
        context_signals, ArbiterConfig, CalibrationMonitor, LoglossArbiter, OffFoldRow,
    },
    anf_e5_materialization::{
        choose_execution, materialize_if_profitable, ExecChoice, MeasuredExecutionProfile,
    },
    anf_e5_spectral_beam::{
        discover_beam, BeamConfig, ConjoinedParities, GateRow, InnerValidationRow, WalshCandidate,
        WalshResidualProbe,
    },
    anf_joint_feature_selection::{fit_joint, JointConfig, JointRow},
    anf_wide_sparse::{WideAnfGate, WideAnfLimits},
    char_baselines::NGramModel,
    elastic_ngram_paged_sha::{hex, sha256},
    toy_tasks::SplitMix64,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

// Frozen corpus fingerprint (docs/A6-E5-FLAUBERT-CORPUS-FROZEN.md).
const BODY_BYTES: usize = 717_674;
const BODY_SHA256: &str = "7aa8b5f8871e46d88d3715dcbfd4e8e46cc8ba89218b134454b0778df4942eb8";
const TRAIN_EVENTS: usize = 573_824;
const VAL_EVENTS: usize = 71_488;
const TEST_EVENTS: usize = 71_488;

// Frozen numeric protocol (docs/A6-E5-NUMERIC-FROZEN-BEFORE-CODE.md).
const BUDGET: usize = 8;
const FIXED_LAMBDA: f64 = 0.1;
/// Fixed-mixture reference grid; 0 reproduces NG4 exactly.
const LAMBDAS: [f64; 2] = [0.0, FIXED_LAMBDA];
const WIDTHS: [usize; 2] = [16, 32];
const GAMMAS: [f64; 2] = [1.0, 2.0];
const ALPHAS: [f64; 2] = [0.5, 4.0];
const TAUS: [f64; 2] = [16.0, 64.0];
const PROBE_ROWS: usize = 8192;
const SEED_POOL: usize = 24;
const BOOTSTRAP_REPLICATES: usize = 1000;
const BOOTSTRAP_SEED: u64 = 20_261_012;
const REPRESENTATION_MARGIN: f64 = 0.01;
const MODEL_MARGIN: f64 = 0.02;
const RESOURCE_BYTES: usize = 8 << 20;
const DECODE_COST_RATIO: f64 = 2.0;
// Amendment constants (docs/A6-E5-HARNESS-IMPLEMENTATION-AMENDMENT.md).
const SUPPORT_CAP: u32 = 65_536;
const COST_CAP_TERMS: f64 = (BUDGET * 3) as f64;
const TIMING_ROUNDS: usize = 3;

// Public A6-E3 grammar: byte lags (a, b) and (a, b, c) at the same bit offset.
const PAIRS: [(usize, usize); 4] = [(0, 1), (1, 2), (2, 3), (0, 3)];
const TRIPLES: [(usize, usize, usize); 4] = [(0, 1, 2), (1, 2, 3), (0, 2, 3), (0, 1, 3)];
const PUBLIC_GATES: usize = 128;
const E3_BETA: f64 = 128.0;
const TIE: f64 = 1.0e-9;

#[derive(Clone, Copy, Debug)]
struct Row {
    context: u32,
    truth: u8,
    lane: u8,
}

fn raw_context(chunk: &[u8], t: usize) -> u32 {
    u32::from(chunk[t - 1])
        | (u32::from(chunk[t - 2]) << 8)
        | (u32::from(chunk[t - 3]) << 16)
        | (u32::from(chunk[t - 4]) << 24)
}

/// 64 lanes, context reset at every lane and segment boundary, events t>=4.
fn segment_rows(segment: &[u8]) -> Result<Vec<Row>> {
    let layout = ChunkLayout::new(segment.len())?;
    if layout.chunk < 5 {
        return Err("segment too short for four context bytes".into());
    }
    let mut rows = Vec::with_capacity(LANES * (layout.chunk - 4));
    for lane in 0..LANES {
        let chunk = &segment[lane * layout.chunk..(lane + 1) * layout.chunk];
        for t in 4..chunk.len() {
            rows.push(Row {
                context: raw_context(chunk, t),
                truth: chunk[t],
                lane: lane as u8,
            });
        }
    }
    Ok(rows)
}

/// NG4 distribution of every event, in `segment_rows` order.
fn for_each_ng(
    segment: &[u8],
    ng: &NGramModel,
    mut visit: impl FnMut(usize, &[f64; 256]) -> Result<()>,
) -> Result<()> {
    let layout = ChunkLayout::new(segment.len())?;
    let mut dist = [0.0f64; 256];
    let mut index = 0usize;
    for lane in 0..LANES {
        let chunk = &segment[lane * layout.chunk..(lane + 1) * layout.chunk];
        for t in 4..chunk.len() {
            ng.distribution(&chunk[..t], &mut dist);
            visit(index, &dist)?;
            index += 1;
        }
    }
    Ok(())
}

fn public_gate(context: u32, id: usize) -> bool {
    let bit = |slot: usize| (context >> slot) & 1 != 0;
    match id {
        0..=31 => bit(id),
        32..=63 => {
            let o = id - 32;
            let (a, b) = PAIRS[o / 8];
            bit(8 * a + o % 8) ^ bit(8 * b + o % 8)
        }
        64..=95 => {
            let o = id - 64;
            let (a, b) = PAIRS[o / 8];
            bit(8 * a + o % 8) & bit(8 * b + o % 8)
        }
        _ => {
            let o = id - 96;
            let (a, b, c) = TRIPLES[o / 8];
            bit(8 * a + o % 8) ^ bit(8 * b + o % 8) ^ bit(8 * c + o % 8)
        }
    }
}

/// The 96 predeclared Walsh masks: 32 single bits, 32 XOR pairs, 32 XOR
/// triples of the public A6-E3 grammar.
fn walsh_masks() -> Vec<u32> {
    let mut masks: Vec<u32> = (0..32).map(|bit| 1u32 << bit).collect();
    for &(a, b) in &PAIRS {
        masks.extend((0..8).map(|o| (1u32 << (8 * a + o)) | (1u32 << (8 * b + o))));
    }
    for &(a, b, c) in &TRIPLES {
        masks.extend(
            (0..8).map(|o| (1u32 << (8 * a + o)) | (1u32 << (8 * b + o)) | (1u32 << (8 * c + o))),
        );
    }
    masks
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Feature {
    /// A6-E3 public gate id (0..128).
    Public(usize),
    /// AND of XOR parities proposed by the Walsh beam.
    Parities(ConjoinedParities),
}

impl Feature {
    fn value(&self, context: u32) -> bool {
        match self {
            Self::Public(id) => public_gate(context, *id),
            Self::Parities(gate) => gate.evaluate(context),
        }
    }

    /// Anything but a single raw bit.
    fn composite(&self) -> bool {
        match self {
            Self::Public(id) => *id >= 32,
            Self::Parities(gate) => gate.masks().len() > 1 || gate.masks()[0].count_ones() > 1,
        }
    }

    fn parity_terms(&self) -> usize {
        match self {
            Self::Public(id) if *id < 32 => 1,
            Self::Public(id) if *id >= 96 => 1,
            Self::Public(id) if *id >= 64 => 2,
            Self::Public(_) => 1,
            Self::Parities(gate) => gate.masks().len(),
        }
    }

    fn label(&self) -> String {
        match self {
            Self::Public(id) => format!("g{id}"),
            Self::Parities(gate) => gate
                .masks()
                .iter()
                .map(|m| format!("{m:08x}"))
                .collect::<Vec<_>>()
                .join("&"),
        }
    }
}

fn signature(features: &[Feature], context: u32) -> u64 {
    features
        .iter()
        .enumerate()
        .fold(0u64, |s, (i, f)| s | (u64::from(f.value(context)) << i))
}

fn labels(features: &[Feature]) -> String {
    features
        .iter()
        .map(Feature::label)
        .collect::<Vec<_>>()
        .join(";")
}

/// Full-signature count table over at most 2^8 signatures x 256 classes.
#[derive(Clone, Debug)]
struct CountTable {
    counts: Vec<u32>,
    totals: Vec<u32>,
}

impl CountTable {
    fn fit(rows: &[Row], features: &[Feature]) -> Self {
        let slots = 1usize << features.len();
        let mut counts = vec![0u32; slots * BYTE_CLASSES];
        let mut totals = vec![0u32; slots];
        for row in rows {
            let s = signature(features, row.context) as usize;
            counts[s * BYTE_CLASSES + usize::from(row.truth)] += 1;
            totals[s] += 1;
        }
        Self { counts, totals }
    }

    fn local(&self, s: usize, y: usize, alpha: f64) -> f64 {
        (f64::from(self.counts[s * BYTE_CLASSES + y]) + alpha)
            / (f64::from(self.totals[s]) + alpha * BYTE_CLASSES as f64)
    }

    fn payload_bytes(&self) -> usize {
        (self.counts.len() + self.totals.len()) * std::mem::size_of::<u32>()
    }
}

// ---------------------------------------------------------------- controls

fn public_masks(rows: &[Row]) -> Vec<u128> {
    rows.iter()
        .map(|row| {
            (0..PUBLIC_GATES).fold(0u128, |m, id| {
                m | (u128::from(public_gate(row.context, id)) << id)
            })
        })
        .collect()
}

fn unigram_prior(rows: &[Row]) -> [f64; BYTE_CLASSES] {
    let mut counts = [0u32; BYTE_CLASSES];
    for row in rows {
        counts[usize::from(row.truth)] += 1;
    }
    let divisor = rows.len() as f64 + 128.0;
    std::array::from_fn(|i| (f64::from(counts[i]) + 0.5) / divisor)
}

/// The A6-E3 exact leave-one-out criterion, unchanged.
fn candidate_loo(
    rows: &[Row],
    masks: &[u128],
    prefix: &[u8],
    candidate: usize,
    k: usize,
    prior: &[f64; BYTE_CLASSES],
) -> f64 {
    let groups = 1usize << k;
    let mut counts = vec![0u32; groups * BYTE_CLASSES];
    let mut totals = vec![0u32; groups];
    for (i, row) in rows.iter().enumerate() {
        let last = usize::from(masks[i] & (1u128 << candidate) != 0);
        let key = usize::from(prefix[i]) | (last << (k - 1));
        counts[key * BYTE_CLASSES + usize::from(row.truth)] += 1;
        totals[key] += 1;
    }
    let mut nll = 0.0f64;
    for (key, &total) in totals.iter().enumerate() {
        if total == 0 {
            continue;
        }
        let log_denom = (f64::from(total - 1) + E3_BETA).log2();
        for (y, &prior_y) in prior.iter().enumerate() {
            let count = counts[key * BYTE_CLASSES + y];
            if count != 0 {
                nll += f64::from(count)
                    * (log_denom - (f64::from(count - 1) + E3_BETA * prior_y).log2());
            }
        }
    }
    nll / rows.len() as f64
}

/// NG4+RAW32 greedy (cap 32) and NG4+ANF greedy (cap 128), as in A6-E3.
fn greedy_select(rows: &[Row], masks: &[u128], cap: usize) -> Vec<Feature> {
    let prior = unigram_prior(rows);
    let mut chosen: Vec<usize> = Vec::with_capacity(BUDGET);
    let mut prefix = vec![0u8; rows.len()];
    for stage in 0..BUDGET {
        let mut winner = usize::MAX;
        let mut best = f64::INFINITY;
        for id in 0..cap {
            if chosen.contains(&id) {
                continue;
            }
            let loss = candidate_loo(rows, masks, &prefix, id, stage + 1, &prior);
            if loss < best - TIE || ((loss - best).abs() <= TIE && id < winner) {
                winner = id;
                best = loss;
            }
        }
        chosen.push(winner);
        for (p, &m) in prefix.iter_mut().zip(masks) {
            *p |= u8::from(m & (1u128 << winner) != 0) << stage;
        }
    }
    chosen.into_iter().map(Feature::Public).collect()
}

// ------------------------------------------------------------- Walsh beam

#[derive(Clone, Debug)]
struct BeamOutcome {
    features: Vec<Feature>,
    screened: usize,
    stage_nats: Vec<f64>,
}

/// Sequential beam: each stage proposes one AND-of-parities gate whose
/// MDL-adjusted inner-VAL gain over the CURRENT model is strictly positive.
/// The current model is (1-0.1) NG4_fit + 0.1 local(selected signature).
#[allow(clippy::too_many_arguments)]
fn beam_select(
    fit: &[Row],
    inner: &[Row],
    inner_ng_truth: &[f64],
    ranked: &[WalshCandidate],
    width: usize,
    gamma: f64,
    alpha: f64,
    max_depth: usize,
) -> Result<BeamOutcome> {
    let gate_fit: Vec<GateRow> = fit
        .iter()
        .map(|r| GateRow {
            context: r.context,
            truth: r.truth,
        })
        .collect();
    let cfg = BeamConfig {
        classes: BYTE_CLASSES,
        beam_width: width,
        seed_pool: SEED_POOL.min(ranked.len()),
        max_depth,
        alpha,
        mixture_lambda: FIXED_LAMBDA,
        gamma,
        ..BeamConfig::default()
    };
    let mut features: Vec<Feature> = Vec::new();
    let mut screened = 0usize;
    let mut stage_nats = Vec::new();
    while features.len() < BUDGET {
        let table = CountTable::fit(fit, &features);
        let validation: Vec<InnerValidationRow> = inner
            .iter()
            .zip(inner_ng_truth)
            .map(|(r, &ng)| {
                let baseline = if features.is_empty() {
                    ng
                } else {
                    let s = signature(&features, r.context) as usize;
                    (1.0 - FIXED_LAMBDA) * ng
                        + FIXED_LAMBDA * table.local(s, usize::from(r.truth), alpha)
                };
                InnerValidationRow {
                    context: r.context,
                    truth: r.truth,
                    baseline_truth: baseline,
                }
            })
            .collect();
        let result = discover_beam(&gate_fit, &validation, ranked, cfg)?;
        screened += result.screened;
        let Some(gate) = result.selected else { break };
        let feature = Feature::Parities(gate);
        if features.contains(&feature) {
            break;
        }
        stage_nats.push(result.selected_score.map_or(0.0, |s| s.adjusted_nats));
        features.push(feature);
    }
    Ok(BeamOutcome {
        features,
        screened,
        stage_nats,
    })
}

// ------------------------------------------------------------------ models

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Family {
    Ng4,
    Raw32Greedy,
    AnfGreedy,
    AnfJoint,
    Raw32Beam,
    SpectralBeam,
    SpectralBackoff,
    Pipeline,
    Raw32BeamArbiter,
    PipelineNoComposite,
}

impl Family {
    const SELECTED: [Self; 9] = [
        Self::Ng4,
        Self::Raw32Greedy,
        Self::AnfGreedy,
        Self::AnfJoint,
        Self::Raw32Beam,
        Self::SpectralBeam,
        Self::SpectralBackoff,
        Self::Pipeline,
        Self::Raw32BeamArbiter,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Ng4 => "NG4",
            Self::Raw32Greedy => "NG4+RAW32_GREEDY",
            Self::AnfGreedy => "NG4+ANF_GREEDY",
            Self::AnfJoint => "NG4+ANF_JOINT517",
            Self::Raw32Beam => "NG4+RAW32_BEAM",
            Self::SpectralBeam => "NG4+SPECTRAL_BEAM",
            Self::SpectralBackoff => "NG4+SPECTRAL_BEAM+BACKOFF",
            Self::Pipeline => "NG4+SPECTRAL_BEAM+BACKOFF+ARBITER",
            Self::Raw32BeamArbiter => "NG4+RAW32_BEAM+BACKOFF+ARBITER",
            Self::PipelineNoComposite => "ABLATION_PIPELINE_COMPOSITES_REMOVED",
        }
    }
}

#[derive(Clone, Debug)]
enum Readout {
    Ng,
    FixedLocal,
    FixedBackoff(SparseByteBackoff),
    Arbiter(SparseByteBackoff, LoglossArbiter),
}

#[derive(Clone, Debug)]
struct Model {
    family: Family,
    config: String,
    features: Vec<Feature>,
    table: CountTable,
    alpha: f64,
    tau: f64,
    lambda: f64,
    readout: Readout,
}

impl Model {
    fn cost(&self) -> f64 {
        let terms: usize = self.features.iter().map(Feature::parity_terms).sum();
        terms as f64
    }

    fn support(&self, s: usize) -> u32 {
        self.table.totals[s]
    }

    fn distribution(&self, context: u32, ng: &[f64; 256]) -> Result<[f64; 256]> {
        let s = signature(&self.features, context) as usize;
        let mut out = *ng;
        match &self.readout {
            Readout::Ng => {}
            Readout::FixedLocal => {
                for (y, p) in out.iter_mut().enumerate() {
                    *p =
                        (1.0 - self.lambda) * *p + self.lambda * self.table.local(s, y, self.alpha);
                }
            }
            Readout::FixedBackoff(backoff) => {
                let b = backoff
                    .distribution_dirichlet_with_parent(s as u64, ng, self.alpha, self.tau)?;
                for (p, q) in out.iter_mut().zip(b) {
                    *p = (1.0 - self.lambda) * *p + self.lambda * q;
                }
            }
            Readout::Arbiter(backoff, arbiter) => {
                let b = backoff
                    .distribution_dirichlet_with_parent(s as u64, ng, self.alpha, self.tau)?;
                let signals = context_signals(
                    ng,
                    &b,
                    self.support(s),
                    SUPPORT_CAP,
                    self.cost(),
                    COST_CAP_TERMS,
                )?;
                let mixed = arbiter.distribution(ng, &b, &signals, self.support(s))?;
                out.copy_from_slice(&mixed);
            }
        }
        Ok(out)
    }

    fn payload_bytes(&self) -> usize {
        let readout = match &self.readout {
            Readout::Ng | Readout::FixedLocal => 0,
            Readout::FixedBackoff(b) => b.logical_context_payload_bytes(),
            Readout::Arbiter(b, _) => b.logical_context_payload_bytes() + 40,
        };
        self.table.payload_bytes() + readout
    }

    fn description(&self) -> String {
        let weights = match &self.readout {
            Readout::Arbiter(_, a) => a
                .weights()
                .iter()
                .map(|w| format!("{:016x}", w.to_bits()))
                .collect::<Vec<_>>()
                .join(":"),
            _ => "-".into(),
        };
        format!(
            "family={},config={},lambda={},features=[{}],arbiter_weights={}",
            self.family.name(),
            self.config,
            self.lambda,
            labels(&self.features),
            weights
        )
    }
}

/// Experts fit on E = TRAIN_fit+TRAIN_probe; arbiter rows are the later
/// TRAIN_inner_VAL segment A (fitted_until < scored_at for both experts).
struct ArbiterData<'a> {
    rows: &'a [Row],
    segment: &'a [u8],
    ng_e: &'a NGramModel,
    e_events: u64,
}

fn backoff_for(e_rows: &[Row], features: &[Feature]) -> Result<SparseByteBackoff> {
    let train: Vec<(u64, u8)> = e_rows
        .iter()
        .map(|r| (signature(features, r.context), r.truth))
        .collect();
    Ok(SparseByteBackoff::fit(
        &train,
        ByteBackoffConfig {
            width: features.len(),
            max_contexts: 8192,
        },
    )?)
}

fn fit_arbiter(
    model: &Model,
    backoff: &SparseByteBackoff,
    data: &ArbiterData,
) -> Result<LoglossArbiter> {
    let mut rows = Vec::with_capacity(data.rows.len());
    for_each_ng(data.segment, data.ng_e, |i, ng| {
        let r = data.rows[i];
        let s = signature(&model.features, r.context) as usize;
        let b = backoff.distribution_dirichlet_with_parent(s as u64, ng, model.alpha, model.tau)?;
        let support = model.support(s);
        let signals = context_signals(ng, &b, support, SUPPORT_CAP, model.cost(), COST_CAP_TERMS)?;
        rows.push(OffFoldRow {
            signals,
            support_count: support,
            ng_truth_probability: ng[usize::from(r.truth)],
            anf_truth_probability: b[usize::from(r.truth)],
            fitted_until: data.e_events,
            scored_at: data.e_events + 1 + i as u64,
        });
        Ok(())
    })?;
    Ok(LoglossArbiter::fit(&rows, ArbiterConfig::default())?)
}

// ----------------------------------------------------------------- scoring

#[derive(Clone, Debug)]
struct LaneScore {
    bits: [f64; LANES],
    events: [usize; LANES],
    unseen: usize,
}

impl LaneScore {
    fn new() -> Self {
        Self {
            bits: [0.0; LANES],
            events: [0; LANES],
            unseen: 0,
        }
    }

    fn total_events(&self) -> usize {
        self.events.iter().sum()
    }

    fn bpb(&self) -> f64 {
        self.bits.iter().sum::<f64>() / self.total_events() as f64
    }
}

fn check(dist: &[f64; 256]) -> Result<()> {
    if dist.iter().any(|&p| !p.is_finite() || p <= 0.0 || p > 1.0)
        || (dist.iter().sum::<f64>() - 1.0).abs() > 1.0e-10
    {
        return Err("distribution not strictly positive and normalized".into());
    }
    Ok(())
}

fn score_models(
    segment: &[u8],
    ng: &NGramModel,
    models: &[&Model],
    mut calibration: Option<(&mut CalibrationMonitor, &mut CalibrationMonitor, usize)>,
) -> Result<Vec<LaneScore>> {
    let rows = segment_rows(segment)?;
    let mut scores = vec![LaneScore::new(); models.len()];
    for_each_ng(segment, ng, |i, dist| {
        let r = rows[i];
        let y = usize::from(r.truth);
        for (m, model) in models.iter().enumerate() {
            let p = model.distribution(r.context, dist)?;
            check(&p)?;
            let lane = usize::from(r.lane);
            scores[m].bits[lane] -= p[y].log2();
            scores[m].events[lane] += 1;
            if !model.features.is_empty() {
                let s = signature(&model.features, r.context) as usize;
                scores[m].unseen += usize::from(model.support(s) == 0);
            }
            if let Some((ng_mon, mon, index)) = calibration.as_mut() {
                if m == *index {
                    mon.observe(&p, r.truth)?;
                    ng_mon.observe(dist, r.truth)?;
                }
            }
        }
        Ok(())
    })?;
    Ok(scores)
}

/// Block bootstrap over the 64 correlated lanes, token-weighted mean of
/// (a - b) in bits/byte. Returns (point, lo2.5, hi97.5).
fn lane_bootstrap(a: &LaneScore, b: &LaneScore) -> (f64, f64, f64) {
    let diff: Vec<f64> = (0..LANES).map(|l| a.bits[l] - b.bits[l]).collect();
    let point = diff.iter().sum::<f64>() / a.total_events() as f64;
    let mut rng = SplitMix64::new(BOOTSTRAP_SEED);
    let mut means = Vec::with_capacity(BOOTSTRAP_REPLICATES);
    for _ in 0..BOOTSTRAP_REPLICATES {
        let (mut d, mut n) = (0.0f64, 0usize);
        for _ in 0..LANES {
            let lane = (rng.next_u64() % LANES as u64) as usize;
            d += diff[lane];
            n += a.events[lane];
        }
        means.push(d / n as f64);
    }
    means.sort_by(f64::total_cmp);
    (
        point,
        means[BOOTSTRAP_REPLICATES * 25 / 1000],
        means[BOOTSTRAP_REPLICATES * 975 / 1000 - 1],
    )
}

fn decode_ns_per_event(segment: &[u8], ng: &NGramModel, model: &Model) -> Result<f64> {
    let rows = segment_rows(segment)?;
    let mut samples = Vec::with_capacity(TIMING_ROUNDS);
    for _ in 0..TIMING_ROUNDS {
        let started = Instant::now();
        let mut sink = 0.0f64;
        for_each_ng(segment, ng, |i, dist| {
            sink += model.distribution(rows[i].context, dist)?[0];
            Ok(())
        })?;
        std::hint::black_box(sink);
        samples.push(started.elapsed().as_nanos() as f64 / rows.len() as f64);
    }
    samples.sort_by(f64::total_cmp);
    Ok(samples[TIMING_ROUNDS / 2])
}

/// Measured direct-vs-table plan for each selected composite gate.
fn materialization_report(features: &[Feature], contexts: &[u32]) -> Result<()> {
    for feature in features {
        let Feature::Parities(gate) = feature else {
            continue;
        };
        let native: WideAnfGate = gate.compile_native()?;
        let sources: Vec<[bool; 32]> = contexts
            .iter()
            .map(|&c| std::array::from_fn(|b| c & (1 << b) != 0))
            .collect();
        let started = Instant::now();
        let mut ones = 0usize;
        for s in &sources {
            ones += usize::from(native.evaluate_scalar(s)?);
        }
        let direct_ns = (started.elapsed().as_nanos() / sources.len() as u128).max(1) as u64;
        let compile_profile = MeasuredExecutionProfile {
            expected_queries: usize::MAX / 4,
            direct_ns_per_query: u64::MAX / 4,
            lookup_ns_per_query: 1,
            estimated_compile_ns: 0,
            max_materialization_ram_bytes: RESOURCE_BYTES,
            max_materialization_l3_bytes: RESOURCE_BYTES,
        };
        let compile_started = Instant::now();
        let (_, table) = materialize_if_profitable(&native, compile_profile)?;
        let compile_ns = compile_started.elapsed().as_nanos() as u64;
        let (lookup_ns, table_bytes) = match &table {
            Some(table) => {
                let started = Instant::now();
                let mut check = 0usize;
                for s in &sources {
                    check += usize::from(table.evaluate(s)?);
                }
                if check != ones {
                    return Err("materialized table disagrees with native gate".into());
                }
                (
                    (started.elapsed().as_nanos() / sources.len() as u128).max(1) as u64,
                    table.allocated_payload_bytes(),
                )
            }
            None => (direct_ns, 0),
        };
        let decision = choose_execution(
            &native,
            MeasuredExecutionProfile {
                expected_queries: contexts.len(),
                direct_ns_per_query: direct_ns,
                lookup_ns_per_query: lookup_ns,
                estimated_compile_ns: compile_ns,
                max_materialization_ram_bytes: RESOURCE_BYTES,
                max_materialization_l3_bytes: RESOURCE_BYTES,
            },
        )?;
        println!(
            "A6_E5_MATERIALIZATION,gate={},fan_in={},direct_ns={},lookup_ns={},compile_ns={},table_bytes={},choice={}",
            feature.label(),
            native.fan_in(),
            direct_ns,
            lookup_ns,
            compile_ns,
            table_bytes,
            if decision.choice == ExecChoice::Materialized { "MATERIALIZED" } else { "DIRECT" }
        );
    }
    Ok(())
}

/// A composite gate counts only if it differs from every raw bit and its
/// complement somewhere on TRAIN.
fn non_equivalent_composite(feature: &Feature, rows: &[Row]) -> bool {
    if !feature.composite() {
        return false;
    }
    !(0..32).any(|bit| {
        let same = rows
            .iter()
            .all(|r| feature.value(r.context) == ((r.context >> bit) & 1 != 0));
        let complement = rows
            .iter()
            .all(|r| feature.value(r.context) != ((r.context >> bit) & 1 != 0));
        same || complement
    })
}

fn verify_public_gate(id: usize) -> Result<()> {
    let (positions, monomials): (Vec<usize>, Vec<Vec<usize>>) = match id {
        0..=31 => (vec![id], vec![vec![0]]),
        32..=95 => {
            let o = if id < 64 { id - 32 } else { id - 64 };
            let (a, b) = PAIRS[o / 8];
            let m = if id < 64 {
                vec![vec![0], vec![1]]
            } else {
                vec![vec![0, 1]]
            };
            (vec![8 * a + o % 8, 8 * b + o % 8], m)
        }
        _ => {
            let o = id - 96;
            let (a, b, c) = TRIPLES[o / 8];
            (
                vec![8 * a + o % 8, 8 * b + o % 8, 8 * c + o % 8],
                vec![vec![0], vec![1], vec![2]],
            )
        }
    };
    let native = WideAnfGate::from_monomials(
        positions.clone(),
        monomials,
        32,
        WideAnfLimits::new(3, 8, 32, 32, 32),
    )?;
    for local in 0..(1usize << positions.len()) {
        let mut source = [false; 32];
        let mut packed = 0u32;
        for (i, &p) in positions.iter().enumerate() {
            let v = local & (1 << i) != 0;
            source[p] = v;
            packed |= u32::from(v) << p;
        }
        if native.evaluate_scalar(&source)? != public_gate(packed, id) {
            return Err(format!("public gate {id} native mismatch").into());
        }
    }
    Ok(())
}

// --------------------------------------------------------------------- run

#[derive(Debug, PartialEq)]
struct Summary {
    frozen_sha256: String,
    decision: Option<&'static str>,
}

#[derive(Clone, PartialEq, Eq)]
enum Mode {
    /// `open_test` carries the frozen SHA-256 that a VAL-only run published.
    Frozen {
        open_test: Option<String>,
    },
    Smoke,
    /// Tests only: exercises the TEST code path on a synthetic corpus.
    #[cfg(test)]
    SmokeOpenTest,
}

fn run(corpus: &[u8], mode: &Mode) -> Result<Summary> {
    let frozen = matches!(mode, Mode::Frozen { .. });
    if frozen && (corpus.len() != BODY_BYTES || hex(&sha256(corpus)) != BODY_SHA256) {
        return Err("corpus is not the frozen Flaubert #14155 body".into());
    }
    let started = Instant::now();
    let splits = CharSplits::new(corpus);
    let train = &splits.train;
    let n = train.len();
    let fit_seg = &train[..n * 6 / 10];
    let probe_seg = &train[n * 6 / 10..n * 8 / 10];
    let e_seg = &train[..n * 8 / 10];
    let a_seg = &train[n * 8 / 10..];
    let train_rows = segment_rows(train)?;
    let val_rows = segment_rows(&splits.val)?;
    if frozen && (train_rows.len() != TRAIN_EVENTS || val_rows.len() != VAL_EVENTS) {
        return Err("TRAIN/VAL event counts differ from the frozen fingerprint".into());
    }
    let fit_rows = segment_rows(fit_seg)?;
    let probe_rows = segment_rows(probe_seg)?;
    let e_rows = segment_rows(e_seg)?;
    let a_rows = segment_rows(a_seg)?;
    println!(
        "A6_E5_SPLITS,mode={},train_events={},val_events={},fit_events={},probe_events={},expert_events={},inner_val_events={}",
        if frozen { "FROZEN" } else { "SMOKE" },
        train_rows.len(),
        val_rows.len(),
        fit_rows.len(),
        probe_rows.len(),
        e_rows.len(),
        a_rows.len()
    );
    for id in 0..PUBLIC_GATES {
        verify_public_gate(id)?;
    }

    let ng_fit = NGramModel::train(fit_seg, 4);
    let ng_e = NGramModel::train(e_seg, 4);
    let ng_full = NGramModel::train(train, 4);

    // Walsh residual projection: 8192 probe rows spread over lanes, OOF NG4.
    let masks = walsh_masks();
    let mut probe = WalshResidualProbe::new(&masks, BYTE_CLASSES, PROBE_ROWS)?;
    let stride = probe_rows.len().div_ceil(PROBE_ROWS).max(1);
    for_each_ng(probe_seg, &ng_fit, |i, dist| {
        if i % stride == 0 && probe.samples() < PROBE_ROWS {
            let r = probe_rows[i];
            probe.observe(r.context, r.truth, dist)?;
        }
        Ok(())
    })?;
    let ranked = probe.ranked()?;
    println!(
        "A6_E5_WALSH,probe_rows={},masks={},top24=[{}]",
        probe.samples(),
        ranked.len(),
        ranked
            .iter()
            .take(SEED_POOL)
            .map(|c| format!("{:08x}:{:.6}", c.mask, c.residual_l2))
            .collect::<Vec<_>>()
            .join(";")
    );
    let raw_ranked: Vec<WalshCandidate> = ranked
        .iter()
        .copied()
        .filter(|c| c.mask.count_ones() == 1)
        .collect();

    let mut inner_ng_truth = vec![0.0f64; a_rows.len()];
    for_each_ng(a_seg, &ng_fit, |i, dist| {
        inner_ng_truth[i] = dist[usize::from(a_rows[i].truth)];
        Ok(())
    })?;

    // Proposal searches.
    let mut beams: Vec<(Family, usize, f64, f64, BeamOutcome)> = Vec::new();
    for (family, ranked, depth) in [
        (Family::SpectralBeam, &ranked, 3usize),
        (Family::Raw32Beam, &raw_ranked, 1usize),
    ] {
        for &w in &WIDTHS {
            for &g in &GAMMAS {
                for &a in &ALPHAS {
                    let outcome =
                        beam_select(&fit_rows, &a_rows, &inner_ng_truth, ranked, w, g, a, depth)?;
                    println!(
                        "A6_E5_BEAM,family={},W={w},gamma={g},alpha={a},screened={},accepted={},composite={},features=[{}],stage_adjusted_nats=[{}]",
                        family.name(),
                        outcome.screened,
                        outcome.features.len(),
                        outcome.features.iter().filter(|f| f.composite()).count(),
                        labels(&outcome.features),
                        outcome
                            .stage_nats
                            .iter()
                            .map(|v| format!("{v:.4}"))
                            .collect::<Vec<_>>()
                            .join(";")
                    );
                    beams.push((family, w, g, a, outcome));
                }
            }
        }
    }
    let e_masks = public_masks(&e_rows);
    let raw_greedy = greedy_select(&e_rows, &e_masks, 32);
    let anf_greedy = greedy_select(&e_rows, &e_masks, PUBLIC_GATES);
    let joint_rows: Vec<JointRow> = e_rows
        .iter()
        .zip(&e_masks)
        .map(|(r, &m)| JointRow {
            features: m,
            label: r.truth,
        })
        .collect();
    let joint = fit_joint(&joint_rows, JointConfig::default())?;
    let joint_features: Vec<Feature> = joint
        .selected
        .selected_features()
        .iter()
        .map(|&id| Feature::Public(id))
        .collect();
    for (name, f) in [
        ("RAW32_GREEDY", &raw_greedy),
        ("ANF_GREEDY", &anf_greedy),
        ("ANF_JOINT517", &joint_features),
    ] {
        println!(
            "A6_E5_CONTROL_FEATURES,control={name},features=[{}]",
            labels(f)
        );
    }

    // Candidate models (deploy tables on E; NG4 deploy on full TRAIN).
    let arbiter_data = ArbiterData {
        rows: &a_rows,
        segment: a_seg,
        ng_e: &ng_e,
        e_events: e_rows.len() as u64,
    };
    let local = |family, config: String, features: &[Feature], alpha, lambda| Model {
        family,
        config,
        features: features.to_vec(),
        table: CountTable::fit(&e_rows, features),
        alpha,
        tau: 0.0,
        lambda,
        readout: Readout::FixedLocal,
    };
    let mut candidates: Vec<Model> = vec![Model {
        family: Family::Ng4,
        config: "ng4_witten_bell".into(),
        features: Vec::new(),
        table: CountTable::fit(&e_rows, &[]),
        alpha: 0.0,
        tau: 0.0,
        lambda: 0.0,
        readout: Readout::Ng,
    }];
    for &a in &ALPHAS {
        for &l in &LAMBDAS {
            let c = format!("alpha={a},lambda={l}");
            candidates.push(local(Family::Raw32Greedy, c.clone(), &raw_greedy, a, l));
            candidates.push(local(Family::AnfGreedy, c.clone(), &anf_greedy, a, l));
            candidates.push(local(Family::AnfJoint, c, &joint_features, a, l));
        }
    }
    for (family, w, g, a, outcome) in &beams {
        let config = format!("W={w},gamma={g}");
        for &l in &LAMBDAS {
            candidates.push(local(
                *family,
                format!("{config},alpha={a},lambda={l}"),
                &outcome.features,
                *a,
                l,
            ));
        }
        let backoff = backoff_for(&e_rows, &outcome.features)?;
        for &t in &TAUS {
            let c = format!("{config},alpha={a},tau={t}");
            let mut model = local(*family, c.clone(), &outcome.features, *a, FIXED_LAMBDA);
            model.tau = t;
            if *family == Family::SpectralBeam {
                for &l in &LAMBDAS {
                    let mut fixed = model.clone();
                    fixed.family = Family::SpectralBackoff;
                    fixed.config = format!("{c},lambda={l}");
                    fixed.lambda = l;
                    fixed.readout = Readout::FixedBackoff(backoff.clone());
                    candidates.push(fixed);
                }
                model.family = Family::Pipeline;
            } else {
                model.family = Family::Raw32BeamArbiter;
            }
            let arbiter = fit_arbiter(&model, &backoff, &arbiter_data)?;
            model.readout = Readout::Arbiter(backoff.clone(), arbiter);
            candidates.push(model);
        }
    }
    println!(
        "A6_E5_TRAIN_DONE,candidates={},seconds={:.3}",
        candidates.len(),
        started.elapsed().as_secs_f64()
    );

    // Outer VAL: one frozen configuration per family.
    let refs: Vec<&Model> = candidates.iter().collect();
    let val = score_models(&splits.val, &ng_full, &refs, None)?;
    let mut chosen: Vec<Model> = Vec::new();
    for family in Family::SELECTED {
        let mut best: Option<(usize, f64)> = None;
        for (i, m) in candidates.iter().enumerate() {
            if m.family != family {
                continue;
            }
            let bpb = val[i].bpb();
            println!(
                "A6_E5_VAL,family={},config={},bits_per_byte={bpb:.8},unseen_signature_events={}",
                family.name(),
                m.config,
                val[i].unseen
            );
            if best.is_none_or(|(_, b)| bpb < b - TIE) {
                best = Some((i, bpb));
            }
        }
        let (index, _) = best.ok_or("family without candidates")?;
        chosen.push(candidates[index].clone());
    }
    let pipeline = chosen
        .iter()
        .find(|m| m.family == Family::Pipeline)
        .ok_or("pipeline missing")?
        .clone();
    // Ablation: the frozen pipeline with its composite features removed.
    let kept: Vec<Feature> = pipeline
        .features
        .iter()
        .filter(|f| !f.composite())
        .cloned()
        .collect();
    let ablation = {
        let mut model = local(
            Family::PipelineNoComposite,
            pipeline.config.clone(),
            &kept,
            pipeline.alpha,
            FIXED_LAMBDA,
        );
        model.tau = pipeline.tau;
        if kept.is_empty() {
            model.readout = Readout::Ng;
        } else {
            let backoff = backoff_for(&e_rows, &kept)?;
            let arbiter = fit_arbiter(&model, &backoff, &arbiter_data)?;
            model.readout = Readout::Arbiter(backoff, arbiter);
        }
        model
    };
    chosen.push(ablation);

    // Resource gate and decode cost, measured on VAL before TEST.
    // The matched RAW Beam control runs the same BACKOFF+arbiter readout.
    let find = |family: Family| {
        chosen
            .iter()
            .find(|m| m.family == family)
            .ok_or("control missing")
    };
    let pipeline_ns = decode_ns_per_event(&splits.val, &ng_full, &pipeline)?;
    let matched_ns = decode_ns_per_event(&splits.val, &ng_full, find(Family::Raw32BeamArbiter)?)?;
    let fixed_ns = decode_ns_per_event(&splits.val, &ng_full, find(Family::Raw32Beam)?)?;
    let resource_pass =
        pipeline.payload_bytes() <= RESOURCE_BYTES && pipeline_ns <= DECODE_COST_RATIO * matched_ns;
    println!(
        "A6_E5_RESOURCE,pipeline_payload_bytes={},limit_bytes={RESOURCE_BYTES},pipeline_ns_per_event={pipeline_ns:.1},matched_raw_beam_arbiter_ns_per_event={matched_ns:.1},ratio_matched={:.3},fixed_raw_beam_ns_per_event={fixed_ns:.1},ratio_fixed={:.3},resource_gate={}",
        pipeline.payload_bytes(),
        pipeline_ns / matched_ns,
        pipeline_ns / fixed_ns,
        if resource_pass { "PASS" } else { "FAIL" }
    );
    let contexts: Vec<u32> = val_rows.iter().map(|r| r.context).collect();
    materialization_report(&pipeline.features, &contexts)?;
    let composite_selected = pipeline
        .features
        .iter()
        .filter(|f| non_equivalent_composite(f, &train_rows))
        .count();

    let description = chosen
        .iter()
        .map(Model::description)
        .collect::<Vec<_>>()
        .join("\n");
    let frozen_sha256 = hex(&sha256(description.as_bytes()));
    for m in &chosen {
        println!("A6_E5_CHOSEN,{}", m.description());
    }
    println!(
        "A6_E5_FROZEN,sha256={frozen_sha256},composite_non_equivalent={composite_selected},train_val_seconds={:.3},test_read=false",
        started.elapsed().as_secs_f64()
    );

    let open_test = match mode {
        Mode::Frozen { open_test: None } | Mode::Smoke => false,
        Mode::Frozen {
            open_test: Some(expected),
        } => {
            if *expected != frozen_sha256 {
                return Err(format!(
                    "frozen choices {frozen_sha256} differ from the published {expected}; TEST stays sealed"
                )
                .into());
            }
            true
        }
        #[cfg(test)]
        Mode::SmokeOpenTest => true,
    };
    if !open_test {
        println!(
            "A6_E5_TEST_SEALED,reason={}",
            if frozen {
                "no --open-test"
            } else {
                "smoke mode"
            }
        );
        return Ok(Summary {
            frozen_sha256,
            decision: None,
        });
    }

    // ---- The single confirmatory TEST, after everything above is frozen.
    let test_rows = segment_rows(&splits.test)?;
    if frozen && test_rows.len() != TEST_EVENTS {
        return Err("TEST event count differs from the frozen fingerprint".into());
    }
    let refs: Vec<&Model> = chosen.iter().collect();
    let pipeline_index = chosen
        .iter()
        .position(|m| m.family == Family::Pipeline)
        .ok_or("pipeline missing")?;
    let mut ng_monitor = CalibrationMonitor::default();
    let mut monitor = CalibrationMonitor::default();
    let test = score_models(
        &splits.test,
        &ng_full,
        &refs,
        Some((&mut ng_monitor, &mut monitor, pipeline_index)),
    )?;
    let bpb = |family: Family| -> Result<f64> {
        let i = chosen
            .iter()
            .position(|m| m.family == family)
            .ok_or("family missing")?;
        Ok(test[i].bpb())
    };
    for (m, score) in chosen.iter().zip(&test) {
        println!(
            "A6_E5_TEST,family={},config={},events={},bits_per_byte={:.8},unseen_signature_events={},lane_bits=[{}]",
            m.family.name(),
            m.config,
            score.total_events(),
            score.bpb(),
            score.unseen,
            score
                .bits
                .iter()
                .zip(score.events)
                .map(|(b, n)| format!("{:.5}", b / n as f64))
                .collect::<Vec<_>>()
                .join(";")
        );
        let (point, lo, hi) = lane_bootstrap(&test[pipeline_index], score);
        println!(
            "A6_E5_PAIRED,pipeline_minus={},delta_bits_per_byte={point:.8},lane_bootstrap95=[{lo:.8},{hi:.8}],replicates={BOOTSTRAP_REPLICATES},seed={BOOTSTRAP_SEED}",
            m.family.name()
        );
    }
    for (name, monitor) in [("NG4", &ng_monitor), ("PIPELINE", &monitor)] {
        let c = monitor.report()?;
        println!(
            "A6_E5_CALIBRATION,model={name},rows={},bits_per_event={:.8},brier={:.8},ece10={:.8},accuracy={:.8}",
            c.rows, c.bits_per_event, c.multiclass_brier, c.top1_ece10, c.accuracy
        );
    }
    let pipe = bpb(Family::Pipeline)?;
    let raw_beam_best = bpb(Family::Raw32Beam)?.min(bpb(Family::Raw32BeamArbiter)?);
    let representation = pipe <= raw_beam_best - REPRESENTATION_MARGIN
        && pipe <= bpb(Family::AnfGreedy)? - REPRESENTATION_MARGIN
        && composite_selected > 0;
    let model_pass = representation
        && pipe <= bpb(Family::Ng4)? - MODEL_MARGIN
        && pipe <= bpb(Family::AnfJoint)? - MODEL_MARGIN
        && pipe <= bpb(Family::SpectralBeam)? - MODEL_MARGIN;
    let decision = if model_pass {
        "MODEL_PASS"
    } else if representation {
        "REPRESENTATION_PASS_ONLY"
    } else {
        "STOP"
    };
    println!(
        "A6_E5_COMPLETE,frozen_sha256={frozen_sha256},test_events={},pipeline_bits_per_byte={pipe:.8},representation_pass={representation},model_pass={model_pass},resource_gate={},decision={decision},seconds={:.3}",
        test_rows.len(),
        if resource_pass { "PASS" } else { "FAIL" },
        started.elapsed().as_secs_f64()
    );
    Ok(Summary {
        frozen_sha256,
        decision: Some(decision),
    })
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let parsed = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [path] => Some((path.to_owned(), Mode::Frozen { open_test: None })),
        [path, "--open-test", sha] if sha.len() == 64 => Some((
            path.to_owned(),
            Mode::Frozen {
                open_test: Some(sha.to_owned()),
            },
        )),
        ["--smoke", path] => Some((path.to_owned(), Mode::Smoke)),
        _ => None,
    };
    let Some((path, mode)) = parsed else {
        eprintln!(
            "usage: sml-a6e5-flaubert-bench CORPUS [--open-test FROZEN_SHA256] | --smoke FILE"
        );
        std::process::exit(2);
    };
    let result = std::fs::read(&path)
        .map_err(Into::into)
        .and_then(|bytes| run(&bytes, &mode));
    if let Err(error) = result {
        eprintln!("A6_E5_FAILURE,{error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Random bytes over a 32-symbol alphabet (sparse 4-byte contexts for
    /// NG4) whose low bit is, 95 % of the time, the XOR of the low bits of
    /// lags 1 and 2: a composite with no single-bit marginal information.
    fn synthetic(len: usize) -> Vec<u8> {
        let mut rng = SplitMix64::new(7);
        let mut out = vec![0x40u8; 4];
        while out.len() < len {
            let t = out.len();
            let parity = (out[t - 1] ^ out[t - 2]) & 1;
            let high = 0x40 | ((rng.next_u64() % 16) as u8) << 1;
            let low = if rng.next_u64() % 20 == 0 {
                1 - parity
            } else {
                parity
            };
            out.push(high | low);
        }
        out
    }

    #[test]
    fn walsh_dictionary_is_96_distinct_masks_of_the_public_grammar() {
        let masks = walsh_masks();
        assert_eq!(masks.len(), 96);
        let distinct: std::collections::BTreeSet<_> = masks.iter().collect();
        assert_eq!(distinct.len(), 96);
        assert_eq!(masks.iter().filter(|m| m.count_ones() == 1).count(), 32);
        assert_eq!(masks.iter().filter(|m| m.count_ones() == 2).count(), 32);
        assert_eq!(masks.iter().filter(|m| m.count_ones() == 3).count(), 32);
        for id in 0..PUBLIC_GATES {
            verify_public_gate(id).unwrap();
        }
    }

    #[test]
    fn frozen_mode_refuses_any_other_corpus() {
        let mode = Mode::Frozen {
            open_test: Some("0".repeat(64)),
        };
        let err = run(&synthetic(4096), &mode).unwrap_err();
        assert!(err.to_string().contains("frozen Flaubert"));
    }

    #[test]
    fn lane_bootstrap_is_seeded_and_brackets_the_point() {
        let mut a = LaneScore::new();
        let mut b = LaneScore::new();
        for lane in 0..LANES {
            a.events[lane] = 10;
            b.events[lane] = 10;
            a.bits[lane] = 20.0 + lane as f64 * 0.1;
            b.bits[lane] = 22.0;
        }
        let first = lane_bootstrap(&a, &b);
        assert_eq!(first, lane_bootstrap(&a, &b));
        assert!(first.1 <= first.0 && first.0 <= first.2);
    }

    #[test]
    fn non_equivalence_rejects_raw_bits_and_their_complements() {
        let rows: Vec<Row> = (0..512u32)
            .map(|c| Row {
                context: c.wrapping_mul(0x9e37_79b9),
                truth: 0,
                lane: 0,
            })
            .collect();
        let raw = Feature::Parities(ConjoinedParities::new(vec![1 << 5]).unwrap());
        assert!(!non_equivalent_composite(&raw, &rows));
        let xor = Feature::Parities(ConjoinedParities::new(vec![(1 << 5) | (1 << 13)]).unwrap());
        assert!(non_equivalent_composite(&xor, &rows));
        assert!(!non_equivalent_composite(&Feature::Public(3), &rows));
        assert!(non_equivalent_composite(&Feature::Public(40), &rows));
    }

    #[test]
    fn smoke_run_is_deterministic_and_never_reads_test() {
        let corpus = synthetic(96 * 1024);
        let first = run(&corpus, &Mode::Smoke).unwrap();
        assert_eq!(first.decision, None);
        assert_eq!(first, run(&corpus, &Mode::Smoke).unwrap());
        let opened = run(&corpus, &Mode::SmokeOpenTest).unwrap();
        assert_eq!(opened.frozen_sha256, first.frozen_sha256);
        // The planted XOR is found by the Walsh beam and not by raw bits.
        assert_eq!(opened.decision, Some("MODEL_PASS"));
    }
}

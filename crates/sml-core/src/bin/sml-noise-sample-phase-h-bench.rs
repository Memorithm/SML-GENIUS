//! A6-C12h: preregistered expanded noise/sample matrix, Rust native.
//! C12c screening code carried forward unchanged; new data and evaluation.
//! All TEST streams are created only after every fit is frozen.

use std::{
    cmp::Reverse,
    collections::{BTreeSet, HashSet},
    error::Error,
    time::Instant,
};

use sml_core::{
    anf_dual_hidden_credit::{make_multi_gate_native, native_errors},
    anf_intermediate_credit::IntermediateRule,
    anf_local_incremental::{LaneBlock, LaneData},
    anf_three_gate_diagnostic::{fit_three_gate_candidates, BudgetFit, Source},
    toy_tasks::SplitMix64,
};

const WIDTH: usize = 128;
const INPUT_BITS: usize = 5;
const LANES: usize = 64;
const TRAIN_STEPS: usize = 640;
const VAL_STEPS: usize = 640;
const TEST_STEPS: usize = 4096;
const TOP_PAIRS: usize = 8;
const TOP_TRIPLES: usize = 16;
const SKETCH_ROUNDS: usize = 48;
const SKETCH_BITS: usize = 14;
const SKETCH_COARSE_WORDS: usize = 8;
const SKETCH_COARSE_KEEP: usize = 256;
const SKETCH_SEED: u64 = 0xA6C1_2C5C_0123_4567;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Task {
    XorXorXor,
    AndXorXor,
    XorAndXor,
    AndAndAnd,
}
impl Task {
    const ALL: [Self; 4] = [
        Self::XorXorXor,
        Self::AndXorXor,
        Self::XorAndXor,
        Self::AndAndAnd,
    ];
    fn name(self) -> &'static str {
        match self {
            Self::XorXorXor => "xor_xor_xor",
            Self::AndXorXor => "and_xor_xor",
            Self::XorAndXor => "xor_and_xor",
            Self::AndAndAnd => "and_and_and",
        }
    }
    fn index(self) -> usize {
        Self::ALL.iter().position(|&t| t == self).unwrap()
    }
    fn truths(self) -> [u8; 3] {
        match self {
            Self::XorXorXor => [6, 6, 6],
            Self::AndXorXor => [8, 6, 6],
            Self::XorAndXor => [6, 8, 6],
            Self::AndAndAnd => [8, 8, 8],
        }
    }
    fn sources(self) -> [Source; 3] {
        [
            Source { gate: 20, raw: 2 },
            Source { gate: 68, raw: 3 },
            Source { gate: 116, raw: 4 },
        ]
    }
    fn rules(self) -> Vec<IntermediateRule> {
        let sources = self.sources();
        let truths = self.truths();
        (0..3)
            .map(|i| IntermediateRule {
                gate: sources[i].gate,
                raw: sources[i].raw,
                truth: truths[i],
            })
            .collect()
    }
}

// A6-C12g: the two preregistered teacher families are the first two C12c tasks.
const TASKS: [Task; 2] = [Task::ALL[0], Task::ALL[1]];
const WORD_BUDGETS: [usize; 10] = [1, 2, 4, 8, 16, 32, 64, 128, 256, 512];
const SEEDS: usize = 16;
const CORE_SEEDS: usize = 8;
const REPEATS: usize = 3;
const TEST_STREAMS: usize = 2 * 4 * SEEDS;
const POLICY_COUNT: usize = 2 * 4 * 8 * 10 * 2 + 2 * 8 * 10 + 2 * 4 * 8 * 3 * 2 + 2 * 8 * 3;
const GAUSS_MAX_WORDS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NoiseRate {
    Zero,
    OneIn5,
    ThreeIn10,
    TwoIn5,
}
impl NoiseRate {
    const ALL: [Self; 4] = [Self::Zero, Self::OneIn5, Self::ThreeIn10, Self::TwoIn5];
    fn name(self) -> &'static str {
        match self {
            Self::Zero => "0",
            Self::OneIn5 => "1/5",
            Self::ThreeIn10 => "3/10",
            Self::TwoIn5 => "2/5",
        }
    }
    fn eta(self) -> f64 {
        match self {
            Self::Zero => 0.0,
            Self::OneIn5 => 0.2,
            Self::ThreeIn10 => 0.3,
            Self::TwoIn5 => 0.4,
        }
    }
}
fn theory_nstar(task: Task, rate: NoiseRate) -> f64 {
    let rho = (1.0 - 2.0 * rate.eta()).powi(2);
    let amp = match task {
        Task::XorXorXor => rho,
        Task::AndXorXor => rho / 2.0,
        _ => unreachable!("unregistered teacher"),
    };
    2.0 * (2.0 * 317_440f64).ln() / (amp * amp)
}
// Additional seeds ONLY in a priori theory-guided windows, not from TEST.
fn scheduled_words(task: Task, rate: NoiseRate, index: usize) -> &'static [usize] {
    if index < CORE_SEEDS {
        return &WORD_BUDGETS;
    }
    assert!(index < SEEDS);
    match (task, rate) {
        (Task::XorXorXor, NoiseRate::Zero) => &[1, 2, 4],
        (Task::XorXorXor, NoiseRate::OneIn5) => &[2, 4, 8],
        (Task::XorXorXor, NoiseRate::ThreeIn10) => &[8, 16, 32],
        (Task::XorXorXor, NoiseRate::TwoIn5) => &[128, 256, 512],
        (Task::AndXorXor, NoiseRate::Zero) => &[1, 2, 4],
        (Task::AndXorXor, NoiseRate::OneIn5) => &[8, 16, 32],
        (Task::AndXorXor, NoiseRate::ThreeIn10) => &[32, 64, 128],
        (Task::AndXorXor, NoiseRate::TwoIn5) => &[128, 256, 512],
        _ => unreachable!("unregistered teacher"),
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Method {
    Walsh3Stream,
    Hybrid,
    GaussExact,
}
impl Method {
    const TWO: [Self; 2] = [Self::Walsh3Stream, Self::Hybrid];
    fn name(self) -> &'static str {
        match self {
            Self::Walsh3Stream => "walsh3_stream",
            Self::Hybrid => "hybrid_w2_mitm",
            Self::GaussExact => "gauss_clean",
        }
    }
}
fn seed(index: usize, task: Task, stage: u64) -> u64 {
    (index as u64 + 1).wrapping_mul(0xd134_2543_de82_ef95)
        ^ (task.index() as u64 + 1).wrapping_mul(0xbf58_476d_1ce4_e5b9)
        ^ stage
}
fn noise_mask(rate: NoiseRate, rng: &mut SplitMix64) -> u64 {
    match rate {
        NoiseRate::Zero => 0,
        NoiseRate::OneIn5 => {
            // Preserve C12g's 20% control generator, bit for bit.
            let mut bits = 0u64;
            for bit in 0..LANES {
                if rng.next_u64() < u64::MAX / 5 {
                    bits |= 1u64 << bit;
                }
            }
            bits
        }
        NoiseRate::ThreeIn10 | NoiseRate::TwoIn5 => {
            let numerator = if rate == NoiseRate::ThreeIn10 {
                3u128
            } else {
                4u128
            };
            let cutoff = ((u64::MAX as u128 + 1) * numerator) / 10;
            let mut bits = 0u64;
            for bit in 0..LANES {
                if (rng.next_u64() as u128) < cutoff {
                    bits |= 1u64 << bit;
                }
            }
            bits
        }
    }
}
fn data(stream: u64, task: Task, rate: NoiseRate, steps: usize) -> LaneData {
    let teacher = make_multi_gate_native(WIDTH, &task.rules()).unwrap();
    let mut rng = SplitMix64::new(stream);
    let mut noise_rng = SplitMix64::new(stream ^ 0xa6c1_2b66_dada_1177);
    let mut inputs = vec![0u64; steps * INPUT_BITS];
    for word in &mut inputs {
        *word = rng.next_u64();
    }
    let mut state = vec![0u64; teacher.source_width()];
    let mut next = vec![0u64; WIDTH];
    let mut scratch = vec![0u64; teacher.scratch_len()];
    let mut targets = vec![0u64; steps];
    for (t, target) in targets.iter_mut().enumerate() {
        let from = t * INPUT_BITS;
        state[WIDTH..].copy_from_slice(&inputs[from..from + INPUT_BITS]);
        teacher.step_lanes(&mut state, &mut next, &mut scratch);
        let clean = teacher.readout().evaluate_lanes(&state, &mut scratch);
        *target = clean ^ noise_mask(rate, &mut noise_rng);
    }
    LaneData {
        input_bits: INPUT_BITS,
        target_bits: 1,
        blocks: vec![LaneBlock {
            steps,
            inputs,
            targets,
            valid: u64::MAX,
        }],
    }
}
fn prefix(data: &LaneData, steps: usize) -> LaneData {
    let b = &data.blocks[0];
    assert!(steps <= b.steps && steps > WIDTH);
    LaneData {
        input_bits: INPUT_BITS,
        target_bits: 1,
        blocks: vec![LaneBlock {
            steps,
            inputs: b.inputs[..steps * INPUT_BITS].to_vec(),
            targets: b.targets[..steps].to_vec(),
            valid: u64::MAX,
        }],
    }
}

/// The only search-space prior: a fixed, increasingly dense grid of valid
/// gate positions. The true mutated positions are not provided to the ranker.
fn grid(n: usize) -> Vec<Source> {
    let gates = match n {
        32 => (0..8).map(|i| 4 + 16 * i).collect::<Vec<_>>(),
        128 => (0..31)
            .map(|i| 4 + 4 * i)
            .chain(std::iter::once(127))
            .collect::<Vec<_>>(),
        508 => (1..WIDTH).collect::<Vec<_>>(),
        _ => panic!("only preregistered grid sizes"),
    };
    let sources = gates
        .into_iter()
        .flat_map(|gate| (1..=4).map(move |raw| Source { gate, raw }))
        .collect::<Vec<_>>();
    assert_eq!(sources.len(), n);
    sources
}

/// All source columns are derived only from the observed final TRAIN labels
/// and raw inputs: p = z XOR Rpast. The use of a past noisy R introduces a
/// second independent label-noise bit on the proxy, not on autonomous TEST.
struct Observed {
    p: Vec<u64>,
    columns: Vec<Vec<u64>>,
    sources: Vec<Source>,
}
impl Observed {
    fn new(train: &LaneData, sources: Vec<Source>) -> Self {
        let b = &train.blocks[0];
        assert!(b.steps > WIDTH && b.valid == u64::MAX);
        let get = |t: usize, raw: usize| b.inputs[t * INPUT_BITS + raw];
        let p = (WIDTH..b.steps)
            .map(|t| {
                let r_now = b.targets[t] ^ get(t, 0);
                let r_past = b.targets[t - WIDTH] ^ get(t - WIDTH, 0);
                r_now ^ get(t, 1) ^ r_past
            })
            .collect::<Vec<_>>();
        let columns = sources
            .iter()
            .map(|s| {
                (WIDTH..b.steps)
                    .map(|t| get(t - (WIDTH - s.gate), s.raw))
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        Self {
            p,
            columns,
            sources,
        }
    }
    fn same_gate(&self, i: usize, j: usize) -> bool {
        self.sources[i].gate == self.sources[j].gate
    }
    fn magnitude(&self, flips: u64) -> u64 {
        let samples = (self.p.len() * LANES) as u64;
        samples.abs_diff(2 * flips)
    }
    fn pair_magnitude(&self, i: usize, j: usize) -> u64 {
        let errors = self
            .p
            .iter()
            .zip(&self.columns[i])
            .zip(&self.columns[j])
            .map(|((&p, &a), &b)| u64::from((p ^ a ^ b).count_ones()))
            .sum();
        self.magnitude(errors)
    }
}

#[derive(Clone, Copy)]
struct PairScore {
    ids: [usize; 2],
    correlation: u64,
}

fn rank_pairs(o: &Observed) -> Vec<PairScore> {
    let mut scores = Vec::new();
    for i in 0..o.sources.len() {
        for j in i + 1..o.sources.len() {
            if o.same_gate(i, j) {
                continue;
            }
            scores.push(PairScore {
                ids: [i, j],
                correlation: o.pair_magnitude(i, j),
            });
        }
    }
    scores.sort_unstable_by(|a, b| {
        b.correlation
            .cmp(&a.correlation)
            .then_with(|| a.ids.cmp(&b.ids))
    });
    scores
}

/// Every admissible triple is fully scored; only top16 kept in memory.
fn rank_triples_stream(o: &Observed) -> Vec<[Source; 3]> {
    let mut top = BTreeSet::<(u64, Reverse<[usize; 3]>)>::new();
    for i in 0..o.sources.len() {
        for j in i + 1..o.sources.len() {
            if o.same_gate(i, j) {
                continue;
            }
            let paired =
                o.p.iter()
                    .zip(&o.columns[i])
                    .zip(&o.columns[j])
                    .map(|((&p, &a), &b)| p ^ a ^ b)
                    .collect::<Vec<_>>();
            for k in j + 1..o.sources.len() {
                if o.same_gate(i, k) || o.same_gate(j, k) {
                    continue;
                }
                let errors: u64 = paired
                    .iter()
                    .zip(&o.columns[k])
                    .map(|(&p, &c)| u64::from((p ^ c).count_ones()))
                    .sum();
                let key = (o.magnitude(errors), Reverse([i, j, k]));
                if top.len() < TOP_TRIPLES || key > *top.first().unwrap() {
                    top.insert(key);
                    if top.len() > TOP_TRIPLES {
                        top.pop_first();
                    }
                }
            }
        }
    }
    top.iter()
        .rev()
        .map(|(_, reverse)| triplet(o, reverse.0))
        .collect()
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
struct SketchStats {
    pair_probes: usize,
    bucket_hits: usize,
    unique: usize,
    coarse_scored: usize,
    full_scored: usize,
}

fn sketch_key(column: &[u64], samples: &[usize; SKETCH_BITS]) -> usize {
    samples
        .iter()
        .enumerate()
        .fold(0usize, |key, (bit, &slot)| {
            key | ((((column[slot / 64] >> (slot % 64)) & 1) as usize) << bit)
        })
}

fn triple_correlation(o: &Observed, ids: [usize; 3], words: usize) -> u64 {
    let length = words.min(o.p.len());
    let errors: u64 = (0..length)
        .map(|t| {
            u64::from(
                (o.p[t] ^ o.columns[ids[0]][t] ^ o.columns[ids[1]][t] ^ o.columns[ids[2]][t])
                    .count_ones(),
            )
        })
        .sum();
    (length as u64 * LANES as u64).abs_diff(2 * errors)
}

/// Probabilistic hash screening. Worst-case bucket multiplicity remains
/// cubic; log actual collisions separately from full-correlation evaluations.
fn rank_sketch_triplets(o: &Observed) -> (Vec<[Source; 3]>, SketchStats) {
    let n = o.sources.len();
    let slots = o.p.len() * LANES;
    assert!(slots >= SKETCH_BITS && !o.p.is_empty());
    let mut rng = SplitMix64::new(SKETCH_SEED);
    let mut heads = vec![usize::MAX; 1 << SKETCH_BITS];
    let mut next = vec![usize::MAX; n];
    let mut matched = HashSet::<[usize; 3]>::new();
    let mut stats = SketchStats::default();
    for _round in 0..SKETCH_ROUNDS {
        let mut samples = [0usize; SKETCH_BITS];
        for position in 0..SKETCH_BITS {
            loop {
                let bit = rng.next_u64() as usize % slots;
                if !samples[..position].contains(&bit) {
                    samples[position] = bit;
                    break;
                }
            }
        }
        let keys = o
            .columns
            .iter()
            .map(|column| sketch_key(column, &samples))
            .collect::<Vec<_>>();
        let target = sketch_key(&o.p, &samples);
        heads.fill(usize::MAX);
        for (index, &key) in keys.iter().enumerate() {
            next[index] = heads[key];
            heads[key] = index;
        }
        for i in 0..n {
            for j in i + 1..n {
                if o.same_gate(i, j) {
                    continue;
                }
                stats.pair_probes += 1;
                let key = target ^ keys[i] ^ keys[j];
                let mut k = heads[key];
                while k != usize::MAX {
                    stats.bucket_hits += 1;
                    if !o.same_gate(i, k) && !o.same_gate(j, k) {
                        let mut ids = [i, j, k];
                        ids.sort_unstable();
                        matched.insert(ids);
                    }
                    k = next[k];
                }
            }
        }
    }
    stats.unique = matched.len();
    let mut coarse = matched
        .into_iter()
        .map(|ids| {
            (
                triple_correlation(o, ids, SKETCH_COARSE_WORDS.min(o.p.len())),
                ids,
            )
        })
        .collect::<Vec<_>>();
    stats.coarse_scored = coarse.len();
    coarse.sort_unstable_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    coarse.truncate(SKETCH_COARSE_KEEP);
    let mut full = coarse
        .into_iter()
        .map(|(_, ids)| (triple_correlation(o, ids, o.p.len()), ids))
        .collect::<Vec<_>>();
    stats.full_scored = full.len();
    full.sort_unstable_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    full.truncate(TOP_TRIPLES);
    (
        full.into_iter().map(|(_, ids)| triplet(o, ids)).collect(),
        stats,
    )
}

fn triplet(o: &Observed, ids: [usize; 3]) -> [Source; 3] {
    ids.map(|index| o.sources[index])
}
fn pair_extension(o: &Observed, scores: &[PairScore]) -> Vec<[Source; 3]> {
    let mut out = BTreeSet::new();
    for pair in scores.iter().take(TOP_PAIRS) {
        for k in 0..o.sources.len() {
            if o.same_gate(pair.ids[0], k) || o.same_gate(pair.ids[1], k) {
                continue;
            }
            let mut ids = [pair.ids[0], pair.ids[1], k];
            ids.sort_unstable();
            out.insert(triplet(o, ids));
        }
    }
    out.into_iter().collect()
}
fn count_combinations(o: &Observed) -> (usize, usize) {
    let p = o.sources.len() / 4;
    (p * (p - 1) / 2 * 16, p * (p - 1) * (p - 2) / 6 * 64)
}

// Exact GF(2) column elimination. Never executed on noisy labels.
fn lowest_bit(values: &[u64]) -> Option<usize> {
    values
        .iter()
        .enumerate()
        .find(|(_, word)| **word != 0)
        .map(|(index, &word)| index * 64 + word.trailing_zeros() as usize)
}
fn xor_assign(to: &mut [u64], other: &[u64]) {
    for (left, right) in to.iter_mut().zip(other) {
        *left ^= *right;
    }
}
fn solve_gauss(o: &Observed) -> Option<Vec<usize>> {
    if o.p.is_empty() || o.sources.len() > 128 {
        return None;
    }
    let words = o.p.len().min(GAUSS_MAX_WORDS);
    let repwords = o.sources.len().div_ceil(64);
    let mut pivot = vec![None::<(Vec<u64>, Vec<u64>)>; words * LANES];
    for (index, column) in o.columns.iter().enumerate() {
        let mut bits = column[..words].to_vec();
        let mut rep = vec![0u64; repwords];
        rep[index / 64] |= 1u64 << (index % 64);
        while let Some(row) = lowest_bit(&bits) {
            if let Some((basis, coordinates)) = &pivot[row] {
                xor_assign(&mut bits, basis);
                xor_assign(&mut rep, coordinates);
            } else {
                pivot[row] = Some((bits, rep));
                break;
            }
        }
    }
    let mut target = o.p[..words].to_vec();
    let mut rep = vec![0u64; repwords];
    while let Some(row) = lowest_bit(&target) {
        if let Some((basis, coordinates)) = &pivot[row] {
            xor_assign(&mut target, basis);
            xor_assign(&mut rep, coordinates);
        } else {
            return None;
        }
    }
    let selected = (0..o.sources.len())
        .filter(|&i| rep[i / 64] & (1u64 << (i % 64)) != 0)
        .collect::<Vec<_>>();
    if o.p
        .iter()
        .enumerate()
        .any(|(t, &p)| selected.iter().fold(p, |v, &i| v ^ o.columns[i][t]) != 0)
    {
        return None;
    }
    Some(selected)
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Screen {
    hypotheses: Vec<[Source; 3]>,
    stats: SketchStats,
}
fn propose(o: &Observed, method: Method) -> Screen {
    let mut proposals = BTreeSet::new();
    let mut stats = SketchStats::default();
    match method {
        Method::Walsh3Stream => proposals.extend(rank_triples_stream(o)),
        Method::Hybrid => {
            proposals.extend(pair_extension(o, &rank_pairs(o)));
            let (sketched, measured) = rank_sketch_triplets(o);
            proposals.extend(sketched);
            stats = measured;
        }
        Method::GaussExact => {
            if let Some(selected) = solve_gauss(o) {
                if selected.len() == 3 {
                    let found = triplet(o, [selected[0], selected[1], selected[2]]);
                    if found[0].gate < found[1].gate && found[1].gate < found[2].gate {
                        proposals.insert(found);
                    }
                }
            }
        }
    }
    Screen {
        hypotheses: proposals.into_iter().collect(),
        stats,
    }
}
fn median(mut readings: [f64; REPEATS]) -> f64 {
    readings.sort_by(|a, b| a.total_cmp(b));
    readings[REPEATS / 2]
}
fn median_vector(mut readings: Vec<f64>) -> f64 {
    readings.sort_by(|a, b| a.total_cmp(b));
    let len = readings.len();
    assert!(!readings.is_empty());
    (readings[(len - 1) / 2] + readings[len / 2]) / 2.0
}
fn score_margin(
    o: &Observed,
    true_sources: [Source; 3],
    hypotheses: &[[Source; 3]],
) -> (usize, f64, f64, f64) {
    let mut indices = [0usize; 3];
    for (i, source) in true_sources.iter().enumerate() {
        indices[i] = o.sources.iter().position(|value| value == source).unwrap();
    }
    let denom = (o.p.len() * LANES) as f64;
    let true_score = triple_correlation(o, indices, o.p.len()) as f64 / denom;
    let rank = hypotheses
        .iter()
        .position(|triplet| *triplet == true_sources)
        .map_or(0, |i| i + 1);
    let best_false = hypotheses
        .iter()
        .filter(|triplet| **triplet != true_sources)
        .map(|triplet| {
            let ids = triplet.map(|s| o.sources.iter().position(|x| *x == s).unwrap());
            triple_correlation(o, ids, o.p.len()) as f64 / denom
        })
        .fold(0.0f64, f64::max);
    (rank, true_score, best_false, true_score - best_false)
}
struct Frozen {
    task: Task,
    rate: NoiseRate,
    seed: usize,
    words: usize,
    method: Method,
    fit: Option<BudgetFit>,
    proposed: bool,
    exact: bool,
    median_screen_us: f64,
    median_factor_us: f64,
    median_total_us: f64,
}
fn freeze(
    task: Task,
    rate: NoiseRate,
    sample: (usize, usize),
    method: Method,
    train: &LaneData,
    validation: &LaneData,
    observed: &Observed,
) -> Result<Frozen, Box<dyn Error>> {
    let (index, words) = sample;
    let mut times_screen = [0.0f64; REPEATS];
    let mut times_factor = [0.0f64; REPEATS];
    let mut times_total = [0.0f64; REPEATS];
    let mut first_screen: Option<Screen> = None;
    let mut first_fit: Option<BudgetFit> = None;
    for repeat in 0..REPEATS {
        let before = Instant::now();
        let screen = propose(observed, method);
        times_screen[repeat] = before.elapsed().as_secs_f64() * 1e6;
        let factor_before = Instant::now();
        let fit = if screen.hypotheses.is_empty() {
            None
        } else {
            Some(fit_three_gate_candidates(
                train,
                validation,
                WIDTH,
                &screen.hypotheses,
            )?)
        };
        times_factor[repeat] = factor_before.elapsed().as_secs_f64() * 1e6;
        times_total[repeat] = times_screen[repeat] + times_factor[repeat];
        if repeat == 0 {
            first_screen = Some(screen);
            first_fit = fit;
        } else {
            assert_eq!(
                first_screen.as_ref(),
                Some(&screen),
                "screen changed across repetitions"
            );
            assert_eq!(
                first_fit.as_ref(),
                fit.as_ref(),
                "native fit changed across repetitions"
            );
        }
    }
    let screen = first_screen.unwrap();
    let sources = task.sources();
    let exact = first_fit.as_ref().is_some_and(|fit| {
        fit.proposal_sources == sources
            && fit.proposal_rules.rules.map(|r| r.truth) == task.truths()
    });
    let proposed = screen.hypotheses.contains(&sources);
    let (rank, true_score, best_false, margin) = if method == Method::Walsh3Stream {
        score_margin(observed, sources, &screen.hypotheses)
    } else {
        (0, f64::NAN, f64::NAN, f64::NAN)
    };
    let null_z = (2.0 * (2.0 * 317_440f64).ln()).sqrt();
    let z_scale = ((words * LANES) as f64).sqrt();
    let pair_rank = if method == Method::Hybrid && task == Task::AndXorXor {
        rank_pairs(observed)
            .iter()
            .position(|p| {
                observed.sources[p.ids[0]] == sources[1] && observed.sources[p.ids[1]] == sources[2]
            })
            .map_or(0, |i| i + 1)
    } else {
        0
    };
    let ms = median(times_screen);
    let mf = median(times_factor);
    let mt = median(times_total);
    println!(
        "A6C12H_FROZEN,task={},seed={},rate={},eta={:.8},words={},proxy_bits={},method={},status={},proposals={},proposed={},exact={},accepted={},rank_true_top16={},true_w3_abs={:.8},best_false_w3_abs={:.8},w3_signed_margin={:.8},w3_null_z={:.5},w3_true_z={:.5},w3_best_false_z={:.5},pair_rank={},sketch_pair_probes={},sketch_bucket_hits={},sketch_unique={},sketch_coarse={},sketch_full={},screen_us={:.3};{:.3};{:.3},factor_us={:.3};{:.3};{:.3},total_us={:.3};{:.3};{:.3},median_screen_us={:.3},median_factor_us={:.3},median_total_us={:.3}",
        task.name(),index,rate.name(),rate.eta(),words,words*LANES,method.name(),
        if first_fit.is_some() {"FITTED"} else {"NO_EXACT_GAUSS_OR_EMPTY"},
        screen.hypotheses.len(), proposed, exact,
        first_fit.as_ref().is_some_and(|fit| fit.accepted),
        rank, true_score, best_false, margin, null_z, true_score * z_scale, best_false * z_scale, pair_rank,
        screen.stats.pair_probes, screen.stats.bucket_hits, screen.stats.unique,
        screen.stats.coarse_scored, screen.stats.full_scored,
        times_screen[0], times_screen[1], times_screen[2],
        times_factor[0], times_factor[1], times_factor[2],
        times_total[0], times_total[1], times_total[2],
        ms, mf, mt
    );
    Ok(Frozen {
        task,
        rate,
        seed: index,
        words,
        method,
        fit: first_fit,
        proposed,
        exact,
        median_screen_us: ms,
        median_factor_us: mf,
        median_total_us: mt,
    })
}
fn native_prediction_disagreements(
    a: &sml_core::anf_local::LocalAnfNetwork,
    b: &sml_core::anf_local::LocalAnfNetwork,
    data: &LaneData,
) -> u64 {
    let mut total = 0u64;
    let mut state_a = vec![0u64; a.source_width()];
    let mut state_b = vec![0u64; b.source_width()];
    let mut next_a = vec![0u64; WIDTH];
    let mut next_b = vec![0u64; WIDTH];
    let mut scratch_a = vec![0u64; a.scratch_len()];
    let mut scratch_b = vec![0u64; b.scratch_len()];
    for block in &data.blocks {
        state_a.fill(0);
        state_b.fill(0);
        for t in 0..block.steps {
            let from = t * INPUT_BITS;
            let raw = &block.inputs[from..from + INPUT_BITS];
            state_a[WIDTH..].copy_from_slice(raw);
            state_b[WIDTH..].copy_from_slice(raw);
            a.step_lanes(&mut state_a, &mut next_a, &mut scratch_a);
            b.step_lanes(&mut state_b, &mut next_b, &mut scratch_b);
            let y_a = a.readout().evaluate_lanes(&state_a, &mut scratch_a);
            let y_b = b.readout().evaluate_lanes(&state_b, &mut scratch_b);
            total += u64::from(((y_a ^ y_b) & block.valid).count_ones());
        }
    }
    total
}
fn wilson(success: usize, trials: usize) -> (f64, f64) {
    let n = trials as f64;
    let z = 1.959_963_984_540_054f64;
    let p = success as f64 / n;
    let z2 = z * z;
    let base = (p + z2 / (2.0 * n)) / (1.0 + z2 / n);
    let radius = z / (1.0 + z2 / n) * (p * (1.0 - p) / n + z2 / (4.0 * n * n)).sqrt();
    ((base - radius).max(0.0), (base + radius).min(1.0))
}
fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|flag| {
        flag == "--f2b" || flag == "--f2b2" || flag == "--f2b3" || flag == "--f2b4"
    }) {
        return run_f2b(&args);
    }
    if args.get(1).is_some_and(|flag| flag == "--f2b4c2") {
        return run_f2b4c2(&args);
    }
    if args.len() > 1 {
        return Err("usage: sml-noise-sample-phase-bench (fixed preregistered matrix)".into());
    }
    let sources = grid(128);
    let sample = Observed::new(
        &data(0x1234, Task::XorXorXor, NoiseRate::Zero, TRAIN_STEPS),
        sources,
    );
    assert_eq!(count_combinations(&sample), (7_936, 317_440));
    assert_eq!(TEST_STREAMS, 128);
    assert_eq!(POLICY_COUNT, 1872);
    println!("A6C12H_CONFIG,seeds=16,core_seeds=8,tasks=xor_xor_xor;and_xor_xor,rates=0;1/5;3/10;2/5,words=1;2;4;8;16;32;64;128;256;512,n=128,train_max=640,val=640,test=4096,lanes=64,repeats=3,policy_count=1872,test_datasets=128");
    println!("A6C12H_THEORY,admissible_triples=317440,train_proxy_uses_two_noisy_labels=true,noise_proxy=2eta(1-eta),rho_proxy=(1-2eta)^2,nstar=2ln(2M)/amplitude^2,gauss_noisy_skipped=true,test_after_freeze=true");
    for task in TASKS {
        for rate in NoiseRate::ALL {
            println!(
                "A6C12H_THEORY_THRESHOLD,task={},rate={},rho_proxy={:.6},nstar_proxy_bits={:.3}",
                task.name(),
                rate.name(),
                (1.0 - 2.0 * rate.eta()).powi(2),
                theory_nstar(task, rate)
            );
        }
    }
    let mut frozen = Vec::with_capacity(POLICY_COUNT);
    for task in TASKS {
        for index in 0..SEEDS {
            for rate in NoiseRate::ALL {
                let full_train = data(seed(index, task, 0xa6c1_2b11), task, rate, TRAIN_STEPS);
                let validation = data(seed(index, task, 0xa6c1_2b22), task, rate, VAL_STEPS);
                for &words in scheduled_words(task, rate, index) {
                    let train = prefix(&full_train, WIDTH + words);
                    let observed = Observed::new(&train, grid(128));
                    assert_eq!(observed.p.len(), words);
                    for method in Method::TWO {
                        frozen.push(freeze(
                            task,
                            rate,
                            (index, words),
                            method,
                            &train,
                            &validation,
                            &observed,
                        )?);
                    }
                    if rate == NoiseRate::Zero {
                        frozen.push(freeze(
                            task,
                            rate,
                            (index, words),
                            Method::GaussExact,
                            &train,
                            &validation,
                            &observed,
                        )?);
                    }
                }
            }
        }
    }
    if frozen.len() != POLICY_COUNT {
        return Err("A6-C12g incorrect frozen policy census".into());
    }
    println!("A6C12H_ALL_FROZEN,policies=1872,test_datasets=128");

    // The first TEST generator call occurs only after all 1872 fits are frozen.
    let mut test_outcomes = vec![None; POLICY_COUNT];
    let mut test_rows = 0usize;
    let mut distinct_test_datasets = 0usize;
    for task in TASKS {
        for index in 0..SEEDS {
            for rate in NoiseRate::ALL {
                let test = data(seed(index, task, 0xa6c1_2b33), task, rate, TEST_STEPS);
                distinct_test_datasets += 1;
                let teacher = make_multi_gate_native(WIDTH, &task.rules())?;
                let teacher_errors = native_errors(&teacher, &test)?;
                for (case_idx, case) in frozen
                    .iter()
                    .enumerate()
                    .filter(|(_, f)| f.task == task && f.seed == index && f.rate == rate)
                {
                    let (
                        proposal_errors,
                        committed_errors,
                        proposal_disagreements,
                        committed_disagreements,
                        accepted,
                    ) = if let Some(fit) = &case.fit {
                        (
                            Some(native_errors(&fit.proposal, &test)?),
                            Some(native_errors(&fit.committed, &test)?),
                            Some(native_prediction_disagreements(
                                &fit.proposal,
                                &teacher,
                                &test,
                            )),
                            Some(native_prediction_disagreements(
                                &fit.committed,
                                &teacher,
                                &test,
                            )),
                            fit.accepted,
                        )
                    } else {
                        (None, None, None, None, false)
                    };
                    let success = case.exact
                        && proposal_disagreements == Some(0)
                        && accepted
                        && committed_disagreements == Some(0);
                    test_outcomes[case_idx] = Some(success);
                    println!(
                        "A6C12H_TEST,task={},seed={},rate={},words={},method={},proposed={},exact={},accepted={},native_success={},oracle_errors={},proposal_errors={:?},committed_errors={:?},proposal_bit_disagreements={:?},committed_bit_disagreements={:?},samples={}",
                        task.name(),index,rate.name(),case.words,case.method.name(),
                        case.proposed,case.exact,accepted,success,teacher_errors,proposal_errors,committed_errors,
                        proposal_disagreements,committed_disagreements,TEST_STEPS*LANES
                    );
                    test_rows += 1;
                }
            }
        }
    }
    if test_rows != POLICY_COUNT
        || distinct_test_datasets != TEST_STREAMS
        || test_outcomes.iter().any(Option::is_none)
    {
        return Err("A6-C12g TEST census mismatch".into());
    }

    for task in TASKS {
        for rate in NoiseRate::ALL {
            let eta = rate.eta();
            let rho = (1.0 - 2.0 * eta).powi(2);
            for method in [Method::Walsh3Stream, Method::Hybrid, Method::GaussExact] {
                if method == Method::GaussExact && rate != NoiseRate::Zero {
                    continue;
                }
                let mut first_empirical_threshold = None;
                for words in WORD_BUDGETS {
                    let rows = frozen
                        .iter()
                        .enumerate()
                        .filter(|(_, r)| {
                            r.task == task
                                && r.rate == rate
                                && r.method == method
                                && r.words == words
                        })
                        .collect::<Vec<_>>();
                    let trials = if scheduled_words(task, rate, SEEDS - 1).contains(&words) {
                        SEEDS
                    } else {
                        CORE_SEEDS
                    };
                    assert_eq!(rows.len(), trials);
                    let train_exact_accepted = rows
                        .iter()
                        .filter(|(_, r)| r.exact && r.fit.as_ref().is_some_and(|fit| fit.accepted))
                        .count();
                    let successes = rows
                        .iter()
                        .filter(|(i, _)| test_outcomes[*i] == Some(true))
                        .count();
                    let (lower, upper) = wilson(successes, trials);
                    if successes * 8 >= 7 * trials && first_empirical_threshold.is_none() {
                        first_empirical_threshold = Some(words);
                    }
                    let screen =
                        median_vector(rows.iter().map(|(_, r)| r.median_screen_us).collect());
                    let factor =
                        median_vector(rows.iter().map(|(_, r)| r.median_factor_us).collect());
                    let total =
                        median_vector(rows.iter().map(|(_, r)| r.median_total_us).collect());
                    println!(
                        "A6C12H_SUMMARY,task={},rate={},words={},method={},train_exact_and_accepted={}/{},native_success={}/{},wilson95_lower={:.6},wilson95_upper={:.6},median_screen_us={:.3},median_factor_us={:.3},median_total_us={:.3},rho_proxy={:.6},theory_nstar_proxy_bits={:.3}",
                        task.name(), rate.name(), words, method.name(), train_exact_accepted, trials, successes, trials, lower, upper,
                        screen, factor, total, rho, theory_nstar(task, rate)
                    );
                }
                println!(
                    "A6C12H_THRESHOLD,task={},rate={},method={},first_words_ge7of8_or14of16={:?}",
                    task.name(),
                    rate.name(),
                    method.name(),
                    first_empirical_threshold
                );
            }
        }
    }
    println!("A6C12H_COMPLETE,policies=1872,test_rows=1872,distinct_test_datasets=128,noise_rates=4,word_budgets=10,seed_count=16,core_seed_count=8,fit_repeats=3");
    Ok(())
}

/// A new, opt-in F2b paired experiment. It *reuses* the same C12h
/// proposers, native supervised fitter and native-error evaluator. The
/// historical no-argument C12h matrix remains byte-for-byte unchanged.
fn f2b_data(
    stream: u64,
    task: Task,
    rate: NoiseRate,
    steps: usize,
    null_targets: bool,
) -> LaneData {
    let mut sample = data(stream, task, rate, steps);
    if null_targets {
        // Independent target stream; no teacher labels are visible in
        // FIT, calibration, or DEV. Unmodified raw inputs are preserved.
        let mut rng = SplitMix64::new(stream ^ 0x2b20_e5dd_a11c_3f77);
        for label in &mut sample.blocks[0].targets {
            *label = rng.next_u64();
        }
    }
    sample
}
/// A separate Bernoulli(0.2) target stream, independent of teacher and inputs.
fn f2b4_data(
    stream: u64,
    task: Task,
    rate: NoiseRate,
    steps: usize,
    null_targets: bool,
    imbalanced_null: bool,
) -> LaneData {
    if !imbalanced_null {
        return f2b_data(stream, task, rate, steps, null_targets);
    }
    let mut sample = f2b_data(stream, task, rate, steps, false);
    let mut rng = SplitMix64::new(stream ^ 0x47b4_4aca_2010_5501);
    let cutoff = ((u128::from(u64::MAX) + 1) / 5) as u64;
    for label in &mut sample.blocks[0].targets {
        let mut bits = 0_u64;
        for lane in 0..LANES {
            if rng.next_u64() < cutoff {
                bits |= 1_u64 << lane;
            }
        }
        *label = bits;
    }
    sample
}
fn target_ones(sample: &LaneData, skip_steps: usize) -> Result<(u64, u64), Box<dyn Error>> {
    if sample.blocks.len() != 1 || skip_steps >= sample.blocks[0].steps {
        return Err("F2b4 invalid label stream".into());
    }
    let labels = &sample.blocks[0].targets[skip_steps..];
    let positive = labels.iter().map(|x| u64::from(x.count_ones())).sum();
    let total = u64::try_from(labels.len())? * LANES as u64;
    Ok((positive, total))
}
fn run_f2b(args: &[String]) -> Result<(), Box<dyn Error>> {
    use sml_core::spectral_baseline_gate::{
        BaselineSpectralGateConfig, FrozenConstantBitPrior, PairedTrainBaselineObservation,
        TrainOnlySpectralBaselineGate,
    };
    use sml_core::spectral_method_gate::{
        SpectralGateConfig, SpectralMethod, TrainOnlySpectralMethodGate,
    };

    let baseline = args.get(1).is_some_and(|flag| flag == "--f2b4");
    let confidence = args
        .get(1)
        .is_some_and(|flag| flag == "--f2b3" || flag == "--f2b4");
    let expanded = args
        .get(1)
        .is_some_and(|flag| flag == "--f2b2" || flag == "--f2b3" || flag == "--f2b4");
    let usage = "usage: --f2b xor|mixed 0|40 11|23 OR --f2b2 xor|mixed|null 0|40 11|23 32|508 OR --f2b3 xor|mixed|null 0|40 41|53|67|79 32|508 OR --f2b4 xor|mixed|null|null20 0|40 83|97|101|113 32|508";
    if args.len() != if expanded { 6 } else { 5 } {
        return Err(usage.into());
    }
    let null_targets = expanded && (args[2] == "null" || (baseline && args[2] == "null20"));
    let imbalanced_null = baseline && args[2] == "null20";
    let task = match args[2].as_str() {
        "xor" | "null" if expanded || args[2] == "xor" => Task::XorXorXor,
        "null20" if baseline => Task::XorXorXor,
        "mixed" => Task::AndXorXor,
        _ => return Err(usage.into()),
    };
    if null_targets && args[3] != "0" {
        return Err("F2b2 null control accepts only noise=0".into());
    }
    let rate = match args[3].as_str() {
        "0" => NoiseRate::Zero,
        "40" => NoiseRate::TwoIn5,
        _ => return Err(usage.into()),
    };
    // Each slice has non-overlapping salt and index domains.
    let (index, stage_salt) = match (expanded, args[4].as_str()) {
        (false, "11") => (101, 0u64),
        (false, "23") => (103, 0u64),
        (true, "11") if !confidence => (201, 0x00ab_0000_0000_0000),
        (true, "23") if !confidence => (203, 0x00ab_0000_0000_0000),
        (true, "41") if !baseline && confidence => (401, 0x00cd_0000_0000_0000),
        (true, "53") if !baseline && confidence => (403, 0x00cd_0000_0000_0000),
        (true, "67") if !baseline && confidence => (407, 0x00cd_0000_0000_0000),
        (true, "79") if !baseline && confidence => (409, 0x00cd_0000_0000_0000),
        (true, "83") if baseline => (503, 0x00ef_0000_0000_0000),
        (true, "97") if baseline => (509, 0x00ef_0000_0000_0000),
        (true, "101") if baseline => (521, 0x00ef_0000_0000_0000),
        (true, "113") if baseline => (523, 0x00ef_0000_0000_0000),
        _ => return Err(usage.into()),
    };
    let n = if expanded {
        match args[5].as_str() {
            "32" => 32,
            "508" => 508,
            _ => return Err(usage.into()),
        }
    } else {
        128
    };
    let words = if rate == NoiseRate::Zero { 128 } else { 512 };
    let train = prefix(
        &f2b4_data(
            seed(index, task, 0xf2b1_0000_0000_0001 ^ stage_salt),
            task,
            rate,
            TRAIN_STEPS,
            null_targets,
            imbalanced_null,
        ),
        WIDTH + words,
    );
    let inner_train_validation = f2b4_data(
        seed(index, task, 0xf2b1_0000_0000_0002 ^ stage_salt),
        task,
        rate,
        VAL_STEPS,
        null_targets,
        imbalanced_null,
    );
    let (fitted_train_ones, fitted_train_count) = target_ones(&train, WIDTH)?;
    let frozen_prior = if baseline {
        Some(FrozenConstantBitPrior::fit_train(
            fitted_train_ones,
            fitted_train_count,
        )?)
    } else {
        None
    };
    let observed = Observed::new(&train, grid(n));
    let w3_budget_skip = expanded && count_combinations(&observed).1 > 1_000_000;
    assert_eq!(observed.p.len(), words);

    // W3 is first, Hybrid second, exactly as in frozen C12h Method::TWO.
    // Measure proposer+native fitter once. Do not use teacher sources to
    // screen hypotheses, rank the models, or accept their predictions.
    let mut fits: Vec<Option<BudgetFit>> = Vec::with_capacity(2);
    let mut search_ns = [0_u64; 2];
    for (method_index, method) in Method::TWO.iter().copied().enumerate() {
        if w3_budget_skip && method == Method::Walsh3Stream {
            search_ns[method_index] = 0;
            fits.push(None);
            continue;
        }
        let timer = Instant::now();
        let screen = propose(&observed, method);
        let fit = if screen.hypotheses.is_empty() {
            None
        } else {
            Some(fit_three_gate_candidates(
                &train,
                &inner_train_validation,
                WIDTH,
                &screen.hypotheses,
            )?)
        };
        search_ns[method_index] = u64::try_from(timer.elapsed().as_nanos())?.max(2);
        fits.push(fit);
    }

    // F2b-3 is a *new*, preregistered policy after the F2b-2 null FAIL.
    // It must not alter historical F2b-1/2 admissions or their TSV schemas.
    let max_error_ppm = if confidence { 490_000 } else { 500_000 };
    let cfg = SpectralGateConfig {
        minimum_examples_per_partition: 1024,
        minimum_w3_advantage_ppm: 10_000,
        maximum_hybrid_error_ppm: max_error_ppm,
        maximum_w3_error_ppm: max_error_ppm,
        maximum_hybrid_ns_per_example: 500_000,
        maximum_w3_ns_per_example: 1_000_000,
    };
    let mut gate = TrainOnlySpectralMethodGate::new(cfg)?;
    let mut prior_gate = if baseline {
        Some(TrainOnlySpectralBaselineGate::new(
            BaselineSpectralGateConfig {
                minimum_examples_per_partition: 40_960,
                minimum_improvement_over_prior_ppm: 10_000,
                minimum_w3_advantage_ppm: 10_000,
                maximum_error_ppm: 490_000,
                maximum_hybrid_ns_per_example: 500_000,
                maximum_w3_ns_per_example: 1_000_000,
            },
        )?)
    } else {
        None
    };
    let mut prior_cal_errors = [0_u64; 2];
    let mut errors_cal = [[0_u64; 2]; 2];
    let mut eval_cal_ns = [0_u64; 2];
    let mut calibration_counts = [0_u64; 2];

    // Both calibration datasets are generated AFTER both search engines
    // and their learned networks have been completely frozen.
    for partition in 0..2 {
        let mut eval_partition_ns = [0_u64; 2];
        let stream = seed(
            index,
            task,
            (0xf2b1_0000_0000_0011 + partition as u64) ^ stage_salt,
        );
        let calibration = f2b4_data(stream, task, rate, VAL_STEPS, null_targets, imbalanced_null);
        if let Some(prior) = frozen_prior {
            let (positive, total) = target_ones(&calibration, 0)?;
            if total != (VAL_STEPS * LANES) as u64 {
                return Err("F2b4 mismatched calibration bit count".into());
            }
            prior_cal_errors[partition] = prior.count_errors(positive, total)?;
        }
        let samples = (VAL_STEPS * LANES) as u64;
        calibration_counts[partition] = samples;
        for arm in 0..2 {
            let timer = Instant::now();
            // Failed fitting is scored as non-admissible with maximal error:
            // never reinterpret lack of a trained model as perfect labels.
            let err = if let Some(fit) = &fits[arm] {
                native_errors(&fit.committed, &calibration)?
            } else {
                samples
            };
            eval_partition_ns[arm] = u64::try_from(timer.elapsed().as_nanos())?.max(1);
            eval_cal_ns[arm] = eval_cal_ns[arm]
                .checked_add(eval_partition_ns[arm])
                .ok_or("F2b calibration time overflow")?;
            if err > samples {
                return Err("F2b calibration error counter exceeds samples".into());
            }
            errors_cal[partition][arm] = err;
        }
        // Each half gets half the true measured search+fit time plus its own
        // evaluation cost. The nonselected scorer has NOT been made free.
        let w3_cost = (search_ns[0] / 2)
            .checked_add(u64::from(partition == 1 && search_ns[0] % 2 != 0))
            .and_then(|ns| ns.checked_add(eval_partition_ns[0]))
            .ok_or("F2b Walsh search plus calibration cost overflow")?;
        let hybrid_cost = (search_ns[1] / 2)
            .checked_add(u64::from(partition == 1 && search_ns[1] % 2 != 0))
            .and_then(|ns| ns.checked_add(eval_partition_ns[1]))
            .ok_or("F2b Hybrid search plus calibration cost overflow")?;
        if let Some(ref mut prior_candidate_gate) = prior_gate {
            prior_candidate_gate.observe_train(
                partition,
                PairedTrainBaselineObservation {
                    examples: samples,
                    baseline_errors: prior_cal_errors[partition],
                    hybrid_errors: errors_cal[partition][1],
                    w3_errors: errors_cal[partition][0],
                    hybrid_ns: hybrid_cost,
                    w3_ns: w3_cost,
                },
            )?;
        } else {
            gate.observe_train(
                partition,
                samples,
                errors_cal[partition][1],
                errors_cal[partition][0],
                hybrid_cost,
                w3_cost,
            )?;
        }
    }
    // Freeze BEFORE constructing the independently generated DEV data.
    let route = if let Some(ref mut prior_candidate_gate) = prior_gate {
        let frozen = prior_candidate_gate.freeze()?;
        if prior_candidate_gate.route() != Some(frozen) || prior_candidate_gate.freeze().is_ok() {
            return Err("F2b4 prior-relative route must freeze exactly once".into());
        }
        frozen
    } else {
        let frozen = gate.freeze()?;
        if gate.route() != Some(frozen) || gate.freeze().is_ok() {
            return Err("F2b route must freeze exactly once".into());
        }
        frozen
    };
    let dev = f2b4_data(
        seed(index, task, 0xf2b1_0000_0000_0033 ^ stage_salt),
        task,
        rate,
        TEST_STEPS,
        null_targets,
        imbalanced_null,
    );
    let prior_dev_errors = if let Some(prior) = frozen_prior {
        let (positive, total) = target_ones(&dev, 0)?;
        Some(prior.count_errors(positive, total)?)
    } else {
        None
    };
    let dev_samples = (TEST_STEPS * LANES) as u64;
    let routed_start = Instant::now();
    let selected_error: Option<u64> = match route {
        SpectralMethod::Abstain => None,
        SpectralMethod::Walsh3Exhaustive => Some(native_errors(
            &fits[0]
                .as_ref()
                .ok_or("W3 selected without fitted model")?
                .committed,
            &dev,
        )?),
        SpectralMethod::HybridW2SketchMitm => Some(native_errors(
            &fits[1]
                .as_ref()
                .ok_or("Hybrid selected without fitted model")?
                .committed,
            &dev,
        )?),
    };
    let route_ns = u64::try_from(routed_start.elapsed().as_nanos())?.max(1);
    let routed_bit_predictions = if selected_error.is_some() {
        dev_samples
    } else {
        0
    };
    // Shadow methods are executed independently, after the route was fixed.
    // Their compute and labels cannot influence routing.
    let shadow_start = Instant::now();
    let mut shadow_error = [None; 2];
    for arm in 0..2 {
        if let Some(fit) = &fits[arm] {
            shadow_error[arm] = Some(native_errors(&fit.committed, &dev)?);
        }
    }
    let shadow_ns = u64::try_from(shadow_start.elapsed().as_nanos())?.max(1);
    for err in shadow_error.into_iter().flatten() {
        if err > dev_samples {
            return Err("F2b DEV shadow error exceeds number of samples".into());
        }
    }
    match route {
        SpectralMethod::Abstain if selected_error.is_some() => {
            return Err("F2b abstention executed a model".into());
        }
        SpectralMethod::Walsh3Exhaustive if selected_error != shadow_error[0] => {
            return Err("F2b Walsh routed/shadow mismatch".into());
        }
        SpectralMethod::HybridW2SketchMitm if selected_error != shadow_error[1] => {
            return Err("F2b Hybrid routed/shadow mismatch".into());
        }
        _ => {}
    }
    let route_id = match route {
        SpectralMethod::HybridW2SketchMitm => 0,
        SpectralMethod::Walsh3Exhaustive => 1,
        SpectralMethod::Abstain => 2,
    };
    let display_err = |x: Option<u64>| x.map_or(-1, |v| v as i64);
    // 27 tab-separated F2b-1 fields. F2b-2 preserves them and appends
    // candidate-source grid n and explicit W3 out-of-budget status.
    let report = format!(
        "F2B_ROUTE_V1\t{}\t{}\t{}\t{words}\t{}\t{}\t{}\t{}\t{dev_samples}\t{route_id}\t{routed_bit_predictions}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{route_ns}\t{shadow_ns}",
        if imbalanced_null {
            "iid_null20"
        } else if null_targets {
            "iid_null"
        } else {
            task.name()
        },
        args[3],
        args[4],
        words * LANES,
        VAL_STEPS * LANES,
        calibration_counts[0],
        calibration_counts[1],
        usize::from(fits[1].is_some()),
        usize::from(fits[0].is_some()),
        errors_cal[0][1],
        errors_cal[0][0],
        errors_cal[1][1],
        errors_cal[1][0],
        display_err(shadow_error[1]),
        display_err(shadow_error[0]),
        display_err(selected_error),
        search_ns[1],
        search_ns[0],
        eval_cal_ns[1],
        eval_cal_ns[0],
    );
    if baseline {
        println!(
            "{}\t{n}\t{}\t{max_error_ppm}\t{fitted_train_ones}\t{}\t{}\t{}\t10000",
            report.replacen("F2B_ROUTE_V1", "F2B_ROUTE_V4", 1),
            usize::from(w3_budget_skip),
            prior_cal_errors[0],
            prior_cal_errors[1],
            prior_dev_errors.ok_or("F2b4 missing prior DEV loss")?,
        );
    } else if confidence {
        println!(
            "{}\t{n}\t{}\t{max_error_ppm}",
            report.replacen("F2B_ROUTE_V1", "F2B_ROUTE_V3", 1),
            usize::from(w3_budget_skip),
        );
    } else if expanded {
        println!(
            "{}\t{n}\t{}",
            report.replacen("F2B_ROUTE_V1", "F2B_ROUTE_V2", 1),
            usize::from(w3_budget_skip),
        );
    } else {
        println!("{report}");
    }
    Ok(())
}

// ---- F2b-4c-2 (docs/F2B4C2-DUAL-PRIOR-CAUSAL-PREREGISTRATION.md) ----
// A new opt-in mode. F2b-1..4 paths, records and seeds above are untouched.

/// One context word plus 640 scored transitions per calibration document.
const F2B4C2_CAL_WORDS: usize = VAL_STEPS + 1;
/// One context word plus 4096 scored transitions in DEV.
const F2B4C2_DEV_WORDS: usize = TEST_STEPS + 1;
/// Index/salt domain of this mode, disjoint from F2b-1..4 (0x00ab/cd/ef...).
const F2B4C2_SALT: u64 = 0x0f2c_0000_0000_0000;
const F2B4C2_THRESHOLD_PPM: u32 = 10_000;
/// Domain separators of the input-independent target generators. They are
/// never shared with the input stream (`stream`) or teacher noise.
const F2B4C2_NULL_SALT: u64 = 0x4c2a_9e11_d0c3_5a01;
const F2B4C2_NULL20_SALT: u64 = 0x4c2b_9e11_d0c3_5a02;
const F2B4C2_MARKOV50_SALT: u64 = 0x4c2c_9e11_d0c3_5a03;
const F2B4C2_MARKOV20_SALT: u64 = 0x4c2d_9e11_d0c3_5a04;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum F2b4c2Family {
    Xor,
    Mixed,
    Null,
    Null20,
    Markov50,
    Markov20,
}

impl F2b4c2Family {
    fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "xor" => Self::Xor,
            "mixed" => Self::Mixed,
            "null" => Self::Null,
            "null20" => Self::Null20,
            "markov50" => Self::Markov50,
            "markov20" => Self::Markov20,
            _ => return None,
        })
    }

    fn name(self) -> &'static str {
        match self {
            Self::Xor => Task::XorXorXor.name(),
            Self::Mixed => Task::AndXorXor.name(),
            Self::Null => "iid_null",
            Self::Null20 => "iid_null20",
            Self::Markov50 => "markov50",
            Self::Markov20 => "markov20",
        }
    }

    /// Input generator task. Input-independent families keep XOR inputs and
    /// never read the teacher's labels.
    fn task(self) -> Task {
        if self == Self::Mixed {
            Task::AndXorXor
        } else {
            Task::XorXorXor
        }
    }

    fn input_independent(self) -> bool {
        !matches!(self, Self::Xor | Self::Mixed)
    }

    fn target_salt(self) -> Option<u64> {
        match self {
            Self::Xor | Self::Mixed => None,
            Self::Null => Some(F2B4C2_NULL_SALT),
            Self::Null20 => Some(F2B4C2_NULL20_SALT),
            Self::Markov50 => Some(F2B4C2_MARKOV50_SALT),
            Self::Markov20 => Some(F2B4C2_MARKOV20_SALT),
        }
    }
}

/// u64 threshold for a Bernoulli(numerator/denominator) draw.
fn f2b4c2_cutoff(numerator: u128, denominator: u128) -> u64 {
    ((u128::from(u64::MAX) + 1) * numerator / denominator) as u64
}

fn f2b4c2_bernoulli_word(rng: &mut SplitMix64, cutoff: u64) -> u64 {
    let mut bits = 0_u64;
    for lane in 0..LANES {
        if rng.next_u64() < cutoff {
            bits |= 1_u64 << lane;
        }
    }
    bits
}

/// Input-independent target stream of one document, from its own RNG
/// domain. It never consults inputs, teacher, fitted circuit or DEV.
/// Markov lanes start from their stationary distribution in every document.
fn f2b4c2_targets(family: F2b4c2Family, stream: u64, steps: usize) -> Option<Vec<u64>> {
    let mut rng = SplitMix64::new(stream ^ family.target_salt()?);
    let mut targets = Vec::with_capacity(steps);
    match family {
        F2b4c2Family::Xor | F2b4c2Family::Mixed => return None,
        F2b4c2Family::Null => targets.extend((0..steps).map(|_| rng.next_u64())),
        F2b4c2Family::Null20 => {
            let cutoff = f2b4c2_cutoff(1, 5);
            targets.extend((0..steps).map(|_| f2b4c2_bernoulli_word(&mut rng, cutoff)));
        }
        F2b4c2Family::Markov50 | F2b4c2Family::Markov20 => {
            // (stationary P(1), P(1|0), P(0|1)) in tenths/twentieths.
            let (stationary, up, down) = if family == F2b4c2Family::Markov50 {
                (
                    f2b4c2_cutoff(1, 2),
                    f2b4c2_cutoff(1, 10),
                    f2b4c2_cutoff(1, 10),
                )
            } else {
                (
                    f2b4c2_cutoff(1, 5),
                    f2b4c2_cutoff(1, 20),
                    f2b4c2_cutoff(1, 5),
                )
            };
            let mut state = f2b4c2_bernoulli_word(&mut rng, stationary);
            for t in 0..steps {
                if t > 0 {
                    let rise = f2b4c2_bernoulli_word(&mut rng, up);
                    let fall = f2b4c2_bernoulli_word(&mut rng, down);
                    state = (!state & rise) | (state & !fall);
                }
                targets.push(state);
            }
        }
    }
    Some(targets)
}

/// One independent document: C12h inputs (and teacher labels for xor/mixed),
/// or the family's own input-independent target process.
fn f2b4c2_data(family: F2b4c2Family, stream: u64, rate: NoiseRate, steps: usize) -> LaneData {
    let mut sample = data(stream, family.task(), rate, steps);
    if let Some(targets) = f2b4c2_targets(family, stream, steps) {
        sample.blocks[0].targets = targets;
    }
    sample
}

/// The first step of a document only, so a model's t=0 errors can be removed
/// from its full-document count: the recurrent state at t=0 is identical.
fn f2b4c2_first_step(data: &LaneData) -> LaneData {
    let b = &data.blocks[0];
    LaneData {
        input_bits: INPUT_BITS,
        target_bits: 1,
        blocks: vec![LaneBlock {
            steps: 1,
            inputs: b.inputs[..INPUT_BITS].to_vec(),
            targets: b.targets[..1].to_vec(),
            valid: b.valid,
        }],
    }
}

/// Model errors on the scored suffix t >= 1. Every step is still processed.
fn f2b4c2_suffix_errors(
    model: &sml_core::anf_local::LocalAnfNetwork,
    sample: &LaneData,
) -> Result<u64, Box<dyn Error>> {
    let full = native_errors(model, sample)?;
    let first = native_errors(model, &f2b4c2_first_step(sample))?;
    full.checked_sub(first)
        .ok_or_else(|| "F2b4c2 first-step errors exceed document errors".into())
}

/// Constant-prior errors on the same scored suffix t >= 1.
fn f2b4c2_constant_errors(
    prior: sml_core::spectral_baseline_gate::FrozenConstantBitPrior,
    sample: &LaneData,
) -> Result<u64, Box<dyn Error>> {
    let (positive, total) = target_ones(sample, 1)?;
    Ok(prior.count_errors(positive, total)?)
}

fn f2b4c2_beats(prior_errors: u64, errors: u64, examples: u64) -> bool {
    errors < prior_errors
        && u128::from(prior_errors - errors) * 1_000_000
            >= u128::from(F2B4C2_THRESHOLD_PPM) * u128::from(examples)
}

/// Why the frozen route was chosen, from the paired CAL counts alone (the
/// gate decides; this only labels its decision for the report).
fn f2b4c2_route_reason(
    route: sml_core::spectral_method_gate::SpectralMethod,
    examples: [u64; 2],
    constant: [u64; 2],
    markov: [u64; 2],
    hybrid: [u64; 2],
) -> &'static str {
    use sml_core::spectral_method_gate::SpectralMethod;
    match route {
        SpectralMethod::Walsh3Exhaustive => "w3_beats_both_priors_and_hybrid",
        SpectralMethod::HybridW2SketchMitm => "hybrid_beats_both_priors",
        SpectralMethod::Abstain => {
            let all =
                |prior: [u64; 2]| (0..2).all(|p| f2b4c2_beats(prior[p], hybrid[p], examples[p]));
            match (all(constant), all(markov)) {
                (true, false) => "abstain_hybrid_beats_constant_not_markov",
                (false, true) => "abstain_hybrid_beats_markov_not_constant",
                (false, false) => "abstain_hybrid_beats_neither_prior",
                (true, true) => "abstain_error_cap_or_cost",
            }
        }
    }
}

fn f2b4c2_executable_sha256() -> String {
    use sml_core::elastic_ngram_paged_sha::{hex, Sha256};
    std::env::current_exe().and_then(std::fs::read).map_or_else(
        |_| "UNAVAILABLE".to_owned(),
        |bytes| {
            let mut digest = Sha256::default();
            digest.update(&bytes);
            hex(&digest.finish())
        },
    )
}

fn run_f2b4c2(args: &[String]) -> Result<(), Box<dyn Error>> {
    use sml_core::frozen_bit_markov_prior::FrozenBitMarkovPrior;
    use sml_core::spectral_baseline_gate::{BaselineSpectralGateConfig, FrozenConstantBitPrior};
    use sml_core::spectral_dual_prior_gate::{
        PairedTrainDualPriorObservation, TrainOnlySpectralDualPriorGate,
    };
    use sml_core::spectral_method_gate::SpectralMethod;

    let usage =
        "usage: --f2b4c2 xor|mixed|null|null20|markov50|markov20 0|40 127|131|137|139 32|508";
    if args.len() != 6 {
        return Err(usage.into());
    }
    let family = F2b4c2Family::parse(&args[2]).ok_or(usage)?;
    let rate = match args[3].as_str() {
        "0" => NoiseRate::Zero,
        "40" => NoiseRate::TwoIn5,
        _ => return Err(usage.into()),
    };
    if family.input_independent() && rate != NoiseRate::Zero {
        return Err("F2b4c2 input-independent families accept only noise=0".into());
    }
    let index = match args[4].as_str() {
        "127" => 601,
        "131" => 607,
        "137" => 613,
        "139" => 617,
        _ => return Err(usage.into()),
    };
    let n = match args[5].as_str() {
        "32" => 32,
        "508" => 508,
        _ => return Err(usage.into()),
    };
    let task = family.task();
    let words = if rate == NoiseRate::Zero { 128 } else { 512 };
    let stage = |id: u64| seed(index, task, id ^ F2B4C2_SALT);
    let streams = [
        stage(0xf2b1_0000_0000_0001), // TRAIN_fit
        stage(0xf2b1_0000_0000_0002), // internal validation
        stage(0xf2b1_0000_0000_0011), // CAL1
        stage(0xf2b1_0000_0000_0012), // CAL2
        stage(0xf2b1_0000_0000_0033), // DEV, generated after freeze
    ];

    let train = prefix(
        &f2b4c2_data(family, streams[0], rate, TRAIN_STEPS),
        WIDTH + words,
    );
    let inner_train_validation = f2b4c2_data(family, streams[1], rate, VAL_STEPS);
    // Both priors see TRAIN_fit truth only (the useful words after the halo).
    let fit_targets = &train.blocks[0].targets[WIDTH..];
    let (fitted_train_ones, fitted_train_count) = target_ones(&train, WIDTH)?;
    let constant = FrozenConstantBitPrior::fit_train(fitted_train_ones, fitted_train_count)?;
    let markov = FrozenBitMarkovPrior::fit_train(fit_targets)?;
    let markov_after = [markov.predict_one(false), markov.predict_one(true)];

    let observed = Observed::new(&train, grid(n));
    let w3_budget_skip = count_combinations(&observed).1 > 1_000_000;
    if observed.p.len() != words {
        return Err("F2b4c2 unexpected TRAIN_fit word count".into());
    }
    let mut fits: Vec<Option<BudgetFit>> = Vec::with_capacity(2);
    let mut search_ns = [0_u64; 2];
    for (method_index, method) in Method::TWO.iter().copied().enumerate() {
        if w3_budget_skip && method == Method::Walsh3Stream {
            fits.push(None);
            continue;
        }
        let timer = Instant::now();
        let screen = propose(&observed, method);
        let fit = if screen.hypotheses.is_empty() {
            None
        } else {
            Some(fit_three_gate_candidates(
                &train,
                &inner_train_validation,
                WIDTH,
                &screen.hypotheses,
            )?)
        };
        search_ns[method_index] = u64::try_from(timer.elapsed().as_nanos())?.max(2);
        fits.push(fit);
    }

    let config = BaselineSpectralGateConfig {
        minimum_examples_per_partition: 40_960,
        minimum_improvement_over_prior_ppm: F2B4C2_THRESHOLD_PPM,
        minimum_w3_advantage_ppm: 10_000,
        maximum_error_ppm: 490_000,
        maximum_hybrid_ns_per_example: 500_000,
        maximum_w3_ns_per_example: 1_000_000,
    };
    let mut gate = TrainOnlySpectralDualPriorGate::new(config)?;
    let mut examples = [0_u64; 2];
    let mut constant_cal = [0_u64; 2];
    let mut markov_cal = [0_u64; 2];
    let mut errors_cal = [[0_u64; 2]; 2];
    let mut eval_cal_ns = [0_u64; 2];
    // CAL documents are generated only after both searches/fits are frozen.
    for partition in 0..2 {
        let calibration = f2b4c2_data(family, streams[2 + partition], rate, F2B4C2_CAL_WORDS);
        let targets = &calibration.blocks[0].targets;
        let (markov_errors, scored) = markov.score_document(targets)?;
        if scored != (VAL_STEPS * LANES) as u64 {
            return Err("F2b4c2 calibration suffix is not 40,960 bits".into());
        }
        examples[partition] = scored;
        markov_cal[partition] = markov_errors;
        constant_cal[partition] = f2b4c2_constant_errors(constant, &calibration)?;
        let mut eval_partition_ns = [0_u64; 2];
        for arm in 0..2 {
            let timer = Instant::now();
            // An arm without a fitted model is scored with maximal error.
            let err = match &fits[arm] {
                Some(fit) => f2b4c2_suffix_errors(&fit.committed, &calibration)?,
                None => scored,
            };
            eval_partition_ns[arm] = u64::try_from(timer.elapsed().as_nanos())?.max(1);
            eval_cal_ns[arm] = eval_cal_ns[arm]
                .checked_add(eval_partition_ns[arm])
                .ok_or("F2b4c2 calibration time overflow")?;
            if err > scored {
                return Err("F2b4c2 calibration errors exceed scored bits".into());
            }
            errors_cal[partition][arm] = err;
        }
        // Each partition is charged half the measured search+fit plus its own
        // evaluation (F2b4b two-partition charging). W3 beyond the n508
        // budget is absent, never a zero-error arm.
        let charge = |arm: usize| {
            (search_ns[arm] / 2)
                .checked_add(u64::from(partition == 1 && search_ns[arm] % 2 != 0))
                .and_then(|ns| ns.checked_add(eval_partition_ns[arm]))
                .ok_or("F2b4c2 search plus calibration cost overflow")
        };
        let (w3_errors, w3_ns) = if w3_budget_skip {
            (None, None)
        } else {
            (Some(errors_cal[partition][0]), Some(charge(0)?))
        };
        gate.observe_train(
            partition,
            PairedTrainDualPriorObservation {
                examples: scored,
                constant_errors: constant_cal[partition],
                markov_errors,
                hybrid_errors: errors_cal[partition][1],
                w3_errors,
                hybrid_ns: charge(1)?,
                w3_ns,
            },
        )?;
    }
    let route = gate.freeze()?;
    if gate.route() != Some(route) || gate.freeze().is_ok() {
        return Err("F2b4c2 route must freeze exactly once".into());
    }
    if w3_budget_skip && route == SpectralMethod::Walsh3Exhaustive {
        return Err("F2b4c2 selected an absent W3 arm".into());
    }
    let reason = f2b4c2_route_reason(
        route,
        examples,
        constant_cal,
        markov_cal,
        [errors_cal[0][1], errors_cal[1][1]],
    );

    // DEV exists only after the route is frozen. No fitting, no route change.
    let dev = f2b4c2_data(family, streams[4], rate, F2B4C2_DEV_WORDS);
    let (markov_dev, dev_samples) = markov.score_document(&dev.blocks[0].targets)?;
    if dev_samples != (TEST_STEPS * LANES) as u64 {
        return Err("F2b4c2 DEV suffix is not 262,144 bits".into());
    }
    let constant_dev = f2b4c2_constant_errors(constant, &dev)?;
    let routed_start = Instant::now();
    let selected_error = match route {
        SpectralMethod::Abstain => None,
        SpectralMethod::Walsh3Exhaustive => Some(f2b4c2_suffix_errors(
            &fits[0]
                .as_ref()
                .ok_or("W3 selected without fitted model")?
                .committed,
            &dev,
        )?),
        SpectralMethod::HybridW2SketchMitm => Some(f2b4c2_suffix_errors(
            &fits[1]
                .as_ref()
                .ok_or("Hybrid selected without fitted model")?
                .committed,
            &dev,
        )?),
    };
    let route_ns = u64::try_from(routed_start.elapsed().as_nanos())?.max(1);
    let routed_bit_predictions = if selected_error.is_some() {
        dev_samples
    } else {
        0
    };
    let shadow_start = Instant::now();
    let mut shadow_error = [None; 2];
    for arm in 0..2 {
        if let Some(fit) = &fits[arm] {
            shadow_error[arm] = Some(f2b4c2_suffix_errors(&fit.committed, &dev)?);
        }
    }
    let shadow_ns = u64::try_from(shadow_start.elapsed().as_nanos())?.max(1);
    match route {
        SpectralMethod::Walsh3Exhaustive if selected_error != shadow_error[0] => {
            return Err("F2b4c2 Walsh routed/shadow mismatch".into());
        }
        SpectralMethod::HybridW2SketchMitm if selected_error != shadow_error[1] => {
            return Err("F2b4c2 Hybrid routed/shadow mismatch".into());
        }
        _ => {}
    }
    let route_id = match route {
        SpectralMethod::HybridW2SketchMitm => 0,
        SpectralMethod::Walsh3Exhaustive => 1,
        SpectralMethod::Abstain => 2,
    };
    let display_err = |x: Option<u64>| x.map_or(-1, |v| v as i64);
    // The 35 F2B_ROUTE_V4 fields in their original order (the "prior" is the
    // constant prior; calibration/DEV counts are the scored suffix bits)...
    let v4 = format!(
        "F2B_ROUTE_V5\t{}\t{}\t{}\t{words}\t{}\t{}\t{}\t{}\t{dev_samples}\t{route_id}\t{routed_bit_predictions}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{route_ns}\t{shadow_ns}\t{n}\t{}\t490000\t{fitted_train_ones}\t{}\t{}\t{constant_dev}\t{F2B4C2_THRESHOLD_PPM}",
        family.name(),
        args[3],
        args[4],
        words * LANES,
        VAL_STEPS * LANES,
        examples[0],
        examples[1],
        usize::from(fits[1].is_some()),
        usize::from(fits[0].is_some()),
        errors_cal[0][1],
        errors_cal[0][0],
        errors_cal[1][1],
        errors_cal[1][0],
        display_err(shadow_error[1]),
        display_err(shadow_error[0]),
        display_err(selected_error),
        search_ns[1],
        search_ns[0],
        eval_cal_ns[1],
        eval_cal_ns[0],
        usize::from(w3_budget_skip),
        constant_cal[0],
        constant_cal[1],
    );
    // ...then the explicitly named dual-prior fields.
    let rng_ids = streams
        .iter()
        .map(|s| format!("{s:016x}"))
        .collect::<Vec<_>>()
        .join(",");
    let line = format!(
        "{v4}\tmarkov_cal1_errors={}\tmarkov_cal2_errors={}\tmarkov_dev_errors={markov_dev}\tscored_bits_cal1={}\tscored_bits_cal2={}\tscored_bits_dev={dev_samples}\tw3_available={}\tmarkov_available=1\tmarkov_after0_one={}\tmarkov_after1_one={}\tdual_threshold_ppm={F2B4C2_THRESHOLD_PPM}\troute_reason={reason}\ttarget_salt={}\tphase_streams={rng_ids}\tsource_sha={}\thost_arch={}\tartifact_sha256={}",
        markov_cal[0],
        markov_cal[1],
        examples[0],
        examples[1],
        usize::from(!w3_budget_skip),
        u8::from(markov_after[0]),
        u8::from(markov_after[1]),
        family
            .target_salt()
            .map_or_else(|| "teacher".to_owned(), |s| format!("{s:016x}")),
        std::env::var("SML_SOURCE_SHA").unwrap_or_else(|_| "UNATTESTED".to_owned()),
        std::env::consts::ARCH,
        f2b4c2_executable_sha256(),
    );
    if line.split('\t').count() != F2B_ROUTE_V5_FIELDS {
        return Err("F2b4c2 V5 schema length changed".into());
    }
    println!("{line}");
    Ok(())
}

/// 35 V4 fields + 17 named dual-prior fields.
const F2B_ROUTE_V5_FIELDS: usize = 52;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn f2b4c2_input_independent_targets_are_deterministic_and_separate() {
        let stream = 0x0f2c_1234_5678_9abc_u64;
        for family in [
            F2b4c2Family::Null,
            F2b4c2Family::Null20,
            F2b4c2Family::Markov50,
            F2b4c2Family::Markov20,
        ] {
            let a = f2b4c2_data(family, stream, NoiseRate::Zero, 641);
            let b = f2b4c2_data(family, stream, NoiseRate::Zero, 641);
            let teacher = data(stream, Task::XorXorXor, NoiseRate::Zero, 641);
            assert_eq!(a.blocks[0].targets, b.blocks[0].targets);
            assert_eq!(a.blocks[0].inputs, teacher.blocks[0].inputs);
            assert_ne!(a.blocks[0].targets, teacher.blocks[0].targets);
            // Targets do not depend on the input task at all.
            assert_eq!(
                f2b4c2_targets(family, stream, 641),
                Some(a.blocks[0].targets.clone())
            );
        }
        // Teacher families keep the C12h labels exactly.
        let xor = f2b4c2_data(F2b4c2Family::Xor, stream, NoiseRate::TwoIn5, 300);
        assert_eq!(
            xor.blocks[0].targets,
            data(stream, Task::XorXorXor, NoiseRate::TwoIn5, 300).blocks[0].targets
        );
    }

    #[test]
    fn f2b4c2_markov_families_match_their_declared_chains() {
        let mut ones = [0_u64; 2];
        let mut stays = [0_u64; 2];
        let mut total = [0_u64; 2];
        for (i, family) in [F2b4c2Family::Markov50, F2b4c2Family::Markov20]
            .into_iter()
            .enumerate()
        {
            for doc in 0..16_u64 {
                let t = f2b4c2_targets(family, 0x77 + doc, 641).unwrap();
                for pair in t.windows(2) {
                    ones[i] += u64::from(pair[1].count_ones());
                    stays[i] += u64::from((!(pair[0] ^ pair[1])).count_ones());
                    total[i] += 64;
                }
            }
        }
        let rate = |a: u64, b: u64| a as f64 / b as f64;
        // markov50: prevalence 0.5, P(same) = 0.9.
        assert!((rate(ones[0], total[0]) - 0.5).abs() < 0.02);
        assert!((rate(stays[0], total[0]) - 0.9).abs() < 0.01);
        // markov20: prevalence 0.2, P(same) = 0.8*0.95 + 0.2*0.8 = 0.92.
        assert!((rate(ones[1], total[1]) - 0.2).abs() < 0.02);
        assert!((rate(stays[1], total[1]) - 0.92).abs() < 0.01);
        // A TRAIN-fit Markov prior predicts "same as previous" on both.
        for family in [F2b4c2Family::Markov50, F2b4c2Family::Markov20] {
            let fit = f2b4c2_targets(family, 0x99, 256).unwrap();
            let prior =
                sml_core::frozen_bit_markov_prior::FrozenBitMarkovPrior::fit_train(&fit).unwrap();
            assert!(!prior.predict_one(false) && prior.predict_one(true));
        }
    }

    #[test]
    fn f2b4c2_suffix_scoring_excludes_only_the_first_label() {
        let sample = f2b4c2_data(F2b4c2Family::Xor, 0x5150, NoiseRate::Zero, 641);
        let teacher = make_multi_gate_native(WIDTH, &Task::XorXorXor.rules()).unwrap();
        let full = native_errors(&teacher, &sample).unwrap();
        let suffix = f2b4c2_suffix_errors(&teacher, &sample).unwrap();
        let first = native_errors(&teacher, &f2b4c2_first_step(&sample)).unwrap();
        assert_eq!(full, suffix + first);
        // Scoring the suffix equals scoring every step of a document whose
        // first label is replaced by the model's own prediction.
        let mut patched = sample.clone();
        patched.blocks[0].targets[0] ^= u64::MAX;
        let flipped_first = native_errors(&teacher, &f2b4c2_first_step(&patched)).unwrap();
        assert_eq!(first + flipped_first, LANES as u64);
        assert_eq!(f2b4c2_suffix_errors(&teacher, &patched).unwrap(), suffix);
    }

    #[test]
    fn f2b4c2_rejects_noise_on_null_families_and_bad_arguments() {
        let run = |a: &[&str]| run_f2b4c2(&a.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>());
        assert!(run(&["x", "--f2b4c2", "markov50", "40", "127", "32"]).is_err());
        assert!(run(&["x", "--f2b4c2", "null", "40", "127", "32"]).is_err());
        assert!(run(&["x", "--f2b4c2", "xor", "0", "83", "32"]).is_err());
        assert!(run(&["x", "--f2b4c2", "xor", "0", "127", "64"]).is_err());
        assert!(run(&["x", "--f2b4c2", "markov30", "0", "127", "32"]).is_err());
    }

    #[test]
    fn f2b4c2_dual_gate_abstains_when_only_the_constant_prior_is_beaten() {
        use sml_core::spectral_baseline_gate::BaselineSpectralGateConfig;
        use sml_core::spectral_dual_prior_gate::{
            PairedTrainDualPriorObservation, TrainOnlySpectralDualPriorGate,
        };
        use sml_core::spectral_method_gate::SpectralMethod;
        let config = BaselineSpectralGateConfig {
            minimum_examples_per_partition: 40_960,
            minimum_improvement_over_prior_ppm: 10_000,
            minimum_w3_advantage_ppm: 10_000,
            maximum_error_ppm: 490_000,
            maximum_hybrid_ns_per_example: 500_000,
            maximum_w3_ns_per_example: 1_000_000,
        };
        // A markov50-like case: a last-label rule gets ~10% error, hybrid ~12%.
        let mut gate = TrainOnlySpectralDualPriorGate::new(config).unwrap();
        for p in 0..2 {
            gate.observe_train(
                p,
                PairedTrainDualPriorObservation {
                    examples: 40_960,
                    constant_errors: 20_480,
                    markov_errors: 4_096,
                    hybrid_errors: 4_900,
                    w3_errors: None,
                    hybrid_ns: 1_000,
                    w3_ns: None,
                },
            )
            .unwrap();
        }
        let route = gate.freeze().unwrap();
        assert_eq!(route, SpectralMethod::Abstain);
        assert_eq!(
            f2b4c2_route_reason(route, [40_960; 2], [20_480; 2], [4_096; 2], [4_900; 2]),
            "abstain_hybrid_beats_constant_not_markov"
        );
    }

    #[test]
    fn f2b4_independent_biased_null_is_deterministic() {
        let stream = 0x402f_44b0_56ce_0007_u64;
        let null20 = f2b4_data(stream, Task::XorXorXor, NoiseRate::Zero, 512, true, true);
        let teacher = f2b4_data(stream, Task::XorXorXor, NoiseRate::Zero, 512, false, false);
        let replay = f2b4_data(stream, Task::XorXorXor, NoiseRate::Zero, 512, true, true);
        assert_eq!(null20.blocks[0].inputs, teacher.blocks[0].inputs);
        assert_eq!(null20.blocks[0].targets, replay.blocks[0].targets);
        assert_ne!(null20.blocks[0].targets, teacher.blocks[0].targets);
        let (ones, count) = target_ones(&null20, WIDTH).unwrap();
        assert_eq!(count, (512 - WIDTH) as u64 * LANES as u64);
        assert!(ones * 10 > count && ones * 10 < count * 3);
    }
    #[test]
    fn f2b3_fixed_chance_margin_rejects_archived_null_fluctuation() {
        use sml_core::spectral_method_gate::{
            SpectralGateConfig, SpectralMethod, TrainOnlySpectralMethodGate,
        };
        let config = SpectralGateConfig {
            minimum_examples_per_partition: 1024,
            minimum_w3_advantage_ppm: 10_000,
            maximum_hybrid_error_ppm: 490_000,
            maximum_w3_error_ppm: 490_000,
            maximum_hybrid_ns_per_example: 500_000,
            maximum_w3_ns_per_example: 1_000_000,
        };
        let mut null = TrainOnlySpectralMethodGate::new(config).unwrap();
        null.observe_train(0, 40_960, 20_435, 20_435, 10_000, 20_000)
            .unwrap();
        null.observe_train(1, 40_960, 20_412, 20_412, 10_000, 20_000)
            .unwrap();
        assert_eq!(null.freeze().unwrap(), SpectralMethod::Abstain);

        // Real 40%-noisy parity remains capable of choosing W3 if each
        // calibration half shows a strong error advantage under the same cap.
        let mut signal = TrainOnlySpectralMethodGate::new(config).unwrap();
        signal
            .observe_train(0, 40_960, 20_500, 16_500, 10_000, 20_000)
            .unwrap();
        signal
            .observe_train(1, 40_960, 20_400, 16_400, 10_000, 20_000)
            .unwrap();
        assert_eq!(signal.freeze().unwrap(), SpectralMethod::Walsh3Exhaustive);
    }
    #[test]
    fn f2b2_independent_null_control_and_grid_budget() {
        let null = f2b_data(0x1020_3040, Task::XorXorXor, NoiseRate::Zero, 256, true);
        let teacher = f2b_data(0x1020_3040, Task::XorXorXor, NoiseRate::Zero, 256, false);
        assert_eq!(null.blocks[0].inputs, teacher.blocks[0].inputs);
        assert_ne!(null.blocks[0].targets, teacher.blocks[0].targets);
        assert_eq!(
            null.blocks[0].targets,
            f2b_data(0x1020_3040, Task::XorXorXor, NoiseRate::Zero, 256, true,).blocks[0].targets
        );
        let obs = Observed::new(&teacher, grid(32));
        assert!(count_combinations(&obs).1 <= 1_000_000);
        let obs508 = Observed::new(&teacher, grid(508));
        assert!(count_combinations(&obs508).1 > 1_000_000);
    }
    #[test]
    fn fixed_grid_and_noise_stages() {
        assert_eq!(POLICY_COUNT, 1872);
        let observed = Observed::new(
            &data(19, Task::XorXorXor, NoiseRate::Zero, TRAIN_STEPS),
            grid(128),
        );
        assert_eq!(count_combinations(&observed), (7_936, 317_440));
        assert!(Task::XorXorXor
            .sources()
            .iter()
            .all(|source| observed.sources.contains(source)));
        let train = data(20, Task::XorXorXor, NoiseRate::Zero, TRAIN_STEPS);
        for words in WORD_BUDGETS {
            assert_eq!(
                Observed::new(&prefix(&train, WIDTH + words), grid(128))
                    .p
                    .len(),
                words
            );
        }
    }
    #[test]
    fn noise_rate_and_wilson_are_valid() {
        assert!((NoiseRate::OneIn5.eta() - 0.2).abs() < 1e-12);
        for rate in NoiseRate::ALL {
            let eta = rate.eta();
            let rho = (1.0 - 2.0 * eta).powi(2);
            assert!(rho >= 0.04 - 1e-10);
        }
        assert!((wilson(8, 8).0 - 0.6755924).abs() < 1e-4);
        assert!(wilson(0, 8).1 > 0.3);
    }
    #[test]
    fn clean_gauss_solve_noisy_is_never_invoked() {
        let train = data(47, Task::XorXorXor, NoiseRate::Zero, TRAIN_STEPS);
        let o = Observed::new(&train, grid(128));
        let solved = solve_gauss(&o).unwrap();
        assert_eq!(
            triplet(&o, [solved[0], solved[1], solved[2]]),
            Task::XorXorXor.sources()
        );
    }
    #[test]
    fn extreme_matrix_census_and_theory_windows() {
        let mut policies = 0usize;
        let mut datasets = 0usize;
        for task in TASKS {
            for index in 0..SEEDS {
                for rate in NoiseRate::ALL {
                    let budgets = scheduled_words(task, rate, index);
                    assert_eq!(budgets.len(), if index < CORE_SEEDS { 10 } else { 3 });
                    datasets += 1;
                    for &words in budgets {
                        assert!(WORD_BUDGETS.contains(&words));
                        policies += 2;
                        if rate == NoiseRate::Zero {
                            policies += 1;
                        }
                    }
                }
            }
        }
        assert_eq!(datasets, TEST_STREAMS);
        assert_eq!(datasets, 128);
        assert_eq!(policies, POLICY_COUNT);
        assert_eq!(policies, 1872);
        assert!((theory_nstar(Task::XorXorXor, NoiseRate::OneIn5) - 206.18).abs() < 0.2);
        assert!((theory_nstar(Task::AndXorXor, NoiseRate::TwoIn5) - 66806.0).abs() < 1.0);
    }

    #[test]
    fn low_word_sketch_is_total_without_teacher_oracle() {
        let train = data(19, Task::XorXorXor, NoiseRate::TwoIn5, TRAIN_STEPS);
        for words in [1usize, 2, 4] {
            let observed = Observed::new(&prefix(&train, WIDTH + words), grid(128));
            assert_eq!(observed.p.len(), words);
            let (candidates, stats) = rank_sketch_triplets(&observed);
            assert!(stats.pair_probes > 0);
            assert!(candidates.len() <= TOP_TRIPLES);
        }
    }
}

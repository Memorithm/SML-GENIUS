//! Delayed-XOR campaign harness for the CSP / V888-BOOL consumer track.
//!
//! Task: `y[t] = a[t-d] XOR b[t]` on a fixed recurrent graph. Bit `a[t]` drives
//! input port A and bit `b[t]` drives input port B at tick `t`; a bounded
//! readout sees only the current state of at most [`READOUT_BITS`] nodes. No
//! input history reaches the readout, recurrence is frozen, and every episode
//! starts from a reset state.
//!
//! Required controls (see `docs/V888_BOOL_COORDINATION.md`):
//! 1. exact sequential logic: an explicit `d`-bit shift register feeding the
//!    same readouts (checks labels, washout and readout fitting);
//! 2. no reservoir: readouts over `[a[t], b[t]]` only;
//! 3. topology-matched graphs: the caller runs the same protocol on the
//!    matched control arms of the same source case.
//!
//! Dynamics rails are kept separate, with the DYN-REF1 semantics of
//! `Memorithm/scirust` (`scripts/v888_dyn01/recurrent.rs`): unit weight and
//! delay one on every directed pair, synchronous updates.
//! - Boolean affine: `s'[i] = ext[i] XOR parity(s[p] for p in pred(i))`;
//! - Boolean parity/AND: affine plus `s[p0] AND s[p1]` for the first two
//!   predecessors in canonical source order;
//! - integer event: `v' = trunc(v / 2) + arrivals + 2 * ext`, clipped once to
//!   `[-64, 64]`, spike and reset to zero at `v' >= 2`;
//! - simplified LIF: `v' = 0.5 v + arrivals + 1.5 ext`, spike and reset at
//!   `v' >= 1.5`.
//!
//! All weights, signs, thresholds and delays are declared model parameters.
//! Contact multiplicity is not read. Nothing here is a biological claim, a
//! topology-advantage claim or a model-promotion request; null and negative
//! results are valid outcomes.

use crate::elastic_ngram_paged_sha::sha256;
use crate::v888_handoff::{DelayedXorProtocol, V888ContractError};
use core::fmt;

pub const PROTOCOL_ID: &str = "sml.v888-delayed-xor/v1";
/// Frozen delay grid.
pub const DELAYS: [usize; 6] = [1, 2, 3, 4, 6, 8];
/// Frozen training / held-out episode seeds (disjoint).
pub const TRAIN_SEEDS: [u64; 8] = [1, 2, 3, 4, 5, 6, 7, 8];
pub const TEST_SEEDS: [u64; 8] = [1001, 1002, 1003, 1004, 1005, 1006, 1007, 1008];
pub const EPISODE_TICKS: usize = 256;
/// Ticks discarded at the start of each episode; must cover the largest delay.
pub const WASHOUT: usize = 16;
/// Bounded readout width (state bits, bias excluded).
pub const READOUT_BITS: usize = 64;
/// Seed of the deterministic, arm-independent readout node ranking.
pub const FEATURE_SEED: u64 = 0x5638_3838_584f_5231;
pub const RIDGE_LAMBDA: f64 = 1e-3;
pub const MAX_NODES: usize = 4096;
pub const MAX_EDGES: usize = 1_000_000;

pub const INTEGER_DIVISOR: i64 = 2;
pub const INTEGER_THRESHOLD: i64 = 2;
pub const INTEGER_CAP: i64 = 64;
pub const INTEGER_DRIVE: i64 = 2;
pub const LIF_LEAK: f64 = 0.5;
pub const LIF_THRESHOLD: f64 = 1.5;
pub const LIF_DRIVE: f64 = 1.5;

pub const PROTOCOL_ID_V2: &str = "sml.v888-delayed-xor/v2";
/// v2: short trials from a reset state; the label is read at the last tick only.
pub const V2_TRIAL_TICKS: usize = 12;
pub const V2_TRAIN_TRIALS: u64 = 1024;
pub const V2_TEST_SEED_BASE: u64 = 100_000;

pub const PROTOCOL_ID_V3: &str = "sml.v888-delayed-xor/v3";
/// v3: longer trials so that long delays fit; label read at the last tick.
pub const V3_TRIAL_TICKS: usize = 32;
pub const V3_DELAYS: [usize; 7] = [1, 2, 4, 8, 12, 16, 24];
/// v3 readout budgets: prefixes of the port-distance readout order.
pub const V3_BUDGETS: [usize; 5] = [4, 8, 16, 32, 64];
pub const V3_TRIALS: u64 = 1024;
pub const V3_TRAIN_SEED_BASE: u64 = 300_000;
pub const V3_TEST_SEED_BASE: u64 = 400_000;
/// v3 quadratic kernel ridge: `k(u, v) = (1 + <u, v> / K)^2` on `+-1` bits.
pub const V3_KERNEL_LAMBDA: f64 = 0.1;

/// Frozen protocol version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Version {
    /// 8 + 8 episodes of 256 ticks, washout 16, every tick sampled,
    /// seed-ranked readout nodes.
    V1,
    /// 1024 + 1024 trials of 12 ticks from reset, last tick sampled,
    /// readout nodes ranked by directed hop distance from the input ports.
    V2,
    /// 1024 + 1024 trials of 32 ticks from reset, delays up to 24, readout
    /// budgets 4..64, GF(2) affine and quadratic-kernel ridge readouts.
    V3,
}

/// How the bounded readout nodes are chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadoutPolicy {
    /// R, then all other nodes by `splitmix64(id ^ FEATURE_SEED)`.
    SeedRank,
    /// R, A, B, then the other nodes by (min directed hop distance from A or
    /// B, unreachable last; then `splitmix64(id ^ FEATURE_SEED)`).
    PortDistance,
}

/// Concrete parameters of one protocol version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Params {
    pub id: &'static str,
    pub episode_ticks: usize,
    /// First sampled tick of each episode.
    pub first_sample: usize,
    pub train_seeds: Vec<u64>,
    pub test_seeds: Vec<u64>,
    pub readout: ReadoutPolicy,
    pub delays: Vec<usize>,
    /// Readout budgets (prefix lengths of the readout order) for reservoirs.
    pub budgets: Vec<usize>,
    pub readouts: Vec<Readout>,
}

impl Version {
    #[must_use]
    pub fn params(self) -> Params {
        match self {
            Self::V1 => Params {
                id: PROTOCOL_ID,
                episode_ticks: EPISODE_TICKS,
                first_sample: WASHOUT,
                train_seeds: TRAIN_SEEDS.to_vec(),
                test_seeds: TEST_SEEDS.to_vec(),
                readout: ReadoutPolicy::SeedRank,
                delays: DELAYS.to_vec(),
                budgets: vec![READOUT_BITS],
                readouts: vec![Readout::Gf2Affine, Readout::RidgeThreshold],
            },
            Self::V2 => Params {
                id: PROTOCOL_ID_V2,
                episode_ticks: V2_TRIAL_TICKS,
                first_sample: V2_TRIAL_TICKS - 1,
                train_seeds: (1..=V2_TRAIN_TRIALS).collect(),
                test_seeds: (1..=V2_TRAIN_TRIALS)
                    .map(|k| V2_TEST_SEED_BASE + k)
                    .collect(),
                readout: ReadoutPolicy::PortDistance,
                delays: DELAYS.to_vec(),
                budgets: vec![READOUT_BITS],
                readouts: vec![Readout::Gf2Affine, Readout::RidgeThreshold],
            },
            Self::V3 => Params {
                id: PROTOCOL_ID_V3,
                episode_ticks: V3_TRIAL_TICKS,
                first_sample: V3_TRIAL_TICKS - 1,
                train_seeds: (1..=V3_TRIALS).map(|k| V3_TRAIN_SEED_BASE + k).collect(),
                test_seeds: (1..=V3_TRIALS).map(|k| V3_TEST_SEED_BASE + k).collect(),
                readout: ReadoutPolicy::PortDistance,
                delays: V3_DELAYS.to_vec(),
                budgets: V3_BUDGETS.to_vec(),
                readouts: vec![Readout::Gf2Affine, Readout::KernelQuadratic],
            },
        }
    }

    /// Canonical frozen protocol text; its SHA-256 is printed with results.
    #[must_use]
    pub fn text(self) -> String {
        match self {
            Self::V1 => protocol_text(),
            Self::V2 => format!(
                "protocol={PROTOCOL_ID_V2}\ndelays={DELAYS:?}\ntrain_trials=1..={V2_TRAIN_TRIALS}\n\
                 test_trials={}..={}\ntrial_ticks={V2_TRIAL_TICKS}\nreset=before_every_trial\n\
                 sampled_tick=last\nreadout_bits={READOUT_BITS}\n\
                 readout_policy=R,A,B,then_min_directed_hop_distance_from_A_or_B,unreachable_last,\
                 tie_splitmix64(id^{FEATURE_SEED:#018x})\nridge_lambda={RIDGE_LAMBDA:e}\n\
                 integer=div{INTEGER_DIVISOR},thr{INTEGER_THRESHOLD},cap{INTEGER_CAP},\
                 drive{INTEGER_DRIVE}\nlif=leak{LIF_LEAK},thr{LIF_THRESHOLD},drive{LIF_DRIVE}\n\
                 weights=unit\ndelay_per_pair=1\ninputs=a->A,b->B,iid_bernoulli_half\n\
                 span_diagnostic=affine_rail,horizon=trial_ticks\n",
                V2_TEST_SEED_BASE + 1,
                V2_TEST_SEED_BASE + V2_TRAIN_TRIALS
            ),
            Self::V3 => format!(
                "protocol={PROTOCOL_ID_V3}\ndelays={V3_DELAYS:?}\n\
                 train_trials={}..={}\ntest_trials={}..={}\ntrial_ticks={V3_TRIAL_TICKS}\n\
                 reset=before_every_trial\nsampled_tick=last\nreadout_budgets={V3_BUDGETS:?}\n\
                 readout_policy=R,A,B,then_min_directed_hop_distance_from_A_or_B,unreachable_last,\
                 tie_splitmix64(id^{FEATURE_SEED:#018x}),budget=prefix\n\
                 readouts=gf2_affine,kernel_quadratic(k=(1+<u,v>/K)^2,u=2x-1,y=+-1,\
                 lambda={V3_KERNEL_LAMBDA:e},sign)\n\
                 integer=div{INTEGER_DIVISOR},thr{INTEGER_THRESHOLD},cap{INTEGER_CAP},\
                 drive{INTEGER_DRIVE}\nlif=leak{LIF_LEAK},thr{LIF_THRESHOLD},drive{LIF_DRIVE}\n\
                 weights=unit\ndelay_per_pair=1\ninputs=a->A,b->B,iid_bernoulli_half\n\
                 controls=shift_register(delays),no_reservoir,matched_arms\n\
                 span_diagnostic=affine_rail,horizon=trial_ticks,per_budget\n",
                V3_TRAIN_SEED_BASE + 1,
                V3_TRAIN_SEED_BASE + V3_TRIALS,
                V3_TEST_SEED_BASE + 1,
                V3_TEST_SEED_BASE + V3_TRIALS
            ),
        }
    }

    #[must_use]
    pub fn sha256_hex(self) -> String {
        hex(&sha256(self.text().as_bytes()))
    }
}

/// Protocol record checked by the existing fail-closed validator.
pub const fn protocol() -> DelayedXorProtocol {
    DelayedXorProtocol {
        delay_steps: DELAYS[DELAYS.len() - 1] as u32,
        bounded_readout_bits: READOUT_BITS as u32,
        fixed_recurrence: true,
        exact_sequential_logic_control: true,
        no_reservoir_control: true,
        topology_matched_control: true,
        simplified_lif_rail: true,
        integer_event_rail: true,
        boolean_recurrent_rail: true,
        hidden_input_history: false,
        cross_trial_state_leakage: false,
    }
}

/// Canonical text of the frozen protocol; its SHA-256 is emitted with results.
pub fn protocol_text() -> String {
    format!(
        "protocol={PROTOCOL_ID}\ndelays={DELAYS:?}\ntrain_seeds={TRAIN_SEEDS:?}\n\
         test_seeds={TEST_SEEDS:?}\nepisode_ticks={EPISODE_TICKS}\nwashout={WASHOUT}\n\
         readout_bits={READOUT_BITS}\nfeature_seed={FEATURE_SEED:#018x}\n\
         ridge_lambda={RIDGE_LAMBDA:e}\ninteger=div{INTEGER_DIVISOR},thr{INTEGER_THRESHOLD},\
         cap{INTEGER_CAP},drive{INTEGER_DRIVE}\nlif=leak{LIF_LEAK},thr{LIF_THRESHOLD},\
         drive{LIF_DRIVE}\nweights=unit\ndelay_per_pair=1\ninputs=a->A,b->B,iid_bernoulli_half\n"
    )
}

pub fn protocol_sha256_hex() -> String {
    hex(&sha256(protocol_text().as_bytes()))
}

#[must_use]
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum XorError {
    Parse(&'static str),
    Graph(&'static str),
    Protocol(V888ContractError),
    Readout(&'static str),
}

impl fmt::Display for XorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for XorError {}

fn field<T: core::str::FromStr>(s: &str) -> Result<T, XorError> {
    if s.is_empty() || s.trim() != s || (s.len() > 1 && s.starts_with('0')) {
        return Err(XorError::Parse("non-canonical integer field"));
    }
    s.parse()
        .map_err(|_| XorError::Parse("invalid integer field"))
}

/// `index \t root_id \t group` rows, dense indices, strictly increasing IDs.
pub fn parse_nodes(text: &str) -> Result<Vec<u64>, XorError> {
    let mut ids: Vec<u64> = Vec::new();
    for line in text.lines() {
        if ids.len() >= MAX_NODES {
            return Err(XorError::Parse("node count exceeds bound"));
        }
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() != 3 || field::<usize>(f[0])? != ids.len() {
            return Err(XorError::Parse("invalid node row"));
        }
        let id = field::<u64>(f[1])?;
        field::<u32>(f[2])?;
        if id == 0 || ids.last().is_some_and(|&p| p >= id) {
            return Err(XorError::Parse("node ids must be non-zero and increasing"));
        }
        ids.push(id);
    }
    if ids.len() < 3 {
        return Err(XorError::Parse("at least three nodes required"));
    }
    Ok(ids)
}

/// `source \t target` rows, strictly increasing, no self pair.
pub fn parse_edges(text: &str, nodes: usize) -> Result<Vec<(u32, u32)>, XorError> {
    let mut edges: Vec<(u32, u32)> = Vec::new();
    for line in text.lines() {
        if edges.len() >= MAX_EDGES {
            return Err(XorError::Parse("edge count exceeds bound"));
        }
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() != 2 {
            return Err(XorError::Parse("invalid edge row"));
        }
        let (s, t) = (field::<u32>(f[0])?, field::<u32>(f[1])?);
        if s as usize >= nodes || t as usize >= nodes || s == t {
            return Err(XorError::Parse("invalid edge endpoint"));
        }
        if edges.last().is_some_and(|&p| p >= (s, t)) {
            return Err(XorError::Parse("duplicate or unordered edge"));
        }
        edges.push((s, t));
    }
    Ok(edges)
}

/// BOOL-0.2a `ports.tsv`: exactly the rows `input_a \t A`, `input_b \t B`,
/// `readout \t R` (the original, pre-declared ports).
pub fn parse_original_ports(text: &str, nodes: usize) -> Result<[usize; 3], XorError> {
    let names = ["input_a", "input_b", "readout"];
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() != names.len() {
        return Err(XorError::Parse("ports.tsv must have exactly three rows"));
    }
    let mut p = [0_usize; 3];
    for (k, (line, name)) in lines.iter().zip(names).enumerate() {
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() != 2 || f[0] != name {
            return Err(XorError::Parse("invalid port row"));
        }
        p[k] = field(f[1])?;
    }
    if p.iter().any(|&v| v >= nodes) || p[0] == p[1] || p[0] == p[2] || p[1] == p[2] {
        return Err(XorError::Parse("ports must be distinct valid indices"));
    }
    Ok(p)
}

/// Fixed recurrent graph stored as an incoming (gather) CSR.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XorGraph {
    ids: Vec<u64>,
    offsets: Vec<usize>,
    preds: Vec<u32>,
    ports: [usize; 3],
}

impl XorGraph {
    pub fn new(ids: Vec<u64>, edges: &[(u32, u32)], ports: [usize; 3]) -> Result<Self, XorError> {
        let n = ids.len();
        if !(3..=MAX_NODES).contains(&n) || edges.len() > MAX_EDGES {
            return Err(XorError::Graph("graph size out of bounds"));
        }
        if ports.iter().any(|&p| p >= n)
            || ports[0] == ports[1]
            || ports[0] == ports[2]
            || ports[1] == ports[2]
        {
            return Err(XorError::Graph("invalid ports"));
        }
        let mut seen = std::collections::BTreeSet::new();
        let mut indegree = vec![0_usize; n];
        for &(s, t) in edges {
            if s as usize >= n || t as usize >= n || s == t || !seen.insert((s, t)) {
                return Err(XorError::Graph("invalid or duplicate edge"));
            }
            indegree[t as usize] += 1;
        }
        let mut offsets = vec![0_usize; n + 1];
        for i in 0..n {
            offsets[i + 1] = offsets[i] + indegree[i];
        }
        let mut fill = offsets.clone();
        let mut preds = vec![0_u32; edges.len()];
        // `seen` iterates in (source, target) order, so every predecessor list
        // is in canonical increasing source order.
        for &(s, t) in &seen {
            preds[fill[t as usize]] = s;
            fill[t as usize] += 1;
        }
        Ok(Self {
            ids,
            offsets,
            preds,
            ports,
        })
    }

    #[must_use]
    pub fn nodes(&self) -> usize {
        self.ids.len()
    }

    #[must_use]
    pub fn edges(&self) -> usize {
        self.preds.len()
    }

    #[must_use]
    pub const fn ports(&self) -> [usize; 3] {
        self.ports
    }

    /// Incoming neighbours of `node` (sorted indices).
    #[must_use]
    pub fn predecessors(&self, node: usize) -> &[u32] {
        &self.preds[self.offsets[node]..self.offsets[node + 1]]
    }

    /// Readout nodes: port R first, then the remaining nodes ranked by
    /// `splitmix64(root_id XOR FEATURE_SEED)`, truncated to [`READOUT_BITS`].
    /// Depends only on the shared node table, so matched arms read the same nodes.
    #[must_use]
    pub fn readout_nodes(&self) -> Vec<usize> {
        let r = self.ports[2];
        let mut rest: Vec<usize> = (0..self.nodes()).filter(|&i| i != r).collect();
        rest.sort_by_key(|&i| (splitmix64(self.ids[i] ^ FEATURE_SEED), i));
        let mut nodes = vec![r];
        nodes.extend(rest.into_iter().take(READOUT_BITS - 1));
        nodes
    }

    /// v2 readout nodes: R, A, B, then the other nodes ordered by the minimum
    /// directed hop distance from A or B (unreachable last), ties broken by
    /// the same seed rank as v1; truncated to [`READOUT_BITS`]. The rule is
    /// the same for every arm, the selected nodes follow each arm's edges.
    #[must_use]
    pub fn readout_nodes_by_port_distance(&self) -> Vec<usize> {
        let n = self.nodes();
        let [a, b, r] = self.ports;
        let mut succ = vec![Vec::new(); n];
        for t in 0..n {
            for &s in self.predecessors(t) {
                succ[s as usize].push(t);
            }
        }
        let mut dist = vec![usize::MAX; n];
        let mut queue = std::collections::VecDeque::from([a, b]);
        dist[a] = 0;
        dist[b] = 0;
        while let Some(u) = queue.pop_front() {
            for &v in &succ[u] {
                if dist[v] == usize::MAX {
                    dist[v] = dist[u] + 1;
                    queue.push_back(v);
                }
            }
        }
        let mut rest: Vec<usize> = (0..n).filter(|&i| i != a && i != b && i != r).collect();
        rest.sort_by_key(|&i| (dist[i], splitmix64(self.ids[i] ^ FEATURE_SEED), i));
        let mut nodes = vec![r, a, b];
        nodes.extend(rest.into_iter().take(READOUT_BITS - 3));
        nodes
    }

    #[must_use]
    pub fn readout_for(&self, policy: ReadoutPolicy) -> Vec<usize> {
        match policy {
            ReadoutPolicy::SeedRank => self.readout_nodes(),
            ReadoutPolicy::PortDistance => self.readout_nodes_by_port_distance(),
        }
    }
}

#[must_use]
pub const fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

/// Deterministic iid Bernoulli(1/2) input stream.
#[must_use]
pub fn input_bits(seed: u64, stream: u64, len: usize) -> Vec<bool> {
    (0..len as u64)
        .map(|t| splitmix64(splitmix64(seed ^ stream.rotate_left(32)) ^ t) & 1 == 1)
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rail {
    BooleanAffine,
    BooleanParityAnd,
    IntegerEvent,
    Lif,
}

impl Rail {
    pub const ALL: [Self; 4] = [
        Self::BooleanAffine,
        Self::BooleanParityAnd,
        Self::IntegerEvent,
        Self::Lif,
    ];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::BooleanAffine => "boolean_affine",
            Self::BooleanParityAnd => "boolean_parity_and",
            Self::IntegerEvent => "integer_event",
            Self::Lif => "lif",
        }
    }
}

/// Exact work and resource counters for one reservoir.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Accounting {
    pub ticks: u64,
    pub edge_visits: u64,
    /// Arrivals of an active presynaptic bit/spike on a directed pair.
    pub arriving_events: u64,
    /// Node-ticks with an active output bit/spike.
    pub active_node_ticks: u64,
    pub clipped: u64,
    /// Direct state payload bytes (spikes, next, numeric potentials).
    pub state_bytes: u64,
}

/// Frozen recurrent reservoir; state is never carried across episodes.
pub struct Reservoir<'g> {
    graph: &'g XorGraph,
    rail: Rail,
    spikes: Vec<u8>,
    next: Vec<u8>,
    ivolt: Vec<i64>,
    fvolt: Vec<f64>,
    pub accounting: Accounting,
}

impl<'g> Reservoir<'g> {
    #[must_use]
    pub fn new(graph: &'g XorGraph, rail: Rail) -> Self {
        let n = graph.nodes();
        Self {
            graph,
            rail,
            spikes: vec![0; n],
            next: vec![0; n],
            ivolt: vec![0; n],
            fvolt: vec![0.0; n],
            accounting: Accounting {
                state_bytes: (n * (1 + 1 + 8 + 8)) as u64,
                ..Accounting::default()
            },
        }
    }

    /// Clear all activity; parameters and cumulative counters are kept.
    pub fn reset(&mut self) {
        self.spikes.fill(0);
        self.next.fill(0);
        self.ivolt.fill(0);
        self.fvolt.fill(0.0);
    }

    #[must_use]
    pub fn state(&self) -> &[u8] {
        &self.spikes
    }

    /// One synchronous tick with external bits on ports A and B.
    pub fn step(&mut self, a: bool, b: bool) {
        let [pa, pb, _] = self.graph.ports;
        let mut acc = self.accounting;
        for i in 0..self.graph.nodes() {
            let ext = u8::from((i == pa && a) || (i == pb && b));
            let preds = self.graph.predecessors(i);
            let mut arrivals = 0_u32;
            for &p in preds {
                arrivals += u32::from(self.spikes[p as usize]);
            }
            acc.edge_visits += preds.len() as u64;
            acc.arriving_events += u64::from(arrivals);
            let out = match self.rail {
                Rail::BooleanAffine => ext ^ (arrivals & 1) as u8,
                Rail::BooleanParityAnd => {
                    let and = if preds.len() >= 2 {
                        self.spikes[preds[0] as usize] & self.spikes[preds[1] as usize]
                    } else {
                        0
                    };
                    ext ^ (arrivals & 1) as u8 ^ and
                }
                Rail::IntegerEvent => {
                    let raw = self.ivolt[i] / INTEGER_DIVISOR
                        + i64::from(arrivals)
                        + i64::from(ext) * INTEGER_DRIVE;
                    let v = raw.clamp(-INTEGER_CAP, INTEGER_CAP);
                    acc.clipped += u64::from(v != raw);
                    if v >= INTEGER_THRESHOLD {
                        self.ivolt[i] = 0;
                        1
                    } else {
                        self.ivolt[i] = v;
                        0
                    }
                }
                Rail::Lif => {
                    let v =
                        LIF_LEAK * self.fvolt[i] + f64::from(arrivals) + f64::from(ext) * LIF_DRIVE;
                    if v >= LIF_THRESHOLD {
                        self.fvolt[i] = 0.0;
                        1
                    } else {
                        self.fvolt[i] = v;
                        0
                    }
                }
            };
            self.next[i] = out;
            acc.active_node_ticks += u64::from(out);
        }
        core::mem::swap(&mut self.spikes, &mut self.next);
        acc.ticks += 1;
        self.accounting = acc;
    }
}

/// Feature rows (bit-packed, bias at bit 0) plus per-delay labels.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Dataset {
    pub width: usize,
    pub rows: Vec<Vec<u64>>,
    /// `labels[k][row]` for the k-th delay of the protocol.
    pub labels: Vec<Vec<bool>>,
}

impl Dataset {
    fn new(width: usize, delays: usize) -> Self {
        Self {
            width,
            rows: Vec::new(),
            labels: vec![Vec::new(); delays],
        }
    }

    /// Keep the bias and the first `budget` features only.
    #[must_use]
    pub fn truncated(&self, budget: usize) -> Self {
        let budget = budget.min(self.width);
        let words = (budget + 1).div_ceil(64);
        let rows = self
            .rows
            .iter()
            .map(|r| {
                let mut row = r[..words].to_vec();
                let keep = (budget + 1) % 64;
                if keep != 0 {
                    row[words - 1] &= (1_u64 << keep) - 1;
                }
                row
            })
            .collect();
        Self {
            width: budget,
            rows,
            labels: self.labels.clone(),
        }
    }

    fn push(
        &mut self,
        features: impl Iterator<Item = bool>,
        a: &[bool],
        b: &[bool],
        t: usize,
        delays: &[usize],
    ) {
        let mut row = vec![0_u64; (self.width + 1).div_ceil(64)];
        row[0] = 1;
        let mut count = 0;
        for (k, bit) in features.enumerate() {
            if bit {
                row[(k + 1) / 64] |= 1 << ((k + 1) % 64);
            }
            count += 1;
        }
        debug_assert_eq!(count, self.width);
        self.rows.push(row);
        for (k, &d) in delays.iter().enumerate() {
            self.labels[k].push(a[t - d] ^ b[t]);
        }
    }

    fn bit(row: &[u64], col: usize) -> bool {
        row[col / 64] >> (col % 64) & 1 == 1
    }
}

/// Which feature source feeds the readouts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Reservoir(Rail),
    /// Control 1: explicit `d`-bit shift register, features `[b[t], a[t-d]]`
    /// for every delay of the grid (one feature per delay plus `b[t]`).
    ShiftRegister,
    /// Control 2: `[a[t], b[t]]` only.
    NoReservoir,
}

impl Source {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Reservoir(rail) => rail.name(),
            Self::ShiftRegister => "control_shift_register",
            Self::NoReservoir => "control_no_reservoir",
        }
    }
}

/// Collect features for the given episode seeds. Each episode starts from a
/// reset reservoir; features are read from the current state only.
pub fn collect(
    graph: &XorGraph,
    source: Source,
    seeds: &[u64],
    params: &Params,
) -> (Dataset, Accounting) {
    let mut readout = graph.readout_for(params.readout);
    readout.truncate(params.budgets.iter().copied().max().unwrap_or(READOUT_BITS));
    let delays = &params.delays;
    let width = match source {
        Source::Reservoir(_) => readout.len(),
        Source::ShiftRegister => delays.len() + 1,
        Source::NoReservoir => 2,
    };
    let mut data = Dataset::new(width, delays.len());
    let mut reservoir = match source {
        Source::Reservoir(rail) => Some(Reservoir::new(graph, rail)),
        _ => None,
    };
    for &seed in seeds {
        let a = input_bits(seed, 0xA, params.episode_ticks);
        let b = input_bits(seed, 0xB, params.episode_ticks);
        if let Some(r) = reservoir.as_mut() {
            r.reset();
        }
        for t in 0..params.episode_ticks {
            if let Some(r) = reservoir.as_mut() {
                r.step(a[t], b[t]);
            }
            if t < params.first_sample {
                continue;
            }
            match (source, reservoir.as_ref()) {
                (Source::Reservoir(_), Some(r)) => {
                    let s = r.state();
                    data.push(readout.iter().map(|&i| s[i] == 1), &a, &b, t, delays);
                }
                (Source::ShiftRegister, _) => {
                    let feats: Vec<bool> = core::iter::once(b[t])
                        .chain(delays.iter().map(|&d| a[t - d]))
                        .collect();
                    data.push(feats.into_iter(), &a, &b, t, delays);
                }
                _ => data.push([a[t], b[t]].into_iter(), &a, &b, t, delays),
            }
        }
    }
    let accounting = reservoir.map(|r| r.accounting).unwrap_or_default();
    (data, accounting)
}

/// GF(2) affine readout fitted by greedy incremental elimination: training
/// rows are added in order and a row inconsistent with the rows already
/// accepted is skipped and counted. Free variables are zero.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gf2Readout {
    pub weights: Vec<u64>,
    pub conflicts: usize,
    pub rank: usize,
}

pub fn fit_gf2(rows: &[Vec<u64>], labels: &[bool], width: usize) -> Result<Gf2Readout, XorError> {
    if rows.len() != labels.len() || rows.is_empty() {
        return Err(XorError::Readout("empty or mismatched training set"));
    }
    let cols = width + 1;
    let words = cols.div_ceil(64);
    let mut basis: Vec<(usize, Vec<u64>, bool)> = Vec::new();
    let mut conflicts = 0;
    for (row, &label) in rows.iter().zip(labels) {
        let mut r = row.clone();
        let mut y = label;
        for (pivot, b, by) in &basis {
            if Dataset::bit(&r, *pivot) {
                for (x, w) in r.iter_mut().zip(b) {
                    *x ^= w;
                }
                y ^= *by;
            }
        }
        match (0..cols).find(|&c| Dataset::bit(&r, c)) {
            Some(pivot) => basis.push((pivot, r, y)),
            None if y => conflicts += 1,
            None => {}
        }
    }
    let mut weights = vec![0_u64; words];
    for (pivot, row, y) in basis.iter().rev() {
        let mut v = *y;
        for c in 0..cols {
            if c != *pivot && Dataset::bit(row, c) && Dataset::bit(&weights, c) {
                v = !v;
            }
        }
        if v {
            weights[pivot / 64] |= 1 << (pivot % 64);
        }
    }
    Ok(Gf2Readout {
        weights,
        conflicts,
        rank: basis.len(),
    })
}

impl Gf2Readout {
    #[must_use]
    pub fn predict(&self, row: &[u64]) -> bool {
        row.iter()
            .zip(&self.weights)
            .map(|(x, w)| (x & w).count_ones())
            .sum::<u32>()
            & 1
            == 1
    }
}

/// Ridge-regression readout on `{0,1}` features with bias, thresholded at 1/2.
pub fn fit_ridge(rows: &[Vec<u64>], labels: &[bool], width: usize) -> Result<Vec<f64>, XorError> {
    if rows.len() != labels.len() || rows.is_empty() {
        return Err(XorError::Readout("empty or mismatched training set"));
    }
    let m = width + 1;
    let mut gram = vec![0.0_f64; m * m];
    let mut rhs = vec![0.0_f64; m];
    let mut active = Vec::with_capacity(m);
    for (row, &y) in rows.iter().zip(labels) {
        active.clear();
        active.extend((0..m).filter(|&c| Dataset::bit(row, c)));
        for &i in &active {
            if y {
                rhs[i] += 1.0;
            }
            for &j in &active {
                gram[i * m + j] += 1.0;
            }
        }
    }
    for i in 0..m {
        gram[i * m + i] += RIDGE_LAMBDA;
    }
    // Cholesky, lower triangle in place.
    for j in 0..m {
        let mut d = gram[j * m + j];
        for k in 0..j {
            d -= gram[j * m + k] * gram[j * m + k];
        }
        if d <= 0.0 || !d.is_finite() {
            return Err(XorError::Readout("ridge system not positive definite"));
        }
        let d = d.sqrt();
        gram[j * m + j] = d;
        for i in (j + 1)..m {
            let mut s = gram[i * m + j];
            for k in 0..j {
                s -= gram[i * m + k] * gram[j * m + k];
            }
            gram[i * m + j] = s / d;
        }
    }
    let mut z = rhs;
    for i in 0..m {
        for k in 0..i {
            z[i] -= gram[i * m + k] * z[k];
        }
        z[i] /= gram[i * m + i];
    }
    for i in (0..m).rev() {
        for k in (i + 1)..m {
            z[i] -= gram[k * m + i] * z[k];
        }
        z[i] /= gram[i * m + i];
    }
    Ok(z)
}

#[must_use]
pub fn predict_ridge(weights: &[f64], row: &[u64]) -> bool {
    let score: f64 = (0..weights.len())
        .filter(|&c| Dataset::bit(row, c))
        .map(|c| weights[c])
        .sum();
    score >= 0.5
}

/// In-place Cholesky of a symmetric positive definite `m x m` matrix
/// (lower triangle), then solve for each right-hand side in `rhs`.
pub(crate) fn cholesky_solve(
    gram: &mut [f64],
    m: usize,
    rhs: &mut [Vec<f64>],
) -> Result<(), XorError> {
    for j in 0..m {
        let mut d = gram[j * m + j];
        for k in 0..j {
            d -= gram[j * m + k] * gram[j * m + k];
        }
        if d <= 0.0 || !d.is_finite() {
            return Err(XorError::Readout("kernel system not positive definite"));
        }
        let d = d.sqrt();
        gram[j * m + j] = d;
        for i in (j + 1)..m {
            let (row_i, row_j) = (&gram[i * m..i * m + j], &gram[j * m..j * m + j]);
            let dot: f64 = row_i.iter().zip(row_j).map(|(x, y)| x * y).sum();
            gram[i * m + j] = (gram[i * m + j] - dot) / d;
        }
    }
    for z in rhs.iter_mut() {
        for i in 0..m {
            let dot: f64 = (0..i).map(|k| gram[i * m + k] * z[k]).sum();
            z[i] = (z[i] - dot) / gram[i * m + i];
        }
        for i in (0..m).rev() {
            let dot: f64 = ((i + 1)..m).map(|k| gram[k * m + i] * z[k]).sum();
            z[i] = (z[i] - dot) / gram[i * m + i];
        }
    }
    Ok(())
}

/// Number of equal feature bits (bias excluded) of two rows of `width` features.
fn agreements(x: &[u64], y: &[u64], width: usize) -> u32 {
    let mut diff = 0;
    for (k, (a, b)) in x.iter().zip(y).enumerate() {
        let mut w = a ^ b;
        if k == 0 {
            w &= !1;
        }
        diff += w.count_ones();
    }
    width as u32 - diff
}

/// Quadratic-kernel ridge readout (v3), fitted jointly for every delay.
///
/// Features `x` in `{0,1}^K` map to `u = 2x - 1`; the kernel
/// `k(u, v) = (1 + <u, v> / K)^2` spans all constant, linear and pairwise
/// product terms, so `a XOR b` is representable whenever both bits are
/// readable. Labels are `+-1`, prediction is the sign of the dual score.
#[derive(Debug, Clone, PartialEq)]
pub struct KernelReadout {
    width: usize,
    train: Vec<Vec<u64>>,
    /// `alpha[k]` per delay.
    pub alpha: Vec<Vec<f64>>,
}

fn quad_kernel(x: &[u64], y: &[u64], width: usize) -> f64 {
    if width == 0 {
        return 1.0;
    }
    let dot = 2.0 * f64::from(agreements(x, y, width)) - width as f64;
    let v = 1.0 + dot / width as f64;
    v * v
}

pub fn fit_kernel(data: &Dataset) -> Result<KernelReadout, XorError> {
    let n = data.rows.len();
    if n == 0 || data.labels.iter().any(|l| l.len() != n) {
        return Err(XorError::Readout("empty or mismatched training set"));
    }
    let mut gram = vec![0.0_f64; n * n];
    for i in 0..n {
        for j in 0..=i {
            let k = quad_kernel(&data.rows[i], &data.rows[j], data.width);
            gram[i * n + j] = k;
            gram[j * n + i] = k;
        }
        gram[i * n + i] += V3_KERNEL_LAMBDA;
    }
    let mut alpha: Vec<Vec<f64>> = data
        .labels
        .iter()
        .map(|l| l.iter().map(|&y| if y { 1.0 } else { -1.0 }).collect())
        .collect();
    cholesky_solve(&mut gram, n, &mut alpha)?;
    Ok(KernelReadout {
        width: data.width,
        train: data.rows.clone(),
        alpha,
    })
}

impl KernelReadout {
    /// Predictions for every delay on one row.
    #[must_use]
    pub fn predict(&self, row: &[u64]) -> Vec<bool> {
        let ks: Vec<f64> = self
            .train
            .iter()
            .map(|t| quad_kernel(t, row, self.width))
            .collect();
        self.alpha
            .iter()
            .map(|a| a.iter().zip(&ks).map(|(x, k)| x * k).sum::<f64>() >= 0.0)
            .collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Readout {
    Gf2Affine,
    RidgeThreshold,
    /// v3 only: quadratic-kernel ridge ([`KernelReadout`]).
    KernelQuadratic,
}

impl Readout {
    pub const ALL: [Self; 2] = [Self::Gf2Affine, Self::RidgeThreshold];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Gf2Affine => "gf2_affine",
            Self::RidgeThreshold => "ridge_threshold",
            Self::KernelQuadratic => "kernel_quadratic",
        }
    }
}

/// One held-out measurement. Accuracy is `test_correct / test_total`; chance is 1/2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct XorScore {
    pub source: Source,
    pub readout: Readout,
    pub delay: usize,
    pub train_correct: usize,
    pub train_total: usize,
    pub test_correct: usize,
    pub test_total: usize,
    /// GF(2) only: skipped inconsistent training rows and accepted rank.
    pub gf2_conflicts: usize,
    pub gf2_rank: usize,
    /// Number of readout features used (reservoir budget, or control width).
    pub budget: usize,
}

/// Run the frozen protocol for one feature source on one graph.
pub fn evaluate(graph: &XorGraph, source: Source) -> Result<(Vec<XorScore>, Accounting), XorError> {
    evaluate_version(graph, source, Version::V1)
}

/// Run one frozen protocol version for one feature source on one graph.
pub fn evaluate_version(
    graph: &XorGraph,
    source: Source,
    version: Version,
) -> Result<(Vec<XorScore>, Accounting), XorError> {
    protocol().validate().map_err(XorError::Protocol)?;
    let params = version.params();
    let max_delay = params.delays.iter().copied().max().unwrap_or(0);
    if params.first_sample < max_delay || params.first_sample >= params.episode_ticks {
        return Err(XorError::Readout(
            "first sampled tick does not cover the largest delay",
        ));
    }
    let (train_all, mut acc) = collect(graph, source, &params.train_seeds, &params);
    let (test_all, test_acc) = collect(graph, source, &params.test_seeds, &params);
    acc.ticks += test_acc.ticks;
    acc.edge_visits += test_acc.edge_visits;
    acc.arriving_events += test_acc.arriving_events;
    acc.active_node_ticks += test_acc.active_node_ticks;
    acc.clipped += test_acc.clipped;
    let budgets: Vec<usize> = match source {
        Source::Reservoir(_) => params.budgets.clone(),
        _ => vec![train_all.width],
    };
    let mut scores = Vec::new();
    for budget in budgets {
        let (train, test) = if budget >= train_all.width {
            (train_all.clone(), test_all.clone())
        } else {
            (train_all.truncated(budget), test_all.truncated(budget))
        };
        let kernel = if params.readouts.contains(&Readout::KernelQuadratic) {
            let r = fit_kernel(&train)?;
            let preds = |d: &Dataset| d.rows.iter().map(|row| r.predict(row)).collect::<Vec<_>>();
            Some((preds(&train), preds(&test)))
        } else {
            None
        };
        for (k, &delay) in params.delays.iter().enumerate() {
            for &readout in &params.readouts {
                let count = |data: &Dataset, predict: &dyn Fn(&[u64]) -> bool| {
                    data.rows
                        .iter()
                        .zip(&data.labels[k])
                        .filter(|(row, &y)| predict(row) == y)
                        .count()
                };
                let (train_correct, test_correct, conflicts, rank) = match readout {
                    Readout::Gf2Affine => {
                        let r = fit_gf2(&train.rows, &train.labels[k], train.width)?;
                        let p = |row: &[u64]| r.predict(row);
                        (count(&train, &p), count(&test, &p), r.conflicts, r.rank)
                    }
                    Readout::RidgeThreshold => {
                        let w = fit_ridge(&train.rows, &train.labels[k], train.width)?;
                        let p = |row: &[u64]| predict_ridge(&w, row);
                        (count(&train, &p), count(&test, &p), 0, 0)
                    }
                    Readout::KernelQuadratic => {
                        let (tr, te) =
                            kernel.as_ref().ok_or(XorError::Readout("kernel missing"))?;
                        let hits = |p: &[Vec<bool>], d: &Dataset| {
                            p.iter()
                                .zip(&d.labels[k])
                                .filter(|(q, &y)| q[k] == y)
                                .count()
                        };
                        (hits(tr, &train), hits(te, &test), 0, 0)
                    }
                };
                scores.push(XorScore {
                    source,
                    readout,
                    delay,
                    train_correct,
                    train_total: train.rows.len(),
                    test_correct,
                    test_total: test.rows.len(),
                    gf2_conflicts: conflicts,
                    gf2_rank: rank,
                    budget: train.width,
                });
            }
        }
    }
    Ok((scores, acc))
}

/// Exact GF(2) span diagnostic for the Boolean affine rail.
///
/// From the zero state, the affine rail makes every node bit an exact GF(2)
/// linear form over the input history `a[0..T)`, `b[0..T)`. This propagates
/// those forms symbolically for `EPISODE_TICKS` ticks and asks, at the last
/// tick `t`, whether `a[t-d] XOR b[t]` (and `a[t-d]`, `b[t]` alone) lie in the
/// span of the readout nodes' forms. It separates readout capacity / graph
/// mixing from readout fitting; it is not a learned result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AffineSpanReport {
    /// Rank of the readout forms.
    pub rank: usize,
    /// `b[t]` in span.
    pub b_now: bool,
    /// Per protocol delay: (`a[t-d]` in span, `a[t-d] XOR b[t]` in span).
    pub delays: Vec<(bool, bool)>,
}

#[must_use]
pub fn affine_span(graph: &XorGraph) -> AffineSpanReport {
    affine_span_version(graph, Version::V1)
}

/// [`affine_span`] for a given protocol version (its trial length and
/// readout policy).
#[must_use]
pub fn affine_span_version(graph: &XorGraph, version: Version) -> AffineSpanReport {
    let budget = version
        .params()
        .budgets
        .iter()
        .copied()
        .max()
        .unwrap_or(READOUT_BITS);
    affine_span_budgets(graph, version, &[budget]).remove(0).1
}

/// Exact span report for each readout budget (prefix of the readout order).
#[must_use]
pub fn affine_span_budgets(
    graph: &XorGraph,
    version: Version,
    budgets: &[usize],
) -> Vec<(usize, AffineSpanReport)> {
    let params = version.params();
    let horizon = params.episode_ticks;
    let words = (2 * horizon).div_ceil(64);
    let n = graph.nodes();
    let [pa, pb, _] = graph.ports;
    let mut forms = vec![0_u64; n * words];
    let mut next = vec![0_u64; n * words];
    let set = |v: &mut [u64], bit: usize| v[bit / 64] ^= 1 << (bit % 64);
    for tick in 0..horizon {
        for i in 0..n {
            let row = &mut next[i * words..(i + 1) * words];
            row.fill(0);
            for &p in graph.predecessors(i) {
                let src = &forms[p as usize * words..(p as usize + 1) * words];
                for (x, y) in row.iter_mut().zip(src) {
                    *x ^= y;
                }
            }
            if i == pa {
                set(row, tick);
            }
            if i == pb {
                set(row, horizon + tick);
            }
        }
        core::mem::swap(&mut forms, &mut next);
    }
    // Reduced basis of readout forms (pivot = lowest set bit).
    let mut basis: Vec<(usize, Vec<u64>)> = Vec::new();
    let reduce = |basis: &[(usize, Vec<u64>)], mut v: Vec<u64>| {
        for (pivot, b) in basis {
            if v[pivot / 64] >> (pivot % 64) & 1 == 1 {
                for (x, y) in v.iter_mut().zip(b) {
                    *x ^= y;
                }
            }
        }
        v
    };
    let t = horizon - 1;
    let in_span = |basis: &[(usize, Vec<u64>)], bits: &[usize]| {
        let mut v = vec![0_u64; words];
        for &b in bits {
            set(&mut v, b);
        }
        reduce(basis, v).iter().all(|&w| w == 0)
    };
    let order = graph.readout_for(params.readout);
    let mut out = Vec::new();
    let mut used = 0;
    let mut sorted: Vec<usize> = budgets.to_vec();
    sorted.sort_unstable();
    for budget in sorted {
        while used < budget.min(order.len()) {
            let node = order[used];
            used += 1;
            let v = reduce(&basis, forms[node * words..(node + 1) * words].to_vec());
            if let Some(pivot) = (0..2 * horizon).find(|&c| v[c / 64] >> (c % 64) & 1 == 1) {
                basis.push((pivot, v));
            }
        }
        out.push((
            budget,
            AffineSpanReport {
                rank: basis.len(),
                b_now: in_span(&basis, &[horizon + t]),
                delays: params
                    .delays
                    .iter()
                    .map(|&d| {
                        (
                            in_span(&basis, &[t - d]),
                            in_span(&basis, &[t - d, horizon + t]),
                        )
                    })
                    .collect(),
            },
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A, B, then an 8-node chain A -> c1 -> ... -> c8 = R.
    fn chain() -> XorGraph {
        let ids: Vec<u64> = (1..=10).collect();
        let mut edges = vec![(0_u32, 2_u32)];
        for k in 2..9 {
            edges.push((k, k + 1));
        }
        XorGraph::new(ids, &edges, [0, 1, 9]).unwrap()
    }

    fn acc(scores: &[XorScore], readout: Readout, delay: usize) -> f64 {
        let s = scores
            .iter()
            .find(|s| s.readout == readout && s.delay == delay)
            .unwrap();
        s.test_correct as f64 / s.test_total as f64
    }

    #[test]
    fn protocol_is_admissible_and_hash_is_stable() {
        assert_eq!(protocol().validate(), Ok(()));
        assert_eq!(protocol_sha256_hex(), protocol_sha256_hex());
        assert_eq!(protocol_sha256_hex().len(), 64);
        assert!(TRAIN_SEEDS.iter().all(|s| !TEST_SEEDS.contains(s)));
    }

    #[test]
    fn affine_chain_solves_every_delay_with_gf2_readout() {
        let (scores, acc_) = evaluate(&chain(), Source::Reservoir(Rail::BooleanAffine)).unwrap();
        for d in DELAYS {
            assert_eq!(acc(&scores, Readout::Gf2Affine, d), 1.0, "delay {d}");
        }
        assert_eq!(acc_.ticks, (EPISODE_TICKS * 16) as u64);
        assert_eq!(acc_.edge_visits, acc_.ticks * 8);
    }

    #[test]
    fn shift_register_control_is_exact_and_no_reservoir_is_at_chance() {
        let g = chain();
        let (shift, _) = evaluate(&g, Source::ShiftRegister).unwrap();
        let (none, _) = evaluate(&g, Source::NoReservoir).unwrap();
        for d in DELAYS {
            assert_eq!(acc(&shift, Readout::Gf2Affine, d), 1.0);
            let n = acc(&none, Readout::Gf2Affine, d);
            assert!((0.40..0.60).contains(&n), "no-reservoir delay {d}: {n}");
            let r = acc(&none, Readout::RidgeThreshold, d);
            assert!(
                (0.40..0.60).contains(&r),
                "no-reservoir ridge delay {d}: {r}"
            );
        }
    }

    #[test]
    fn graph_without_memory_path_stays_near_chance() {
        // Chain reversed: nothing reaches from A to the chain.
        let ids: Vec<u64> = (1..=10).collect();
        let edges: Vec<(u32, u32)> = (2..9).map(|k| (k + 1, k)).collect();
        let g = XorGraph::new(ids, &edges, [0, 1, 9]).unwrap();
        let (scores, _) = evaluate(&g, Source::Reservoir(Rail::BooleanAffine)).unwrap();
        for d in DELAYS {
            assert!(acc(&scores, Readout::Gf2Affine, d) < 0.6);
        }
    }

    #[test]
    fn reset_removes_cross_episode_state() {
        let g = chain();
        for rail in Rail::ALL {
            let mut used = Reservoir::new(&g, rail);
            for t in 0..50 {
                used.step(t % 3 == 0, t % 2 == 0);
            }
            used.reset();
            let mut fresh = Reservoir::new(&g, rail);
            for t in 0..40 {
                used.step(t % 5 == 0, t % 7 == 0);
                fresh.step(t % 5 == 0, t % 7 == 0);
                assert_eq!(used.state(), fresh.state(), "{rail:?} tick {t}");
            }
        }
    }

    #[test]
    fn rails_follow_declared_update_rules() {
        // Node 2 has predecessors 0 (A) and 1 (B).
        let ids = vec![10, 20, 30];
        let g = XorGraph::new(ids, &[(0, 2), (1, 2)], [0, 1, 2]).unwrap();
        let run = |rail| {
            let mut r = Reservoir::new(&g, rail);
            r.step(true, true);
            r.step(false, false);
            r.state()[2]
        };
        assert_eq!(run(Rail::BooleanAffine), 0); // 1 xor 1
        assert_eq!(run(Rail::BooleanParityAnd), 1); // parity 0 xor AND 1
        assert_eq!(run(Rail::IntegerEvent), 1); // two arrivals reach threshold 2
        assert_eq!(run(Rail::Lif), 1); // 2.0 >= 1.5
        let single = |rail| {
            let mut r = Reservoir::new(&g, rail);
            r.step(true, false);
            r.step(false, false);
            r.state()[2]
        };
        assert_eq!(single(Rail::IntegerEvent), 0); // one arrival: 1 < 2
        assert_eq!(single(Rail::Lif), 0); // 1.0 < 1.5
        assert_eq!(single(Rail::BooleanAffine), 1);
    }

    #[test]
    fn evaluation_is_deterministic() {
        let g = chain();
        for rail in Rail::ALL {
            assert_eq!(
                evaluate(&g, Source::Reservoir(rail)).unwrap(),
                evaluate(&g, Source::Reservoir(rail)).unwrap()
            );
        }
    }

    #[test]
    fn readout_nodes_are_bounded_and_arm_independent() {
        let ids: Vec<u64> = (1..=200).map(|i| i * 7).collect();
        let a = XorGraph::new(ids.clone(), &[(0, 5)], [0, 1, 2]).unwrap();
        let b = XorGraph::new(ids, &[(3, 4), (4, 9)], [0, 1, 2]).unwrap();
        assert_eq!(a.readout_nodes().len(), READOUT_BITS);
        assert_eq!(a.readout_nodes()[0], 2);
        assert_eq!(a.readout_nodes(), b.readout_nodes());
    }

    #[test]
    fn gf2_fit_counts_conflicts_and_ridge_learns_linear_target() {
        // Same feature row with both labels: one conflict.
        let rows = vec![vec![0b11_u64], vec![0b11_u64], vec![0b01_u64]];
        let r = fit_gf2(&rows, &[true, false, false], 1).unwrap();
        assert_eq!(r.conflicts, 1);
        assert!(r.predict(&[0b11]));
        assert!(!r.predict(&[0b01]));
        let w = fit_ridge(&rows[1..], &[true, false], 1).unwrap();
        assert!(predict_ridge(&w, &[0b11]));
        assert!(!predict_ridge(&w, &[0b01]));
    }

    #[test]
    fn parsers_reject_malformed_inputs() {
        assert!(parse_nodes("0\t5\t0\n1\t7\t0\n2\t9\t1\n").is_ok());
        assert!(parse_nodes("0\t5\t0\n1\t5\t0\n2\t9\t1\n").is_err());
        assert!(parse_nodes("0\t5\t0\n2\t7\t0\n3\t9\t1\n").is_err());
        assert!(parse_nodes("0\t05\t0\n1\t7\t0\n2\t9\t1\n").is_err());
        assert_eq!(
            parse_edges("0\t1\n1\t2\n", 3).unwrap(),
            vec![(0, 1), (1, 2)]
        );
        assert!(parse_edges("1\t2\n0\t1\n", 3).is_err());
        assert!(parse_edges("1\t1\n", 3).is_err());
        assert!(parse_edges("0\t3\n", 3).is_err());
        assert_eq!(
            parse_original_ports("input_a\t0\ninput_b\t1\nreadout\t2\n", 3).unwrap(),
            [0, 1, 2]
        );
        assert!(parse_original_ports("input_a\t0\ninput_b\t0\nreadout\t2\n", 3).is_err());
        assert!(parse_original_ports("input_b\t0\ninput_a\t1\nreadout\t2\n", 3).is_err());
        assert!(parse_original_ports("0\t1\t2\n", 3).is_err());
        assert!(XorGraph::new(vec![1, 2, 3], &[(0, 1), (0, 1)], [0, 1, 2]).is_err());
    }

    #[test]
    fn affine_span_matches_the_chain_and_the_reversed_chain() {
        let r = affine_span(&chain());
        assert!(r.b_now);
        assert!(r.delays.iter().all(|&(a, x)| a && x));
        assert_eq!(r.rank, 10);
        let ids: Vec<u64> = (1..=10).collect();
        let edges: Vec<(u32, u32)> = (2..9).map(|k| (k + 1, k)).collect();
        let dead = affine_span(&XorGraph::new(ids, &edges, [0, 1, 9]).unwrap());
        assert!(dead.b_now);
        assert!(dead.delays.iter().all(|&(a, x)| !a && !x));
        // Short chain: only delays up to its length are representable.
        let ids: Vec<u64> = (1..=10).collect();
        let short = XorGraph::new(ids, &[(0, 2), (2, 3), (3, 4)], [0, 1, 9]).unwrap();
        let s = affine_span(&short);
        for (k, &d) in DELAYS.iter().enumerate() {
            assert_eq!(s.delays[k].1, d <= 3, "delay {d}");
        }
    }

    #[test]
    fn v1_protocol_text_is_unchanged_and_v2_is_distinct() {
        assert_eq!(Version::V1.text(), protocol_text());
        assert_eq!(Version::V1.sha256_hex(), protocol_sha256_hex());
        assert_ne!(Version::V2.sha256_hex(), Version::V1.sha256_hex());
        let p = Version::V2.params();
        assert_eq!(p.train_seeds.len(), 1024);
        assert!(p.train_seeds.iter().all(|s| !p.test_seeds.contains(s)));
    }

    #[test]
    fn port_distance_readout_orders_by_hops_from_inputs() {
        // 0=A, 1=B, 2=R; chain A -> 3 -> 4 -> 5, B -> 6; 7.. unreachable.
        let ids: Vec<u64> = (1..=80).collect();
        let edges = [(0, 3), (1, 6), (3, 4), (4, 5)];
        let g = XorGraph::new(ids, &edges, [0, 1, 2]).unwrap();
        let r = g.readout_nodes_by_port_distance();
        assert_eq!(r.len(), READOUT_BITS);
        assert_eq!(&r[..3], &[2, 0, 1]);
        let mut first: Vec<usize> = r[3..5].to_vec();
        first.sort_unstable();
        assert_eq!(first, vec![3, 6]);
        assert_eq!(r[5], 4);
        assert_eq!(r[6], 5);
    }

    #[test]
    fn v2_chain_is_representable_and_solved() {
        let g = chain();
        let span = affine_span_version(&g, Version::V2);
        assert!(span.b_now && span.delays.iter().all(|&(a, x)| a && x));
        let (scores, acc_) =
            evaluate_version(&g, Source::Reservoir(Rail::BooleanAffine), Version::V2).unwrap();
        for d in DELAYS {
            assert_eq!(acc(&scores, Readout::Gf2Affine, d), 1.0, "delay {d}");
        }
        assert_eq!(acc_.ticks, 2048 * V2_TRIAL_TICKS as u64);
        let (none, _) = evaluate_version(&g, Source::NoReservoir, Version::V2).unwrap();
        for d in DELAYS {
            let n = acc(&none, Readout::Gf2Affine, d);
            assert!((0.43..0.57).contains(&n), "no-reservoir v2 delay {d}: {n}");
        }
    }

    #[test]
    fn v3_protocol_is_distinct_and_v1_v2_unchanged() {
        assert_eq!(
            Version::V1.sha256_hex(),
            "5ea23395e345ecdef0368b423dce6707713c710ccb7dbe06a9f3851ec5cf290c"
        );
        assert_eq!(
            Version::V2.sha256_hex(),
            "6f829a661363233c02d88486f723f11805574e0cffe527884665fc041d00e7b5"
        );
        let p = Version::V3.params();
        assert_ne!(Version::V3.sha256_hex(), Version::V2.sha256_hex());
        assert!(p.first_sample >= *p.delays.iter().max().unwrap());
        assert!(p.train_seeds.iter().all(|s| !p.test_seeds.contains(s)));
        assert_eq!(p.train_seeds.len(), 1024);
    }

    #[test]
    fn truncated_dataset_keeps_bias_and_prefix() {
        let mut d = Dataset::new(70, 1);
        let a = [true; 4];
        let b = [false; 4];
        d.push((0..70).map(|_| true), &a, &b, 3, &[1]);
        let t = d.truncated(5);
        assert_eq!(t.width, 5);
        assert_eq!(t.rows[0], vec![0b11_1111]);
        assert_eq!(d.truncated(63).rows[0], vec![u64::MAX]);
        assert_eq!(d.truncated(64).rows[0].len(), 2);
    }

    #[test]
    fn kernel_readout_solves_xor_on_the_shift_register_control() {
        let g = chain();
        let (scores, _) = evaluate_version(&g, Source::ShiftRegister, Version::V3).unwrap();
        for s in scores
            .iter()
            .filter(|s| s.readout == Readout::KernelQuadratic)
        {
            let a = s.test_correct as f64 / s.test_total as f64;
            assert!(a > 0.95, "delay {}: {a}", s.delay);
        }
        let (none, _) = evaluate_version(&g, Source::NoReservoir, Version::V3).unwrap();
        for s in &none {
            let a = s.test_correct as f64 / s.test_total as f64;
            assert!(
                (0.43..0.57).contains(&a),
                "no reservoir {:?} {}: {a}",
                s.readout,
                s.delay
            );
        }
    }

    #[test]
    fn v3_span_grows_with_budget_on_a_long_chain() {
        // A -> 3 -> 4 -> ... -> 30 chain, B -> R: a[t-d] sits d-1 hops from A.
        let ids: Vec<u64> = (1..=40).collect();
        let mut edges = vec![(0_u32, 3_u32), (1, 2)];
        edges.extend((3..30).map(|k| (k, k + 1)));
        let g = XorGraph::new(ids, &edges, [0, 1, 2]).unwrap();
        let spans = affine_span_budgets(&g, Version::V3, &V3_BUDGETS);
        let delays = Version::V3.params().delays;
        for (budget, rep) in &spans {
            assert!(rep.b_now);
            for (k, &d) in delays.iter().enumerate() {
                // readout = R, A, B, then chain nodes by distance: node at hop h holds a[t-h].
                let expected = d < *budget - 2;
                assert_eq!(rep.delays[k].1, expected, "budget {budget} delay {d}");
            }
        }
    }
}

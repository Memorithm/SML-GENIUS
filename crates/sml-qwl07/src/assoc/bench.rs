//! QWL-07A6 — reproducible comparative bench for the associative memories.
//!
//! Synthetic corpora only (no user conversation data). Two disjoint splits:
//! [`Split::Development`] and [`Split::Qualification`] use different seed
//! domains, so a qualification corpus can never be generated from a
//! development seed. Every arm parameter is frozen in [`ArmSpec`] *before*
//! any run: nothing is tuned on either split. Results always carry their
//! split label; a development result is never an independent result.
//!
//! Query categories (each with its own expected answer):
//!
//! * `fresh` — newly written association;
//! * `context` — same key, other context (must return that context's value);
//! * `rewritten` — association overwritten later (must return the new value;
//!   returning the old one is counted as `stale`);
//! * `untouched` — association written before the rewrites and never changed
//!   (retention after rewriting);
//! * `distractor` — key differing by one byte from a stored key, never stored
//!   itself (any value returned is a false memory);
//! * `absent` — never-stored key (any value returned is a false memory);
//! * `retracted` — explicitly retracted association (must return nothing);
//! * `far` — association written first, followed by every other write.
//!
//! Metrics: exact accuracy, wrong values, stale values, false memories,
//! misses, write rejections/evictions, storage bits, memory traffic counters,
//! wall-time per operation, read latency p50/p99, and the bytes a prompt
//! needs (memory restitution block vs. full-context baseline). Token counts
//! are NOT measured: no Qwen4 tokenizer is in the loop.

use std::time::Instant;

use sml_core::{elastic_ngram_paged_sha::sha256, memory::ReplacementPolicy};

use super::{
    delta::DeltaAssociativeMemory,
    exact::{ExactAssociativeMemory, ExactWrite},
    hierarchy::{prompt_block, HierarchicalMemory, HierarchyPolicy, SourceId},
    reference::{exhaustive_lookup, ConventionalMap, LogEvent},
};
use crate::codec::{mix64, ContextId, SplitMix64};

/// Corpus split. The seed domain differs per split.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Split {
    Development,
    Qualification,
}

impl Split {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Development => "dev",
            Self::Qualification => "qual",
        }
    }

    const fn domain(self) -> u64 {
        match self {
            Self::Development => 0x4445_5600_0000_0000,
            Self::Qualification => 0x5155_414C_0000_0000,
        }
    }
}

/// Query category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Category {
    Fresh,
    Context,
    Rewritten,
    Untouched,
    Distractor,
    Absent,
    Retracted,
    Far,
}

impl Category {
    pub const ALL: [Self; 8] = [
        Self::Fresh,
        Self::Context,
        Self::Rewritten,
        Self::Untouched,
        Self::Distractor,
        Self::Absent,
        Self::Retracted,
        Self::Far,
    ];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Fresh => "fresh",
            Self::Context => "context",
            Self::Rewritten => "rewritten",
            Self::Untouched => "untouched",
            Self::Distractor => "distractor",
            Self::Absent => "absent",
            Self::Retracted => "retracted",
            Self::Far => "far",
        }
    }
}

/// One write-side operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    Write {
        context: ContextId,
        key: Vec<u8>,
        value: Vec<u8>,
    },
    Retract {
        context: ContextId,
        key: Vec<u8>,
    },
}

/// One query with its expected answer and, for rewrites, the stale value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query {
    pub category: Category,
    pub context: ContextId,
    pub key: Vec<u8>,
    pub expected: Option<Vec<u8>>,
    pub stale: Option<Vec<u8>>,
}

/// Generated corpus.
#[derive(Debug, Clone)]
pub struct Corpus {
    pub split: Split,
    pub seed: u64,
    pub facts: usize,
    pub ops: Vec<Op>,
    pub queries: Vec<Query>,
}

const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";

fn word(rng: &mut SplitMix64, len: usize) -> Vec<u8> {
    (0..len)
        .map(|_| ALPHABET[rng.below(ALPHABET.len() as u64) as usize])
        .collect()
}

impl Corpus {
    /// Builds a corpus of `facts` base associations in context 0, plus
    /// context twins, rewrites, retractions, distractors and absent probes.
    #[must_use]
    pub fn generate(split: Split, seed: u64, facts: usize) -> Self {
        let facts = facts.max(8);
        let mut rng = SplitMix64::new(mix64(split.domain() ^ seed));
        let c0 = ContextId(0);
        let c1 = ContextId(1);
        let mut keys: Vec<Vec<u8>> = Vec::with_capacity(facts);
        while keys.len() < facts {
            let mut k = b"k:".to_vec();
            k.extend(word(&mut rng, 10));
            if !keys.contains(&k) {
                keys.push(k);
            }
        }
        let values: Vec<Vec<u8>> = (0..facts).map(|_| word(&mut rng, 12)).collect();
        let mut ops = Vec::new();
        let mut queries = Vec::new();
        for (k, v) in keys.iter().zip(&values) {
            ops.push(Op::Write {
                context: c0,
                key: k.clone(),
                value: v.clone(),
            });
        }
        // Context twins: 1/8 of keys also written in context 1 with new values.
        let twins = facts / 8;
        let mut twin_values = Vec::new();
        for k in keys.iter().take(twins) {
            let v = word(&mut rng, 12);
            ops.push(Op::Write {
                context: c1,
                key: k.clone(),
                value: v.clone(),
            });
            twin_values.push(v);
        }
        // Rewrites: keys [twins, twins + facts/4) get new values.
        let rewrite_end = twins + facts / 4;
        let mut new_values = Vec::new();
        for k in &keys[twins..rewrite_end] {
            let v = word(&mut rng, 12);
            ops.push(Op::Write {
                context: c0,
                key: k.clone(),
                value: v.clone(),
            });
            new_values.push(v);
        }
        // Retractions: next facts/16 keys.
        let retract_end = rewrite_end + facts / 16;
        for k in &keys[rewrite_end..retract_end] {
            ops.push(Op::Retract {
                context: c0,
                key: k.clone(),
            });
        }
        // Fresh: a final block of facts/8 new keys written last.
        let mut fresh = Vec::new();
        for _ in 0..facts / 8 {
            let mut k = b"n:".to_vec();
            k.extend(word(&mut rng, 10));
            let v = word(&mut rng, 12);
            ops.push(Op::Write {
                context: c0,
                key: k.clone(),
                value: v.clone(),
            });
            fresh.push((k, v));
        }

        for (k, v) in &fresh {
            queries.push(Query {
                category: Category::Fresh,
                context: c0,
                key: k.clone(),
                expected: Some(v.clone()),
                stale: None,
            });
        }
        for (i, k) in keys.iter().take(twins).enumerate() {
            queries.push(Query {
                category: Category::Context,
                context: c1,
                key: k.clone(),
                expected: Some(twin_values[i].clone()),
                stale: Some(values[i].clone()),
            });
        }
        for (j, k) in keys[twins..rewrite_end].iter().enumerate() {
            queries.push(Query {
                category: Category::Rewritten,
                context: c0,
                key: k.clone(),
                expected: Some(new_values[j].clone()),
                stale: Some(values[twins + j].clone()),
            });
        }
        for (i, k) in keys.iter().enumerate().skip(retract_end) {
            queries.push(Query {
                category: Category::Untouched,
                context: c0,
                key: k.clone(),
                expected: Some(values[i].clone()),
                stale: None,
            });
        }
        // Far: the earliest writes (context-0 values of the first twins, never
        // changed in context 0), followed by every other write.
        for (i, k) in keys.iter().enumerate().take(twins.max(1)) {
            queries.push(Query {
                category: Category::Far,
                context: c0,
                key: k.clone(),
                expected: Some(values[i].clone()),
                stale: Some(twin_values.get(i).cloned().unwrap_or_default()),
            });
        }
        for k in &keys[rewrite_end..retract_end] {
            queries.push(Query {
                category: Category::Retracted,
                context: c0,
                key: k.clone(),
                expected: None,
                stale: None,
            });
        }
        for k in keys.iter().take(facts / 4) {
            let mut d = k.clone();
            let pos = 2 + rng.below(10) as usize;
            let mut replacement = ALPHABET[rng.below(ALPHABET.len() as u64) as usize];
            while replacement == d[pos] {
                replacement = ALPHABET[rng.below(ALPHABET.len() as u64) as usize];
            }
            d[pos] = replacement;
            if keys.contains(&d) {
                continue;
            }
            queries.push(Query {
                category: Category::Distractor,
                context: c0,
                key: d,
                expected: None,
                stale: None,
            });
        }
        for _ in 0..facts / 4 {
            let mut k = b"a:".to_vec();
            k.extend(word(&mut rng, 10));
            queries.push(Query {
                category: Category::Absent,
                context: c0,
                key: k,
                expected: None,
                stale: None,
            });
        }
        Self {
            split,
            seed,
            facts,
            ops,
            queries,
        }
    }

    /// SHA-256 over a canonical serialization: proves reproducibility and
    /// lets reports show that dev and qual corpora differ.
    #[must_use]
    pub fn fingerprint(&self) -> [u8; 32] {
        let mut buf = Vec::new();
        for op in &self.ops {
            match op {
                Op::Write {
                    context,
                    key,
                    value,
                } => {
                    buf.push(b'W');
                    buf.extend(context.0.to_le_bytes());
                    buf.extend((key.len() as u32).to_le_bytes());
                    buf.extend(key);
                    buf.extend((value.len() as u32).to_le_bytes());
                    buf.extend(value);
                }
                Op::Retract { context, key } => {
                    buf.push(b'R');
                    buf.extend(context.0.to_le_bytes());
                    buf.extend((key.len() as u32).to_le_bytes());
                    buf.extend(key);
                }
            }
        }
        for q in &self.queries {
            buf.push(b'Q');
            buf.push(q.category as u8);
            buf.extend(q.context.0.to_le_bytes());
            buf.extend((q.key.len() as u32).to_le_bytes());
            buf.extend(&q.key);
        }
        sha256(&buf)
    }

    /// Bytes of the full-context baseline: every live fact as a `key=value`
    /// line (what a prompt would carry without an external memory).
    #[must_use]
    pub fn full_context_bytes(&self) -> usize {
        let mut live: std::collections::BTreeMap<(ContextId, Vec<u8>), usize> =
            std::collections::BTreeMap::new();
        for op in &self.ops {
            match op {
                Op::Write {
                    context,
                    key,
                    value,
                } => {
                    live.insert((*context, key.clone()), key.len() + value.len() + 2);
                }
                Op::Retract { context, key } => {
                    live.remove(&(*context, key.clone()));
                }
            }
        }
        live.values().sum()
    }
}

/// Frozen arm definitions. Changing a value here is a protocol change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArmSpec {
    /// Native exact memory, capacity = `load_den / load_num * facts`, reject.
    ExactReject,
    /// Native exact memory, same capacity, replace on collision.
    ExactReplace,
    /// Native Delta-KV, fixed key width, full-rate, margin threshold 0.
    DeltaKv { key_dim: usize },
    /// C1+C2+C4 hierarchy with bounded C4 fallback.
    Hierarchy,
    /// Conventional bounded map (capacity = 2 x facts).
    Conventional,
    /// Exhaustive log scan (unbounded control).
    Exhaustive,
}

impl ArmSpec {
    pub const FROZEN: [Self; 7] = [
        Self::ExactReject,
        Self::ExactReplace,
        Self::DeltaKv { key_dim: 256 },
        Self::DeltaKv { key_dim: 1024 },
        Self::Hierarchy,
        Self::Conventional,
        Self::Exhaustive,
    ];

    #[must_use]
    pub fn label(self) -> String {
        match self {
            Self::ExactReject => "sml-exact-reject".into(),
            Self::ExactReplace => "sml-exact-replace".into(),
            Self::DeltaKv { key_dim } => format!("sml-delta-kv-d{key_dim}"),
            Self::Hierarchy => "sml-hierarchy-c1c2c4".into(),
            Self::Conventional => "conventional-map".into(),
            Self::Exhaustive => "exhaustive-scan".into(),
        }
    }
}

/// Max value bytes used by every arm.
pub const BENCH_MAX_VALUE_BYTES: usize = 16;
/// Slot capacity factor for the exact memory and the conventional map.
pub const BENCH_CAPACITY_FACTOR: usize = 2;

enum Arm {
    Exact(ExactAssociativeMemory),
    Delta(DeltaAssociativeMemory),
    Hier(Box<HierarchicalMemory<64>>),
    Conv(ConventionalMap),
    Log(Vec<LogEvent>),
}

/// Per-category counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CategoryScore {
    pub total: u64,
    pub correct: u64,
    pub wrong: u64,
    pub stale: u64,
    pub false_memory: u64,
    pub miss: u64,
}

/// Arm-level result.
#[derive(Debug, Clone, PartialEq)]
pub struct ArmResult {
    pub arm: String,
    pub split: Split,
    pub seed: u64,
    pub facts: usize,
    pub per_category: Vec<(Category, CategoryScore)>,
    pub write_rejections: u64,
    pub write_evictions: u64,
    pub storage_bits: u128,
    /// Arm-specific traffic unit (see [`ArmResult::traffic_unit`]).
    pub traffic: u64,
    pub traffic_unit: &'static str,
    pub write_ns_per_op: f64,
    pub read_ns_p50: u64,
    pub read_ns_p99: u64,
    pub prompt_bytes_memory: usize,
    pub prompt_bytes_full_context: usize,
}

impl ArmResult {
    #[must_use]
    pub fn totals(&self) -> CategoryScore {
        let mut t = CategoryScore::default();
        for (_, s) in &self.per_category {
            t.total += s.total;
            t.correct += s.correct;
            t.wrong += s.wrong;
            t.stale += s.stale;
            t.false_memory += s.false_memory;
            t.miss += s.miss;
        }
        t
    }
}

/// Runs one frozen arm on one corpus.
pub fn run_arm(spec: ArmSpec, corpus: &Corpus) -> Result<ArmResult, Box<dyn std::error::Error>> {
    let capacity = BENCH_CAPACITY_FACTOR * corpus.ops.len();
    let mut arm = match spec {
        ArmSpec::ExactReject | ArmSpec::ExactReplace => Arm::Exact(ExactAssociativeMemory::new(
            capacity,
            BENCH_MAX_VALUE_BYTES,
            if spec == ArmSpec::ExactReject {
                ReplacementPolicy::RejectCollision
            } else {
                ReplacementPolicy::ReplaceExisting
            },
        )?),
        ArmSpec::DeltaKv { key_dim } => Arm::Delta(DeltaAssociativeMemory::new(
            key_dim,
            BENCH_MAX_VALUE_BYTES,
            4096,
            0,
        )?),
        ArmSpec::Hierarchy => Arm::Hier(Box::new(HierarchicalMemory::new(HierarchyPolicy {
            active_capacity: 32,
            associative_capacity: capacity,
            max_value_bytes: BENCH_MAX_VALUE_BYTES,
            max_records: corpus.ops.len() + 1,
            c4_fallback: true,
        })?)),
        ArmSpec::Conventional => Arm::Conv(ConventionalMap::new(capacity)),
        ArmSpec::Exhaustive => Arm::Log(Vec::new()),
    };
    let mut rejections = 0;
    let mut evictions = 0;
    let started = Instant::now();
    for op in &corpus.ops {
        match (&mut arm, op) {
            (
                Arm::Exact(m),
                Op::Write {
                    context,
                    key,
                    value,
                },
            ) => match m.write(*context, key, value)? {
                ExactWrite::Rejected => rejections += 1,
                ExactWrite::Evicted => evictions += 1,
                _ => {}
            },
            (Arm::Exact(m), Op::Retract { context, key }) => {
                if m.retract(*context, key)? == ExactWrite::Rejected {
                    rejections += 1;
                }
            }
            (
                Arm::Delta(m),
                Op::Write {
                    context,
                    key,
                    value,
                },
            ) => m.write(*context, key, value)?,
            (Arm::Delta(m), Op::Retract { context, key }) => m.retract(*context, key)?,
            (
                Arm::Hier(m),
                Op::Write {
                    context,
                    key,
                    value,
                },
            ) => {
                let (_, _, collided) = m.put(*context, key, Some(value), SourceId(0), (0, 0))?;
                rejections += u64::from(collided);
            }
            (Arm::Hier(m), Op::Retract { context, key }) => {
                m.retract(*context, key, SourceId(0))?;
            }
            (
                Arm::Conv(m),
                Op::Write {
                    context,
                    key,
                    value,
                },
            ) => m.write(*context, key, value),
            (Arm::Conv(m), Op::Retract { context, key }) => m.retract(*context, key),
            (
                Arm::Log(log),
                Op::Write {
                    context,
                    key,
                    value,
                },
            ) => log.push(LogEvent {
                context: *context,
                key: key.clone(),
                value: Some(value.clone()),
            }),
            (Arm::Log(log), Op::Retract { context, key }) => log.push(LogEvent {
                context: *context,
                key: key.clone(),
                value: None,
            }),
        }
    }
    let write_ns_per_op = started.elapsed().as_nanos() as f64 / corpus.ops.len().max(1) as f64;

    let mut scores: Vec<(Category, CategoryScore)> = Category::ALL
        .iter()
        .map(|&c| (c, CategoryScore::default()))
        .collect();
    let mut latencies = Vec::with_capacity(corpus.queries.len());
    let mut scan_traffic = 0_u64;
    let mut prompt_bytes = 0_usize;
    for q in &corpus.queries {
        let t = Instant::now();
        let (got, block): (Option<Vec<u8>>, usize) = match &mut arm {
            Arm::Exact(m) => {
                let v = m.read(q.context, &q.key).value().map(<[u8]>::to_vec);
                let b = v.as_ref().map_or(0, |v| q.key.len() + v.len() + 2);
                (v, b)
            }
            Arm::Delta(m) => {
                let v = m.read(q.context, &q.key)?.value().map(<[u8]>::to_vec);
                let b = v.as_ref().map_or(0, |v| q.key.len() + v.len() + 2);
                (v, b)
            }
            Arm::Hier(m) => match m.recall(q.context, &q.key)? {
                Some(r) => {
                    let b = prompt_block(&q.key, &r).len();
                    (Some(r.value), b)
                }
                None => (None, 0),
            },
            Arm::Conv(m) => {
                let v = m.read(q.context, &q.key).map(<[u8]>::to_vec);
                let b = v.as_ref().map_or(0, |v| q.key.len() + v.len() + 2);
                (v, b)
            }
            Arm::Log(log) => {
                let (v, scanned) = exhaustive_lookup(log, q.context, &q.key);
                scan_traffic += scanned as u64;
                let v = v.map(<[u8]>::to_vec);
                let b = v.as_ref().map_or(0, |v| q.key.len() + v.len() + 2);
                (v, b)
            }
        };
        latencies.push(t.elapsed().as_nanos() as u64);
        prompt_bytes += block;
        let score = &mut scores
            .iter_mut()
            .find(|(c, _)| *c == q.category)
            .expect("category present")
            .1;
        score.total += 1;
        match (&q.expected, &got) {
            (Some(e), Some(g)) if e == g => score.correct += 1,
            (Some(_), Some(g)) if q.stale.as_ref() == Some(g) => score.stale += 1,
            (Some(_), Some(_)) => score.wrong += 1,
            (Some(_), None) => score.miss += 1,
            (None, None) => score.correct += 1,
            (None, Some(_)) => score.false_memory += 1,
        }
    }
    latencies.sort_unstable();
    let pct = |p: usize| latencies[(latencies.len() * p / 100).min(latencies.len() - 1)];
    let (storage_bits, traffic, traffic_unit) = match &arm {
        Arm::Exact(m) => (
            m.semantic_bits(),
            m.counters().memory_reads
                + m.counters().memory_writes
                + m.counters().memory_key_comparisons,
            "slot_reads+writes+key_cmp",
        ),
        Arm::Delta(m) => (
            m.semantic_bits(),
            m.counters().read_macs + m.counters().weight_updates,
            "read_macs+weight_updates",
        ),
        Arm::Hier(m) => (
            m.storage_bits(),
            m.counters().c1_comparisons + m.counters().c2_reads + m.counters().c4_scanned,
            "c1_cmp+c2_reads+c4_scanned",
        ),
        Arm::Conv(m) => (
            m.payload_bytes() as u128 * 8,
            corpus.queries.len() as u64,
            "map_lookups",
        ),
        Arm::Log(log) => (
            log.iter()
                .map(|e| (4 + e.key.len() + e.value.as_ref().map_or(0, Vec::len)) as u128 * 8)
                .sum(),
            scan_traffic,
            "events_scanned",
        ),
    };
    Ok(ArmResult {
        arm: spec.label(),
        split: corpus.split,
        seed: corpus.seed,
        facts: corpus.facts,
        per_category: scores,
        write_rejections: rejections,
        write_evictions: evictions,
        storage_bits,
        traffic,
        traffic_unit,
        write_ns_per_op,
        read_ns_p50: pct(50),
        read_ns_p99: pct(99),
        prompt_bytes_memory: prompt_bytes,
        prompt_bytes_full_context: corpus.full_context_bytes() * corpus.queries.len(),
    })
}

/// TSV header matching [`tsv_rows`].
pub const TSV_HEADER: &str =
    "split\tseed\tfacts\tarm\tcategory\ttotal\tcorrect\twrong\tstale\tfalse_memory\tmiss";

/// Per-category TSV rows.
#[must_use]
pub fn tsv_rows(r: &ArmResult) -> Vec<String> {
    let mut rows: Vec<String> = r
        .per_category
        .iter()
        .chain(std::iter::once(&(Category::Fresh, r.totals())))
        .enumerate()
        .map(|(i, (c, s))| {
            let label = if i == r.per_category.len() {
                "ALL"
            } else {
                c.label()
            };
            format!(
                "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                r.split.label(),
                r.seed,
                r.facts,
                r.arm,
                label,
                s.total,
                s.correct,
                s.wrong,
                s.stale,
                s.false_memory,
                s.miss
            )
        })
        .collect();
    rows.retain(|row| !row.ends_with("\t0\t0\t0\t0\t0\t0"));
    rows
}

/// Cost TSV header matching [`cost_row`].
pub const COST_HEADER: &str = "split\tseed\tfacts\tarm\twrite_rejections\twrite_evictions\tstorage_bits\ttraffic\ttraffic_unit\twrite_ns_per_op\tread_ns_p50\tread_ns_p99\tprompt_bytes_memory\tprompt_bytes_full_context";

#[must_use]
pub fn cost_row(r: &ArmResult) -> String {
    format!(
        "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:.0}\t{}\t{}\t{}\t{}",
        r.split.label(),
        r.seed,
        r.facts,
        r.arm,
        r.write_rejections,
        r.write_evictions,
        r.storage_bits,
        r.traffic,
        r.traffic_unit,
        r.write_ns_per_op,
        r.read_ns_p50,
        r.read_ns_p99,
        r.prompt_bytes_memory,
        r.prompt_bytes_full_context
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_are_disjoint_and_reproducible() {
        let a = Corpus::generate(Split::Development, 1, 64);
        let b = Corpus::generate(Split::Development, 1, 64);
        let q = Corpus::generate(Split::Qualification, 1, 64);
        assert_eq!(a.fingerprint(), b.fingerprint());
        assert_ne!(a.fingerprint(), q.fingerprint());
        let dev_keys: std::collections::BTreeSet<_> = a.queries.iter().map(|q| &q.key).collect();
        assert!(q.queries.iter().all(|x| !dev_keys.contains(&x.key)));
    }

    #[test]
    fn controls_are_perfect_and_exact_sml_memory_has_no_false_memory() {
        let corpus = Corpus::generate(Split::Development, 7, 128);
        for spec in [
            ArmSpec::Conventional,
            ArmSpec::Exhaustive,
            ArmSpec::Hierarchy,
        ] {
            let r = run_arm(spec, &corpus).unwrap();
            let t = r.totals();
            assert_eq!(t.correct, t.total, "{}: {t:?}", r.arm);
        }
        for spec in [ArmSpec::ExactReject, ArmSpec::ExactReplace] {
            let t = run_arm(spec, &corpus).unwrap().totals();
            assert_eq!(t.false_memory, 0);
            assert_eq!(t.wrong, 0);
        }
    }

    #[test]
    fn delta_kv_degrades_with_load_and_is_reported_not_hidden() {
        let small = run_arm(
            ArmSpec::DeltaKv { key_dim: 1024 },
            &Corpus::generate(Split::Development, 3, 32),
        )
        .unwrap()
        .totals();
        let big = run_arm(
            ArmSpec::DeltaKv { key_dim: 256 },
            &Corpus::generate(Split::Development, 3, 512),
        )
        .unwrap()
        .totals();
        let acc = |s: CategoryScore| s.correct as f64 / s.total as f64;
        assert!(acc(small) > acc(big), "{small:?} vs {big:?}");
        assert!(tsv_rows(
            &run_arm(
                ArmSpec::Exhaustive,
                &Corpus::generate(Split::Development, 3, 16)
            )
            .unwrap()
        )
        .iter()
        .any(|r| r.contains("\tALL\t")));
    }
}

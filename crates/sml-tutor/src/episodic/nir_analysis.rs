//! Journal-local NIR for immutable syntax only. A session borrows one
//! verified engine. No model, source, citation, proof or verdict is stored.
use super::{
    engine::Engine,
    roles::Parsed,
    syntax::{Node, Word, LABELS, TAGS},
};
use sml_core::tutor::hash::{Canonical, Digest};
use sml_runtime::native_exec::{
    derived::{DerivedCache, Limits, Policy, Recipe, Scope},
    Binding, OperatorId, OutputSize,
};
use std::{
    collections::{BTreeMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    sync::{Mutex, PoisonError},
    time::Instant,
};

pub const MAX_ENTRIES: usize = 4096;
const MAX_INPUT: usize = 8192;
const HOST: u64 = 8 << 20;
const LAYOUT: &str = "sml-episodic-syntax-nodes-v1";

fn ns(t: Instant) -> u64 {
    t.elapsed().as_nanos().min(u128::from(u64::MAX)) as u64
}

// A short hash is only a profiling or admission hint. It cannot authorize
// a lookup. Even a collision still requires the complete NIR recipe.
pub(super) fn hint(input: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    input.hash(&mut h);
    h.finish()
}

#[derive(Default)]
struct Sample {
    calls: u64,
    work: u64,
    bytes: usize,
    repeats: u64,
    lookup: u64,
    overflow: u64,
    seen: HashSet<u64>,
}

#[derive(Default)]
struct Stats {
    calls: u64,
    bypass: u64,
    misses: u64,
    hits: u64,
    admitted: u64,
    rejected: u64,
    pressure: u64,
    compute: u64,
    lookup: u64,
    insert: u64,
    restore: u64,
    gate: u64,
    saved_estimate: u64,
}

struct Window {
    scope: Scope,
    revisions: [Digest; 2],
    cache: DerivedCache,
    history: Vec<(u64, u64)>,
    stats: Stats,
}

pub struct Analysis<'a> {
    pub(super) engine: &'a Engine,
    profile: Option<Mutex<BTreeMap<&'static str, Sample>>>,
    window: Option<Vec<Mutex<Window>>>,
}

impl<'a> Analysis<'a> {
    /// Created only after both pins have passed the checked EPA loader.
    pub fn new(
        engine: &'a Engine,
        image: Digest,
        lessons: Digest,
        tenant: Digest,
        policy: Option<Policy>,
        entries: usize,
        profile: bool,
    ) -> Result<Self, &'static str> {
        if [image, lessons, tenant].contains(&Digest::ZERO)
            || !(1..=MAX_ENTRIES).contains(&entries)
            || (policy.is_none() && !profile)
        {
            return Err("invalid NIR analysis scope or limit");
        }
        let window = policy.map(|p| {
            // The operator reads only the pinned syntax/signature snapshot
            // and its own exact input. The mutable journal is not a dependency.
            let scope = Scope {
                tenant,
                binding: Binding {
                    model: image,
                    memory: lessons,
                },
            };
            // A bounded scan per eviction. The two policies see exactly
            // the same shards and quotas. Only one producer per shard.
            let shards = entries.div_ceil(8);
            (0..shards)
                .map(|i| {
                    let capacity = entries / shards + usize::from(i < entries % shards);
                    let mut cache = DerivedCache::new(
                        Limits {
                            host_bytes: HOST / shards as u64,
                            storage_bytes: 0,
                            max_entries: capacity,
                            read_work_per_kib: 0,
                        },
                        p,
                    );
                    cache.activate(scope);
                    Mutex::new(Window {
                        scope,
                        cache,
                        revisions: [false, true].map(|fr| {
                            let mut c = Canonical::new(LAYOUT);
                            c.u64(u64::from(fr));
                            c.finish()
                        }),
                        history: vec![(0, 0); capacity * 8],
                        stats: Stats::default(),
                    })
                })
                .collect()
        });
        Ok(Self {
            engine,
            profile: profile.then(Mutex::default),
            window,
        })
    }

    pub fn profiling(&self) -> bool {
        self.profile.is_some()
    }

    // Only shadow identities for operations that must still run. No probe
    // stores a result. Keep this instrumentation out of timed A/B runs.
    pub fn record(
        &self,
        name: &'static str,
        start: Instant,
        bytes: usize,
        key: impl FnOnce() -> u64,
    ) {
        let work = ns(start);
        if let Some(log) = &self.profile {
            let mut log = log.lock().unwrap_or_else(PoisonError::into_inner);
            let s = log.entry(name).or_default();
            s.calls += 1;
            s.work += work;
            s.bytes += bytes;
            let at = Instant::now();
            let k = key();
            if s.seen.contains(&k) {
                s.repeats += 1;
            } else if s.seen.len() < 65_536 {
                s.seen.insert(k);
            } else {
                s.overflow += 1;
            }
            s.lookup += ns(at);
        }
    }

    pub(super) fn parse(&self, text: &str, french: bool) -> Parsed {
        let engine = self.engine;
        let compute = || engine.syntax.parse(text, french, &engine.reader.senses);
        let nodes = if let Some(w) = &self.window {
            let at = Instant::now();
            let k = hint((text, french));
            let mut shard = w[(k as usize) % w.len()]
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            shard.read(text, french, k, at, compute)
        } else {
            let t = Instant::now();
            let nodes = compute();
            let size = nodes.len() * size_of::<Node>()
                + nodes.iter().map(|n| n.word.lower.len()).sum::<usize>();
            self.record("syntax", t, size, || hint((text, french)));
            nodes
        };
        Parsed::from_nodes(nodes, french, &engine.syntax, &engine.reader.kinds)
    }

    pub fn finish(self) {
        if let Some(profile) = self.profile {
            for (name, s) in profile.into_inner().unwrap_or_else(PoisonError::into_inner) {
                let t = Instant::now();
                drop(s.seen);
                let free = ns(t);
                eprintln!("NIR_PROFILE op={name} calls={} repeats={} overflow={} compute_ns={} bytes={} shadow_ns={} drop_ns={free}",
                          s.calls, s.repeats, s.overflow, s.work, s.bytes, s.lookup);
            }
        }
        if let Some(shards) = self.window {
            let mut s = Stats::default();
            let (mut entries, mut bytes, mut meta, mut displaced, mut released) =
                (0, 0, size_of::<Self>(), 0, 0);
            for lock in &shards {
                let w = lock.lock().unwrap_or_else(PoisonError::into_inner);
                entries += w.cache.len();
                bytes += w.cache.held_bytes();
                meta += w.cache.metadata_bytes()
                    + w.history.capacity() * size_of::<(u64, u64)>()
                    + size_of::<Mutex<Window>>()
                    - size_of::<DerivedCache>();
                let c = w.cache.counters();
                displaced += c.displaced;
                released += c.released;
                s.calls += w.stats.calls;
                s.bypass += w.stats.bypass;
                s.misses += w.stats.misses;
                s.hits += w.stats.hits;
                s.admitted += w.stats.admitted;
                s.rejected += w.stats.rejected;
                s.pressure += w.stats.pressure;
                s.compute += w.stats.compute;
                s.lookup += w.stats.lookup;
                s.insert += w.stats.insert;
                s.restore += w.stats.restore;
                s.gate += w.stats.gate;
                s.saved_estimate += w.stats.saved_estimate;
            }
            let t = Instant::now();
            drop(shards);
            let free = ns(t);
            eprintln!("NIR_ANALYSIS calls={} bypass={} misses={} hits={} avoided={} admitted={} rejected={} pressure={} displaced={} released={} entries={entries} payload_bytes={bytes} metadata_floor={meta} compute_ns={} gate_ns={} lookup_ns={} restore_ns={} insert_ns={} avoided_estimate_ns={} drop_ns={free} persistent=false",
                 s.calls,s.bypass,s.misses,s.hits,s.hits,s.admitted,s.rejected,s.pressure,displaced,released,s.compute,s.gate,s.lookup,s.restore,s.insert,s.saved_estimate);
        }
    }
}

fn worthwhile(recompute: u64, query: u64, publish: u64) -> bool {
    recompute > query.saturating_add(publish)
}

impl Window {
    fn recipe(&self, text: &str, french: bool) -> Recipe {
        Recipe {
            scope: self.scope,
            operator: OperatorId {
                name: LAYOUT,
                revision: self.revisions[usize::from(french)],
            },
            // The exact UTF-8 bytes are the immutable document revision.
            input: Digest::of(text.as_bytes()),
            deps: vec![],
            output: OutputSize::AtMost((text.len() * 16) as u64),
            scratch_bytes: 0,
        }
    }

    fn read(
        &mut self,
        text: &str,
        french: bool,
        k: u64,
        t: Instant,
        compute: impl FnOnce() -> Vec<Node>,
    ) -> Vec<Node> {
        let slot = ((k >> 32) as usize) % self.history.len();
        let (previous, cost) = self.history[slot];
        let s = &mut self.stats;
        s.calls += 1;
        let gate = ns(t);
        s.gate += gate;
        // First sight: no SHA, publication or cache traffic. All estimates
        // are local to this process and only control where pure work runs.
        let query_floor = s.lookup.checked_div(s.misses + s.hits).unwrap_or(0)
            + s.restore.checked_div(s.hits).unwrap_or(0);
        if previous != k || cost <= query_floor || text.len() > MAX_INPUT || text.is_empty() {
            s.bypass += 1;
            let at = Instant::now();
            let nodes = compute();
            let work = ns(at);
            s.compute += work;
            self.history[slot] = (k, work);
            return nodes;
        }
        let at = Instant::now();
        let recipe = self.recipe(text, french);
        let id = recipe.id();
        let found = self.cache.lookup(&self.scope, id);
        let lookup = ns(at);
        let s = &mut self.stats;
        s.lookup += lookup;
        if let Ok(Some(bytes)) = found {
            let at = Instant::now();
            let decoded = decode(&bytes, text);
            s.restore += ns(at);
            if let Some(nodes) = decoded {
                s.hits += 1;
                s.saved_estimate += cost;
                return nodes;
            }
        }
        s.misses += 1;
        let at = Instant::now();
        let nodes = compute();
        let work = ns(at);
        s.compute += work;
        self.history[slot] = (k, work);
        let at = Instant::now();
        let bytes = encode(&nodes).into_boxed_slice().into_vec();
        let digest = Digest::of(&bytes);
        let setup = ns(at);
        // Charge key generation, restoration and the observed mean cost of
        // publishing (including displacement). Bootstrap with a second
        // digest and declaration estimate before any publications exist.
        let query = gate + lookup + s.restore.checked_div(s.hits).unwrap_or(setup);
        let publish = s
            .insert
            .checked_div(s.admitted + s.pressure)
            .unwrap_or(setup.saturating_mul(2) + lookup)
            .max(setup);
        if nodes.is_empty()
            || !recipe.output.admits(bytes.len())
            || !worthwhile(cost.min(work), query, publish)
        {
            s.rejected += 1;
            s.gate += ns(at);
            return nodes;
        }
        let result = self
            .cache
            .declare(&[recipe])
            .and_then(|_| self.cache.reserve(&self.scope, id))
            .and_then(|ticket| self.cache.publish(ticket, bytes, digest, work));
        if result.is_ok() {
            s.admitted += 1;
        } else {
            s.pressure += 1;
        }
        s.insert += ns(at);
        nodes
    }
}

// Bounded, process-private codec. One record per nonempty word. The
// derived cache verifies publication and never persists these bytes.
fn encode(nodes: &[Node]) -> Vec<u8> {
    let mut b = Vec::with_capacity(nodes.len() * 16);
    for n in nodes {
        for v in [n.word.lo, n.word.hi, n.head, n.word.lower.len()] {
            b.extend_from_slice(&(v as u16).to_le_bytes());
        }
        b.extend([n.tag, n.label]);
        b.extend_from_slice(n.word.lower.as_bytes());
    }
    b
}

fn decode(mut b: &[u8], text: &str) -> Option<Vec<Node>> {
    let mut out = Vec::new();
    while !b.is_empty() {
        let header = b.get(..10)?;
        let read = |i: usize| usize::from(u16::from_le_bytes([header[i], header[i + 1]]));
        let (lo, hi, head, n) = (read(0), read(2), read(4), read(6));
        let (tag, label) = (header[8], header[9]);
        if lo >= hi
            || text.get(lo..hi).is_none()
            || tag as usize >= TAGS.len()
            || label as usize >= LABELS.len()
        {
            return None;
        }
        let lower = std::str::from_utf8(b.get(10..10 + n)?).ok()?.to_owned();
        out.push(Node {
            word: Word { lo, hi, lower },
            tag,
            label,
            head,
        });
        b = b.get(10 + n..)?;
    }
    (!out.is_empty() && out.iter().all(|n| n.head < out.len())).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::episodic::{
        engine::{Conversation, NliOutcome},
        inference::{Judge, BITS, CLASSES},
        kinds::Kinds,
        reader::Reader,
        signature::Signatures,
        syntax::{Syntax, Votes, ARC_BITS, ARC_ROW, TAG_BITS, TAG_ROW},
    };

    fn engine() -> Engine {
        let v = Votes {
            tag: vec![0; TAG_ROW << TAG_BITS],
            arc: vec![0; ARC_ROW << ARC_BITS],
        };
        Engine {
            reader: Reader::new(Signatures::default(), Kinds::default(), vec![0], 1.).unwrap(),
            syntax: Syntax::new([v.clone(), v], Default::default()).unwrap(),
            judge: Judge::new(vec![0; CLASSES << BITS]).unwrap(),
        }
    }

    fn session(engine: &Engine) -> Analysis<'_> {
        Analysis::new(
            engine,
            Digest::of(b"image"),
            Digest::of(b"lessons"),
            Digest::of(b"tenant"),
            Some(Policy::Recency),
            8,
            false,
        )
        .unwrap()
    }

    // Deterministic seeding exercises an actual lookup without depending on
    // wall time, machine load, scheduler granularity or compiler profile.
    fn seed(a: &Analysis, text: &str, fr: bool) {
        let nodes = a.engine.syntax.parse(text, fr, &a.engine.reader.senses);
        let b = encode(&nodes);
        assert_eq!(decode(&b, text).unwrap(), nodes);
        let mut w = a.window.as_ref().unwrap()[0].lock().unwrap();
        let r = w.recipe(text, fr);
        let id = w.cache.declare(&[r]).unwrap()[0];
        let scope = w.scope;
        let t = w.cache.reserve(&scope, id).unwrap();
        let d = Digest::of(&b);
        w.cache.publish(t, b, d, 100000).unwrap();
        let k = hint((text, fr));
        let slot = (k >> 32) as usize % w.history.len();
        w.history[slot] = (k, 100000);
    }

    #[test]
    fn exact_dependencies_not_the_journal_epoch_control_reuse() {
        let e = engine();
        let a = session(&e);
        let text = "L’élève n’est pas à Paris.";
        seed(&a, text, true);
        let original = a.parse(text, true);
        let replacement = "L’élève est à Paris.";
        a.parse(replacement, true);
        a.parse(text, false);
        a.parse(
            "This unrelated item must not invalidate French syntax.",
            false,
        );
        assert_eq!(a.parse(text, true).nodes, original.nodes);
        let w = a.window.as_ref().unwrap()[0].lock().unwrap();
        let r = w.recipe(text, true);
        assert_ne!(r.id(), w.recipe(replacement, true).id());
        assert_ne!(r.id(), w.recipe(text, false).id());
        for i in 0..4 {
            let mut other = r.clone();
            let pin = Digest::of(b"changed");
            match i {
                0 => other.scope.tenant = pin,
                1 => other.scope.binding.model = pin,
                2 => other.scope.binding.memory = pin,
                _ => other.operator.revision = pin,
            }
            assert_ne!(other.id(), r.id());
        }
        assert_eq!(w.stats.hits, 2);
        let cold = session(&e);
        cold.parse(text, true);
        assert_eq!(cold.window.unwrap()[0].lock().unwrap().stats.hits, 0);
    }

    #[test]
    fn cached_words_never_carry_over_sources_or_a_decision() {
        let e = engine();
        let a = session(&e);
        let fact = "The engine follows the pilot.";
        seed(&a, fact, false);
        for (i, p) in [
            fact,
            "The pilot follows the engine.",
            "The pilot does not follow the engine.",
            fact,
        ]
        .into_iter()
        .enumerate()
        {
            let mut direct = Conversation::new(&e);
            let mut cached = Conversation::analyzed(&a);
            direct.observe(30 + i as u64, p);
            cached.observe(30 + i as u64, p);
            assert_eq!(direct.judge_outcome(fact), cached.judge_outcome(fact));
        }
        let empty = Conversation::analyzed(&a);
        assert_eq!(empty.judge_outcome(fact), NliOutcome::Unknown);
        let mut long = Conversation::analyzed(&a);
        long.observe(
            72,
            &format!("The pilot {} engine.", "oversized ".repeat(250)),
        );
        assert_eq!(long.judge_outcome(fact), NliOutcome::Refused);
        // Whole-premise selection is invalidated by an append. Long
        // retrieval can still return exactly the same complete statement.
        let noise = "Zabruf flonid trevot. ".repeat(130);
        for before in [true, false] {
            let mut cached = Conversation::analyzed(&a);
            let mut direct = Conversation::new(&e);
            for c in [&mut cached, &mut direct] {
                if before {
                    c.observe(94, &noise);
                }
                c.observe(83, fact);
                if !before {
                    c.observe(94, &noise);
                }
            }
            assert_eq!(cached.judge_outcome(fact), direct.judge_outcome(fact));
        }
        assert!(a.window.unwrap()[0].lock().unwrap().stats.hits >= 4);
    }

    #[test]
    fn admission_requires_positive_estimated_net_work_and_well_formed_state() {
        assert!(!worthwhile(8, 3, 5));
        assert!(!worthwhile(2, 3, 5));
        assert!(worthwhile(9, 3, 5));
        assert!(!worthwhile(u64::MAX, u64::MAX, 1));
        for b in [vec![], vec![255; 10], vec![0; 9], vec![1; 10]] {
            assert!(decode(&b, "word").is_none());
        }
    }
}

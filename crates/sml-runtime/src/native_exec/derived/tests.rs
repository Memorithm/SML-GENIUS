//! The expected bytes come from a recursive definition that does not use the
//! cache. Accounting and release plans are compared with a full enumeration.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::sync::{Arc, Mutex};

use sml_core::tutor::hash::Digest;

use super::super::drive::{serial_reference, Backend};
use super::super::plan::{
    BackendClass, Binding, Effect, OpRequest, OperatorId, OutputSize, Plan, Planner,
};
use super::super::scheduler::{End, Fault, Output, WorkOrder};
use super::storage::PayloadKey;
use super::*;

fn scope(tenant: &str, model: &str, memory: &str) -> Scope {
    let of = |s: &str| Digest::of(s.as_bytes());
    Scope {
        tenant: of(tenant),
        binding: Binding {
            model: of(model),
            memory: of(memory),
        },
    }
}

fn base() -> Scope {
    scope("tenant", "model", "memory")
}

const fn limits(host_bytes: u64) -> Limits {
    Limits {
        host_bytes,
        storage_bytes: 1 << 20,
        max_entries: 1000,
        read_work_per_kib: 1,
    }
}

/// One node: dependencies, length, work, and a label. Two leaves with the
/// same label have different recipes but equal bytes.
#[derive(Clone)]
struct Node {
    deps: Vec<usize>,
    len: usize,
    work: u64,
    label: u8,
}

fn node(deps: &[usize], len: usize, work: u64, label: u8) -> Node {
    Node {
        deps: deps.to_vec(),
        len,
        work,
        label,
    }
}

fn content(label: u8, inputs: &[&[u8]], len: usize) -> Vec<u8> {
    let mut seed = vec![label];
    for i in inputs {
        seed.extend(Digest::of(i).0);
    }
    (0..len)
        .map(|i| {
            let mut s = seed.clone();
            s.extend((i as u64 / 32).to_le_bytes());
            Digest::of(&s).0[i % 32]
        })
        .collect()
}

struct Graph {
    nodes: Vec<Node>,
    recipes: Vec<Recipe>,
    ids: Vec<DerivedId>,
    /// Rebuilt nodes, in order.
    calls: RefCell<Vec<usize>>,
    /// Nodes that now give another result, or none.
    altered: Option<usize>,
    failing: Option<usize>,
}

impl Graph {
    fn new(nodes: Vec<Node>, scope: Scope) -> Self {
        let mut recipes: Vec<Recipe> = Vec::new();
        for (i, n) in nodes.iter().enumerate() {
            recipes.push(Recipe {
                scope,
                operator: OperatorId {
                    name: "toy",
                    revision: Digest::ZERO,
                },
                input: Digest::of(&[i as u8, n.label]),
                deps: n.deps.iter().map(|&d| recipes[d].id()).collect(),
                output: OutputSize::Exact(n.len as u64),
                scratch_bytes: 0,
            });
        }
        let ids = recipes.iter().map(Recipe::id).collect();
        Self {
            nodes,
            recipes,
            ids,
            calls: RefCell::default(),
            altered: None,
            failing: None,
        }
    }

    fn expected(&self, i: usize) -> Vec<u8> {
        let n = &self.nodes[i];
        let inputs: Vec<Vec<u8>> = n.deps.iter().map(|&d| self.expected(d)).collect();
        let inputs: Vec<&[u8]> = inputs.iter().map(Vec::as_slice).collect();
        content(n.label, &inputs, n.len)
    }

    fn cache(&self, limits: Limits, policy: Policy) -> DerivedCache {
        let mut cache = DerivedCache::new(limits, policy);
        cache.activate(self.recipes[0].scope);
        cache.declare(&self.recipes).unwrap();
        cache
    }

    fn stored(&self, limits: Limits, disk: &Disk) -> (DerivedCache, Recovery) {
        let store = Box::new(disk.clone());
        let (mut cache, recovery) =
            DerivedCache::with_storage(limits, Policy::WorkPerByte, store).unwrap();
        cache.activate(self.recipes[0].scope);
        cache.declare(&self.recipes).unwrap();
        (cache, recovery)
    }

    fn fetch(&self, cache: &mut DerivedCache, i: usize) -> Result<Output, CacheError> {
        cache.fetch(&self.recipes[i].scope, self.ids[i], self)
    }

    /// Fetches and compares with the definition.
    fn check(&self, cache: &mut DerivedCache, i: usize) -> Output {
        let found = self.fetch(cache, i).unwrap();
        assert_eq!(*found, self.expected(i), "node {i}");
        found
    }

    fn calls(&self) -> Vec<usize> {
        self.calls.take()
    }
}

impl Rebuild for Graph {
    fn rebuild(&self, id: DerivedId, inputs: &[Output]) -> Result<(Vec<u8>, u64), Fault> {
        let i = self.ids.iter().position(|x| *x == id).unwrap();
        self.calls.borrow_mut().push(i);
        if self.failing == Some(i) {
            return Err(Fault::Operator("broken".into()));
        }
        let n = &self.nodes[i];
        let inputs: Vec<&[u8]> = inputs.iter().map(|b| b.as_slice()).collect();
        let mut bytes = content(n.label, &inputs, n.len);
        if self.altered == Some(i) {
            bytes[0] ^= 1;
        }
        Ok((bytes, n.work))
    }
}

/// Memory with faults, shared with the test. It outlives the caches.
#[derive(Clone, Default)]
struct Disk(Arc<Mutex<DiskState>>);

#[derive(Clone, Default)]
struct DiskState {
    files: BTreeMap<String, Vec<u8>>,
    /// Changes still allowed before the interruption.
    budget: Option<usize>,
    /// The change that fails does (or does not) reach the disk.
    lands: bool,
    /// Writes report success but damage the payload.
    lying: bool,
    changes: usize,
}

impl Disk {
    fn with<T>(&self, f: impl FnOnce(&mut DiskState) -> T) -> T {
        f(&mut self.0.lock().unwrap())
    }

    /// An independent copy of the present state, without faults.
    fn restarted(&self) -> Self {
        let files = self.with(|d| d.files.clone());
        let disk = Self::default();
        disk.with(|d| d.files = files);
        disk
    }

    fn payloads(&self) -> usize {
        self.with(|d| d.files.keys().filter(|n| *n != "MANIFEST").count())
    }

    fn change(&self, f: impl FnOnce(&mut DiskState)) -> io::Result<()> {
        self.with(|d| {
            let allowed = d.budget.is_none_or(|b| b > 0);
            if allowed || (d.budget == Some(0) && d.lands) {
                f(d);
            }
            d.changes += 1;
            if !allowed {
                // Only the first refused change can be a partial one.
                d.lands = false;
                return Err(io::Error::other("interrupted"));
            }
            d.budget = d.budget.map(|b| b - 1);
            Ok(())
        })
    }
}

impl LocalStore for Disk {
    fn read(&self, name: &str, max: u64) -> io::Result<Vec<u8>> {
        let found = self.with(|d| d.files.get(name).cloned());
        let bytes = found.ok_or(io::ErrorKind::NotFound)?;
        if bytes.len() as u64 > max {
            return Err(io::Error::other("too long"));
        }
        Ok(bytes)
    }

    fn write(&mut self, name: &str, bytes: &[u8]) -> io::Result<()> {
        self.change(|d| {
            let mut bytes = bytes.to_vec();
            if d.lying && name != "MANIFEST" {
                bytes[0] ^= 1;
            }
            d.files.insert(name.to_owned(), bytes);
        })
    }

    fn remove(&mut self, name: &str) -> io::Result<()> {
        self.change(|d| {
            d.files.remove(name);
        })
    }

    fn names(&self) -> io::Result<Vec<String>> {
        Ok(self.with(|d| d.files.keys().cloned().collect()))
    }
}

/// Two leaves with equal bytes, a diamond above them, and a separate leaf.
fn diamond() -> Vec<Node> {
    vec![
        node(&[], 8, 5, 1),
        node(&[], 8, 7, 1),
        node(&[0, 1], 6, 20, 2),
        node(&[0], 4, 3, 3),
        node(&[2, 3], 5, 1, 4),
        node(&[], 9, 2, 5),
    ]
}

#[test]
fn the_identity_covers_every_semantic_field() {
    let g = Graph::new(diamond(), base());
    let r = &g.recipes[4];
    let mut changed = vec![r.clone(); 11];
    let other = Digest::of(b"other");
    changed[1].scope.tenant = other;
    changed[2].scope.binding.model = other;
    changed[3].scope.binding.memory = other;
    changed[4].operator.name = "other";
    changed[5].operator.revision = other;
    changed[6].input = other;
    changed[7].deps.reverse();
    changed[8].deps.pop();
    changed[9].output = OutputSize::AtMost(5);
    changed[10].output = OutputSize::Exact(6);
    let ids: BTreeSet<_> = changed.iter().map(Recipe::id).collect();
    assert_eq!(ids.len(), changed.len());
    let mut scratch = r.clone();
    scratch.scratch_bytes = 9;
    assert_eq!(scratch.id(), r.id());
}

/// Every trace of five steps for one bound and one policy. A step fetches a
/// node, or drops the oldest reader. Returns refusals and releases.
fn short_traces(host: u64, policy: Policy) -> (u64, u64) {
    let g = Graph::new(diamond(), base());
    let n = g.nodes.len();
    let expected: Vec<Vec<u8>> = (0..n).map(|i| g.expected(i)).collect();
    let (mut refused, mut released) = (0, 0);
    for trace in 0..(n + 1).pow(5) {
        let mut cache = g.cache(limits(host), policy);
        let mut readers: Vec<Output> = Vec::new();
        let mut code = trace;
        for _ in 0..5 {
            let step = code % (n + 1);
            code /= n + 1;
            if step == n {
                if !readers.is_empty() {
                    readers.remove(0);
                }
                continue;
            }
            match g.fetch(&mut cache, step) {
                Ok(found) => {
                    assert_eq!(*found, expected[step]);
                    readers.push(found);
                }
                Err(CacheError::NoRoom { .. }) => refused += 1,
                Err(e) => panic!("{e:?}"),
            }
            // Distinct buffers held by readers are all accounted for.
            let live: BTreeMap<_, _> = readers.iter().map(|r| (Arc::as_ptr(r), r.len())).collect();
            let live = live.values().sum::<usize>() as u64;
            assert!(live <= cache.held_bytes() && cache.held_bytes() <= host);
            assert!(cache.counters().peak_bytes <= host);
        }
        released += cache.counters().released;
        // Without readers, everything can be computed again.
        readers.clear();
        for (i, bytes) in expected.iter().enumerate() {
            assert_eq!(*g.fetch(&mut cache, i).unwrap(), *bytes);
        }
    }
    (refused, released)
}

#[test]
fn every_short_trace_is_exact_and_within_the_bound() {
    std::thread::scope(|s| {
        let runs = [19, 24, 28].map(|host| {
            [Policy::Recency, Policy::WorkPerByte]
                .map(|policy| s.spawn(move || short_traces(host, policy)))
        });
        for run in runs.into_iter().flatten() {
            let (refused, released) = run.join().unwrap();
            assert!(refused + released > 0);
        }
    });
}

#[test]
fn a_rebuild_uses_the_smallest_missing_part_of_the_graph() {
    let g = Graph::new(diamond(), base());
    let mut cache = g.cache(limits(100), Policy::WorkPerByte);
    g.check(&mut cache, 4);
    assert_eq!(g.calls(), [0, 1, 2, 3, 4]);
    let drop_payload = |cache: &mut DerivedCache, i: usize| {
        let key = cache.payload_key(g.ids[i]).unwrap();
        cache.payloads.remove(&key).unwrap();
    };
    // The leaves are lost, but the inner nodes are enough.
    drop_payload(&mut cache, 0);
    drop_payload(&mut cache, 4);
    g.check(&mut cache, 4);
    assert_eq!(g.calls(), [4]);
    // Nodes 0 and 1 share their bytes: one rebuild serves both.
    drop_payload(&mut cache, 2);
    drop_payload(&mut cache, 4);
    g.check(&mut cache, 4);
    assert_eq!(g.calls(), [0, 2, 4]);
    let c = cache.counters();
    assert_eq!((c.rebuilt, c.rebuilt_work), (9, 36 + 1 + 26));
}

/// Independent copy of the cost of obtaining a node.
fn cost(g: &Graph, i: usize, present: &BTreeSet<usize>, seen: &mut BTreeSet<usize>) -> u64 {
    if present.contains(&i) || !seen.insert(i) {
        return 0;
    }
    let deps = g.nodes[i].deps.iter();
    g.nodes[i].work + deps.map(|&d| cost(g, d, present, seen)).sum::<u64>()
}

#[test]
fn the_loss_of_a_release_equals_a_full_recomputation() {
    let g = Graph::new(diamond(), base());
    let mut cache = g.cache(limits(100), Policy::WorkPerByte);
    for i in [4, 5, 2, 2, 0, 1, 3] {
        g.check(&mut cache, i);
    }
    let uses: Vec<u64> = g.ids.iter().map(|id| cache.entries[id].uses).collect();
    let keys: Vec<PayloadKey> = g
        .ids
        .iter()
        .map(|i| cache.payload_key(*i).unwrap())
        .collect();
    let all: BTreeSet<PayloadKey> = keys.iter().copied().collect();
    for mask in 0..1 << all.len() {
        let bits = all.iter().enumerate();
        let absent: BTreeSet<_> = bits
            .filter(|b| mask >> b.0 & 1 == 1)
            .map(|b| *b.1)
            .collect();
        let total = |absent: &BTreeSet<PayloadKey>| -> u64 {
            let present = (0..6).filter(|&i| !absent.contains(&keys[i])).collect();
            (0..6)
                .map(|i| uses[i] * cost(&g, i, &present, &mut BTreeSet::new()))
                .sum()
        };
        for key in all.difference(&absent) {
            let mut without = absent.clone();
            without.insert(*key);
            let expected = u128::from(total(&without) - total(&absent));
            assert_eq!(cache.loss(*key, &cache.payloads[key], &absent), expected);
        }
    }
}

#[test]
fn only_bytes_that_come_back_count_as_room() {
    // Nodes 0 and 1 share a payload; node 5 is separate.
    let g = Graph::new(diamond(), base());
    for policy in [Policy::Recency, Policy::WorkPerByte] {
        let mut cache = g.cache(limits(17), policy);
        g.check(&mut cache, 0);
        g.check(&mut cache, 1);
        assert_eq!(cache.held_bytes(), 8, "shared bytes count once");
        let reader = g.check(&mut cache, 5);
        assert_eq!(cache.held_bytes(), 17);
        // 9 bytes are pinned, so 8 can come back and 9 cannot.
        assert_eq!(cache.release_plan(9), Err(8));
        assert_eq!(cache.release_plan(8).unwrap().len(), 1);
        let ticket = cache.reserve(&base(), g.ids[2]).unwrap();
        assert_eq!(cache.held_bytes(), 15);
        // The reservation and the reader are both out of reach.
        let before = cache.counters();
        let refused = CacheError::NoRoom {
            needed: 2,
            reclaimable: 0,
        };
        assert_eq!(cache.reserve(&base(), g.ids[3]), Err(refused));
        assert_eq!(cache.counters(), before);
        cache.abandon(ticket);
        drop(reader);
        assert_eq!(cache.release_plan(9).unwrap().len(), 1);
    }
}

#[test]
fn an_empty_state_is_never_released_to_make_room() {
    let nodes = vec![node(&[], 0, 1, 1), node(&[], 8, 9, 2), node(&[], 8, 9, 3)];
    let g = Graph::new(nodes, base());
    for policy in [Policy::Recency, Policy::WorkPerByte] {
        let mut cache = g.cache(limits(8), policy);
        for i in [0, 1, 2] {
            g.check(&mut cache, i);
        }
        assert!(cache.in_memory(g.ids[0]) && !cache.in_memory(g.ids[1]));
        assert_eq!(cache.counters().released, 1);
    }
}

#[test]
fn a_release_plan_has_no_superfluous_member_and_is_reproducible() {
    let nodes: Vec<Node> = (0..7u8)
        .map(|i| node(&[], 1 + usize::from(i) * 3, u64::from(i % 3) * 10 + 1, i))
        .collect();
    let g = Graph::new(nodes, base());
    for policy in [Policy::Recency, Policy::WorkPerByte] {
        let mut cache = g.cache(limits(1000), policy);
        for i in [6, 0, 3, 1, 5, 2, 4] {
            g.check(&mut cache, i);
        }
        let total = cache.held_bytes();
        for missing in 1..=total {
            let plan = cache.release_plan(missing).unwrap();
            let sizes: Vec<u64> = plan.iter().map(|p| cache.payloads[&p.0].len()).collect();
            let freed: u64 = sizes.iter().sum();
            assert!(freed >= missing);
            assert!(sizes.iter().all(|s| freed - s < missing));
            assert_eq!(cache.release_plan(missing).unwrap(), plan);
        }
        assert_eq!(cache.release_plan(total + 1), Err(total));
    }
}

#[test]
fn a_release_plan_weighs_bytes_and_earlier_choices() {
    let first = |nodes, missing| {
        let g = Graph::new(nodes, base());
        let mut cache = g.cache(limits(1000), Policy::WorkPerByte);
        for i in 0..g.nodes.len() {
            g.check(&mut cache, i);
        }
        let plan = cache.release_plan(missing).unwrap();
        let chosen = |i: &usize| {
            plan.iter()
                .any(|p| Some(p.0) == cache.payload_key(g.ids[*i]))
        };
        (0..g.nodes.len()).filter(chosen).collect::<Vec<_>>()
    };
    // More work in total, but less for each byte.
    let nodes = vec![node(&[], 8, 10, 1), node(&[], 24, 20, 2)];
    assert_eq!(first(nodes, 8), [1]);
    // Alone, node 0 costs 200 (two uses) and node 2 costs 250. Without node
    // 1, which depends on it, node 0 costs 300.
    let nodes = vec![
        node(&[], 8, 100, 1),
        node(&[0], 8, 1, 2),
        node(&[], 8, 250, 3),
    ];
    assert_eq!(first(nodes, 16), [1, 2]);
}

#[test]
fn a_shared_ancestor_is_kept_for_all_its_dependents() {
    // Node 0 is costly and used only through nodes 2 and 3. Node 1 was used
    // more recently but is cheap.
    let nodes = vec![
        node(&[], 8, 100, 1),
        node(&[], 8, 10, 2),
        node(&[0], 8, 1, 3),
        node(&[0], 8, 1, 4),
        node(&[], 24, 1, 5),
    ];
    let kept = |policy| {
        let g = Graph::new(nodes.clone(), base());
        let mut cache = g.cache(limits(32), policy);
        for i in [2, 3, 1, 4] {
            g.check(&mut cache, i);
        }
        (0..4)
            .filter(|&i| cache.in_memory(g.ids[i]))
            .collect::<Vec<_>>()
    };
    assert_eq!(kept(Policy::Recency), [1]);
    assert_eq!(kept(Policy::WorkPerByte), [0]);
}

#[test]
fn publication_checks_receipt_size_and_earlier_result() {
    let g = Graph::new(diamond(), base());
    let mut cache = g.cache(limits(100), Policy::WorkPerByte);
    let good = g.expected(0);
    let digest = Digest::of(&good);
    let mut attempt = |bytes: Vec<u8>, digest| {
        let ticket = cache.reserve(&base(), g.ids[0]).unwrap();
        let result = cache.publish(ticket, bytes, digest, 5);
        assert!(result.is_ok() || cache.held_bytes() == 0);
        result
    };
    let long = attempt(vec![0; 9], Digest::of(&[0; 9]));
    assert_eq!(long, Err(CacheError::OutputSize { len: 9 }));
    assert_eq!(attempt(vec![0; 8], digest), Err(CacheError::Corrupt));
    assert_eq!(*attempt(good, digest).unwrap(), g.expected(0));
    // A second result must equal the first one.
    let key = cache.payload_key(g.ids[0]).unwrap();
    cache.payloads.remove(&key);
    let mut other = Graph::new(diamond(), base());
    other.altered = Some(0);
    let differs = other.fetch(&mut cache, 0);
    assert!(matches!(differs, Err(CacheError::Differs { expected, .. }) if expected == digest));
    assert_eq!(cache.held_bytes(), 0);
    g.check(&mut cache, 0);
}

#[test]
fn inputs_are_released_when_equal_bytes_replace_a_rebuild() {
    // Nodes 1 and 2 have equal bytes and read node 0. The root needs all the
    // room that node 0 leaves.
    let nodes = vec![
        node(&[], 8, 1, 1),
        node(&[0], 1, 1, 2),
        node(&[0], 1, 1, 2),
        node(&[1, 2], 1, 1, 3),
    ];
    let mut g = Graph::new(nodes, base());
    g.recipes[3].scratch_bytes = 1;
    let mut cache = g.cache(limits(10), Policy::WorkPerByte);
    g.check(&mut cache, 3);
    cache.payloads.clear();
    g.calls();
    g.check(&mut cache, 3);
    assert_eq!(g.calls(), [0, 1, 3]);
}

struct Panics;

impl Rebuild for Panics {
    fn rebuild(&self, _: DerivedId, _: &[Output]) -> Result<(Vec<u8>, u64), Fault> {
        std::panic::resume_unwind(Box::new("panics"))
    }
}

#[test]
fn a_panicking_rebuild_returns_its_reservation() {
    let g = Graph::new(vec![node(&[], 1, 1, 1)], base());
    let mut cache = g.cache(limits(1), Policy::WorkPerByte);
    let failed = cache.fetch(&base(), g.ids[0], &Panics);
    assert_eq!(failed, Err(CacheError::Rebuild(Fault::Panicked)));
    assert_eq!(cache.held_bytes(), 0);
    g.check(&mut cache, 0);
}

#[test]
fn a_failed_rebuild_is_reported_and_holds_nothing() {
    let mut g = Graph::new(diamond(), base());
    let mut cache = g.cache(limits(100), Policy::WorkPerByte);
    g.failing = Some(2);
    let broken = CacheError::Rebuild(Fault::Operator("broken".into()));
    assert_eq!(g.fetch(&mut cache, 4), Err(broken));
    // Only the verified leaves stay (they share their bytes).
    assert_eq!(cache.held_bytes(), 8);
    g.failing = None;
    g.check(&mut cache, 4);
}

#[test]
fn a_change_of_generation_drops_everything_at_once() {
    let old = Graph::new(diamond(), base());
    for new in [
        scope("tenant", "model 2", "memory"),
        scope("tenant", "model", "memory 2"),
    ] {
        let disk = Disk::default();
        let (mut cache, _) = old.stored(limits(24), &disk);
        for i in 0..6 {
            old.check(&mut cache, i);
        }
        assert!(cache.storage_bytes() > 0);
        let reader = old.check(&mut cache, 5);
        let late = cache.reserve(&base(), old.ids[2]).unwrap();
        cache.activate(new);
        // The reader and the reservation still occupy memory.
        assert_eq!(cache.held_bytes(), 9 + 6);
        assert_eq!((cache.len(), cache.storage_bytes()), (0, 0));
        assert_eq!(disk.payloads(), 0);
        assert_eq!(old.fetch(&mut cache, 5), Err(CacheError::StaleScope));
        assert_eq!(
            cache.declare(&old.recipes),
            Err(CacheError::StaleScope),
            "an old plan cannot come back"
        );
        // The same generation returns: the late result is still refused.
        cache.activate(base());
        cache.declare(&old.recipes).unwrap();
        let bytes = old.expected(2);
        let digest = Digest::of(&bytes);
        assert_eq!(
            cache.publish(late, bytes, digest, 20),
            Err(CacheError::StaleScope)
        );
        drop(reader);
        old.calls();
        old.check(&mut cache, 5);
        assert_eq!(old.calls(), [5], "nothing was served from the past");
        assert_eq!(cache.held_bytes(), 9);
    }
}

#[test]
fn tenants_share_nothing() {
    let a = Graph::new(diamond(), base());
    let b = Graph::new(diamond(), scope("other", "model", "memory"));
    let disk = Disk::default();
    let (mut cache, _) = a.stored(limits(100), &disk);
    cache.activate(b.recipes[0].scope);
    cache.declare(&b.recipes).unwrap();
    a.check(&mut cache, 4);
    b.check(&mut cache, 4);
    assert_eq!(b.calls(), [0, 1, 2, 3, 4], "equal bytes, separate work");
    assert_eq!(cache.held_bytes(), 2 * (8 + 6 + 4 + 5));
    // Neither identity can be used in the scope of the other tenant.
    let crossed = cache.lookup(&b.recipes[0].scope, a.ids[4]);
    assert_eq!(crossed, Err(CacheError::Unknown(a.ids[4])));
    let crossed = cache.reserve(&b.recipes[0].scope, a.ids[4]);
    assert_eq!(crossed, Err(CacheError::Unknown(a.ids[4])));
    let mut mixed = b.recipes[4].clone();
    mixed.deps = vec![a.ids[2]];
    assert_eq!(cache.declare(&[mixed]), Err(CacheError::Unknown(a.ids[2])));
    // Also when both recipes arrive together.
    let mut fresh = a.recipes[0].clone();
    fresh.input = Digest::of(b"fresh");
    let mut mixed = b.recipes[4].clone();
    mixed.deps = vec![fresh.id()];
    let refused = Err(CacheError::Unknown(fresh.id()));
    assert_eq!(cache.declare(&[fresh, mixed]), refused);
    // A new generation of one tenant leaves the other alone.
    cache.activate(scope("tenant", "model 2", "memory"));
    b.check(&mut cache, 4);
    assert_eq!(b.calls(), Vec::<usize>::new());
}

#[test]
fn metadata_is_bounded_and_keeps_the_rebuild_paths() {
    let g = Graph::new(diamond(), base());
    let bound = Limits {
        max_entries: 5,
        ..limits(9)
    };
    let mut cache = DerivedCache::new(bound, Policy::WorkPerByte);
    let unscoped = cache.declare(&g.recipes[..1]);
    assert_eq!(unscoped, Err(CacheError::StaleScope));
    cache.activate(base());
    // A recipe without its dependencies is refused, and so is a late one.
    let orphan = cache.declare(&g.recipes[4..5]);
    assert_eq!(orphan, Err(CacheError::Unknown(g.ids[2])));
    let all = cache.declare(&g.recipes);
    assert_eq!(all, Err(CacheError::TooManyEntries));
    assert!(cache.is_empty(), "all or none");
    cache.declare(&g.recipes[..5]).unwrap();
    // Node 0 has no copy, but node 3 needs it.
    let key = |c: &DerivedCache, i: usize| c.payload_key(g.ids[i]).unwrap();
    let mut roomy = g.cache(limits(100), Policy::Recency);
    g.check(&mut roomy, 3);
    let gone = key(&roomy, 0);
    roomy.payloads.remove(&gone);
    assert_eq!(roomy.collect(), 4);
    assert_eq!(roomy.len(), 2);
    g.check(&mut roomy, 0);
    // Room for a new declaration comes from entries that no copy needs.
    cache.declare(&g.recipes[5..]).unwrap();
    assert_eq!(cache.len(), 1);
    g.check(&mut cache, 5);
}

#[test]
fn a_released_state_comes_back_from_storage_verified() {
    let g = Graph::new(diamond(), base());
    let disk = Disk::default();
    let (mut cache, recovery) = g.stored(limits(24), &disk);
    assert_eq!(recovery, Recovery::Empty);
    for i in [2, 5] {
        g.check(&mut cache, i);
    }
    g.calls();
    for i in 0..6 {
        g.check(&mut cache, i);
    }
    let c = cache.counters();
    assert!(c.stored > 0 && c.restored > 0 && c.store_failures == 0);
    // After a restart, the stored states are not computed again.
    let known: Vec<usize> = (0..6)
        .filter(|&i| cache.stored_len(g.ids[i]).is_some())
        .collect();
    let (mut again, recovery) = g.stored(limits(24), &disk.restarted());
    let entries = known.len();
    assert_eq!(recovery, Recovery::Loaded { entries });
    g.calls();
    for &i in &known {
        g.check(&mut again, i);
    }
    assert_eq!(g.calls(), Vec::<usize>::new());
    // Other storage content cannot be used by another tenant or generation.
    for other in [
        scope("other", "model", "memory"),
        scope("tenant", "model 2", "memory"),
    ] {
        let o = Graph::new(diamond(), other);
        let (mut cache, _) = o.stored(limits(100), &disk.restarted());
        o.check(&mut cache, 4);
        assert_eq!(o.calls(), [0, 1, 2, 3, 4]);
    }
}

#[test]
fn equal_payloads_of_two_tenants_are_separate_files() {
    let nodes = || vec![node(&[], 8, 9, 1), node(&[], 8, 9, 2)];
    let a = Graph::new(nodes(), base());
    let b = Graph::new(nodes(), scope("other", "model", "memory"));
    let disk = Disk::default();
    let (mut cache, _) = a.stored(limits(8), &disk);
    cache.activate(b.recipes[0].scope);
    cache.declare(&b.recipes).unwrap();
    for (g, i) in [(&a, 0), (&b, 0), (&a, 1)] {
        g.check(&mut cache, i);
    }
    assert_eq!((disk.payloads(), cache.storage_bytes()), (2, 16));
    // The end of one generation does not touch the copy of the other tenant.
    cache.activate(scope("tenant", "model 2", "memory"));
    b.calls();
    b.check(&mut cache, 0);
    assert_eq!((b.calls(), cache.counters().damaged), (vec![], 0));
}

#[test]
fn a_damaged_dependency_is_computed_again_and_stored_again() {
    let nodes = vec![node(&[], 8, 9, 1), node(&[], 16, 9, 2), node(&[0], 8, 1, 3)];
    let g = Graph::new(nodes, base());
    let disk = Disk::default();
    let (mut cache, _) = g.stored(limits(16), &disk);
    g.check(&mut cache, 0);
    g.check(&mut cache, 1);
    assert_eq!(disk.payloads(), 1);
    disk.with(|d| {
        for (name, bytes) in &mut d.files {
            if name != "MANIFEST" {
                bytes[3] ^= 4;
            }
        }
    });
    g.calls();
    // The plan counted on the stored node 0.
    g.check(&mut cache, 2);
    assert_eq!((g.calls(), cache.counters().damaged), (vec![0, 2], 1));
    g.check(&mut cache, 1);
    g.check(&mut cache, 0);
    assert_eq!(g.calls(), Vec::<usize>::new());
    assert_eq!(cache.counters().damaged, 1);
}

#[test]
fn storage_is_not_used_when_it_costs_more_than_a_rebuild() {
    let g = Graph::new(vec![node(&[], 8, 5, 1), node(&[], 8, 6, 2)], base());
    for (read_work_per_kib, stored) in [(4, 1), (5, 0)] {
        let disk = Disk::default();
        let bound = Limits {
            read_work_per_kib,
            ..limits(8)
        };
        let (mut cache, _) = g.stored(bound, &disk);
        g.check(&mut cache, 0);
        g.check(&mut cache, 1);
        assert_eq!(cache.counters().stored, stored);
    }
}

#[test]
fn a_full_storage_refuses_new_copies_and_nothing_else() {
    let g = Graph::new(diamond(), base());
    let disk = Disk::default();
    let bound = Limits {
        storage_bytes: 10,
        ..limits(24)
    };
    let (mut cache, _) = g.stored(bound, &disk);
    for i in [0, 1, 2, 3, 4, 5, 0, 1, 2, 3, 4, 5] {
        g.check(&mut cache, i);
        assert!(cache.storage_bytes() <= 10);
    }
    assert!(cache.counters().store_failures > 0);
}

/// Stops the storage at each of its changes, with or without the last change
/// on disk, then restarts from what is there.
#[test]
fn an_interruption_at_any_step_leaves_a_usable_storage() {
    let g = Graph::new(diamond(), base());
    let next = Graph::new(diamond(), scope("tenant", "model 2", "memory"));
    let run = |disk: &Disk| {
        let (mut cache, _) = g.stored(limits(19), disk);
        for i in [4, 5, 3, 0, 2, 5, 1, 4, 5, 3] {
            g.check(&mut cache, i);
        }
        cache.activate(next.recipes[0].scope);
        cache.declare(&next.recipes).unwrap();
        for i in [4, 5, 3, 4, 0, 2] {
            next.check(&mut cache, i);
        }
    };
    let complete = Disk::default();
    run(&complete);
    let changes = complete.with(|d| d.changes);
    assert!(changes > 10);
    // Both generations have published something.
    assert!(next.stored(limits(19), &complete).0.storage_bytes() > 0);
    for stop in 0..changes {
        for lands in [false, true] {
            let disk = Disk::default();
            disk.with(|d| {
                d.budget = Some(stop);
                d.lands = lands;
            });
            run(&disk);
            for graph in [&g, &next] {
                let left = disk.restarted();
                let (mut cache, recovery) = graph.stored(limits(19), &left);
                assert!(!matches!(recovery, Recovery::Discarded(_)), "{recovery:?}");
                for i in 0..6 {
                    graph.check(&mut cache, i);
                }
                assert_eq!(cache.counters().damaged, 0, "published means complete");
                // No file without an entry that names it.
                let rows: BTreeSet<_> = (0..6)
                    .filter(|&i| cache.stored_len(graph.ids[i]).is_some())
                    .map(|i| cache.payload_key(graph.ids[i]))
                    .collect();
                assert_eq!(left.payloads(), rows.len());
            }
        }
    }
}

#[test]
fn a_copy_that_differs_after_writing_is_not_published() {
    let g = Graph::new(diamond(), base());
    let disk = Disk::default();
    disk.with(|d| d.lying = true);
    let (mut cache, _) = g.stored(limits(24), &disk);
    for i in [4, 5, 0, 4] {
        g.check(&mut cache, i);
    }
    let c = cache.counters();
    assert_eq!((c.stored, c.restored, cache.storage_bytes()), (0, 0, 0));
    assert!(c.store_failures > 0);
}

#[test]
fn damaged_files_are_detected_and_replaced() {
    let g = Graph::new(diamond(), base());
    let disk = Disk::default();
    let (mut cache, _) = g.stored(limits(24), &disk);
    for i in [4, 5, 0, 3, 5, 4] {
        g.check(&mut cache, i);
    }
    drop(cache);
    let files = disk.with(|d| d.files.clone());
    let mut damaged = 0;
    for (name, bytes) in &files {
        let step = if name == "MANIFEST" { 7 } else { 1 };
        let mut variants = vec![None, Some(Vec::new()), Some([&bytes[..], b"\n"].concat())];
        for at in (0..bytes.len()).step_by(step) {
            let mut flipped = bytes.clone();
            flipped[at] ^= 1;
            variants.push(Some(flipped));
            variants.push(Some(bytes[..at].to_vec()));
        }
        for variant in variants {
            let removed = variant.is_none();
            let bad = disk.restarted();
            bad.with(|d| match variant {
                Some(v) => d.files.insert(name.clone(), v),
                None => d.files.remove(name),
            });
            let (mut cache, recovery) = g.stored(limits(24), &bad);
            if name == "MANIFEST" {
                if removed {
                    assert_eq!(recovery, Recovery::Empty);
                } else {
                    assert!(matches!(recovery, Recovery::Discarded(_)));
                }
                assert_eq!(bad.payloads(), 0);
            }
            for i in 0..6 {
                g.check(&mut cache, i);
            }
            damaged += cache.counters().damaged;
        }
    }
    assert!(damaged > 0);
}

/// Gives 1, 2, 3.. in eight bytes, but fails or panics on demand.
#[derive(Default)]
struct Moody {
    runs: Mutex<u64>,
    fail: Mutex<Option<bool>>,
}

impl Backend for Moody {
    fn execute(&self, order: &WorkOrder) -> Result<Vec<u8>, Fault> {
        self.execute_metered(order).map(|r| r.0)
    }
}

impl Metered for Moody {
    fn execute_metered(&self, _: &WorkOrder) -> Result<(Vec<u8>, u64), Fault> {
        let fail = self.fail.lock().unwrap().take();
        match fail {
            Some(true) => std::panic::resume_unwind(Box::new("moody")),
            Some(false) => return Err(Fault::Drained),
            None => {}
        }
        let mut runs = self.runs.lock().unwrap();
        *runs += 1;
        Ok((runs.to_le_bytes().to_vec(), 1))
    }
}

fn single(input: &[u8], effect: Effect) -> Plan {
    let mut planner = Planner::new(Digest::ZERO, base().binding, 1);
    let request = OpRequest {
        operator: OperatorId {
            name: "moody",
            revision: Digest::ZERO,
        },
        input: Digest::of(input),
        deps: Vec::new(),
        effect,
        backend: BackendClass::Cpu,
        output: OutputSize::Exact(8),
        scratch_bytes: 4,
    };
    planner.push(request).unwrap();
    planner.finish().unwrap()
}

#[test]
fn the_caching_backend_never_hides_a_failure() {
    let moody = Moody::default();
    let mut cache = DerivedCache::new(limits(12), Policy::WorkPerByte);
    cache.activate(base());
    let mut cached = CachedBackend::new(&moody, cache, base().tenant);
    let ordered = single(b"a", Effect::Ordered { stream: 0 });
    let refused = cached.declare(&ordered);
    assert!(matches!(refused, Err(CacheError::NotPure(_))));
    let plan = single(b"a", Effect::Pure);
    let run = |cached: &CachedBackend<'_, Moody>, plan: &Plan| {
        serial_reference(plan, cached).remove(0).end
    };
    let value = |end: End| match end {
        End::Committed { output, .. } => u64::from_le_bytes(output[..].try_into().unwrap()),
        end => panic!("{end:?}"),
    };
    // An operation that was not declared always runs.
    assert_eq!(value(run(&cached, &plan)), 1);
    assert_eq!(value(run(&cached, &plan)), 2);
    cached.declare(&plan).unwrap();
    for (panics, fault) in [(true, Fault::Panicked), (false, Fault::Drained)] {
        *moody.fail.lock().unwrap() = Some(panics);
        assert_eq!(run(&cached, &plan), End::Failed(fault));
        assert_eq!(cached.cache().held_bytes(), 0, "reservation returned");
    }
    assert_eq!(value(run(&cached, &plan)), 3);
    assert_eq!(value(run(&cached, &plan)), 3, "served");
    // Another state takes the room. The first one is then computed again,
    // differently: the backend is not pure, and that is reported.
    let other = single(b"b", Effect::Pure);
    cached.declare(&other).unwrap();
    assert_eq!(value(run(&cached, &other)), 4);
    let differs = run(&cached, &plan);
    assert!(
        matches!(differs, End::Failed(Fault::Operator(_))),
        "{differs:?}"
    );
    // A generation that has ended is computed, not served.
    let next = scope("tenant", "model 2", "memory");
    cached.cache().activate(next);
    assert_eq!(value(run(&cached, &other)), 6);
    assert_eq!(cached.cache().held_bytes(), 0);
}

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("sml-nir-03-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn a_directory_store_survives_a_restart_and_has_one_owner() {
    let g = Graph::new(diamond(), base());
    let dir = scratch("restart");
    let open = || {
        let store = Box::new(DirStore::open(&dir)?);
        DerivedCache::with_storage(limits(24), Policy::WorkPerByte, store)
    };
    let (mut cache, _) = open().unwrap();
    assert!(open().is_err(), "second owner");
    cache.activate(base());
    cache.declare(&g.recipes).unwrap();
    for i in [4, 5, 0] {
        g.check(&mut cache, i);
    }
    let known: Vec<usize> = (0..6)
        .filter(|&i| cache.stored_len(g.ids[i]).is_some())
        .collect();
    assert!(!known.is_empty());
    drop(cache);
    // Leftovers of an interrupted write, and a file of someone else.
    let orphan = dir.join(Digest::of(b"orphan").to_hex());
    std::fs::write(dir.join("write.tmp"), b"partial").unwrap();
    std::fs::write(&orphan, b"never published").unwrap();
    std::fs::write(dir.join("notes.txt"), b"keep").unwrap();
    let (mut cache, recovery) = open().unwrap();
    let entries = known.len();
    assert_eq!(recovery, Recovery::Loaded { entries });
    assert!(!dir.join("write.tmp").exists() && !orphan.exists());
    assert!(dir.join("notes.txt").exists());
    cache.activate(base());
    cache.declare(&g.recipes).unwrap();
    g.calls();
    for &i in &known {
        g.check(&mut cache, i);
    }
    assert_eq!(g.calls(), Vec::<usize>::new());
    drop(cache);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[cfg(unix)]
#[test]
fn links_and_foreign_names_are_refused() {
    use std::os::unix::fs::symlink;
    let dir = scratch("links");
    let mut store = DirStore::open(&dir).unwrap();
    let name = Digest::of(b"x").to_hex();
    for bad in ["../escape", "LOCK", "write.tmp", "", &name[1..]] {
        assert!(store.write(bad, b"x").is_err() && store.read(bad, 9).is_err());
    }
    std::fs::write(dir.join("target"), b"secret").unwrap();
    symlink(dir.join("target"), dir.join(&name)).unwrap();
    assert!(store.read(&name, 99).is_err());
    // A write replaces the link, not its target.
    store.write(&name, b"payload").unwrap();
    assert_eq!(store.read(&name, 7).unwrap(), b"payload");
    assert!(store.read(&name, 6).is_err());
    assert_eq!(std::fs::read(dir.join("target")).unwrap(), b"secret");
    let link = scratch("link-to-dir");
    symlink(&dir, &link).unwrap();
    drop(store);
    assert!(DirStore::open(&link).is_err());
    std::fs::remove_file(link).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn at_capacity_only_disposable_leaves_can_be_replaced() {
    let g = Graph::new(
        vec![
            node(&[], 8, 5, 11),
            node(&[0], 8, 1, 12),
            node(&[], 8, 3, 13),
        ],
        base(),
    );
    for policy in [Policy::Recency, Policy::WorkPerByte] {
        let mut c = DerivedCache::new(
            Limits {
                max_entries: 2,
                ..limits(64)
            },
            policy,
        );
        c.activate(base());
        c.declare(&g.recipes[..2]).unwrap();
        let held = g.check(&mut c, 1);
        assert_eq!(c.declare(&g.recipes[2..]), Err(CacheError::TooManyEntries));
        assert_eq!(c.counters().displaced, 0);
        let ticket = c.reserve(&base(), g.ids[1]).unwrap();
        drop(held);
        assert_eq!(c.declare(&g.recipes[2..]), Err(CacheError::TooManyEntries));
        c.abandon(ticket);
        for i in [2, 1, 2, 1, 2] {
            c.declare(&g.recipes[i..=i]).unwrap();
            g.check(&mut c, i);
            g.check(&mut c, 0);
            assert_eq!(c.len(), 2);
            assert_eq!(c.held_bytes(), 16);
        }
        assert_eq!(c.counters().displaced, 5);
    }
}

#[test]
fn active_reservation_pins_unpublished_metadata_across_collection() {
    let g = Graph::new(vec![node(&[], 8, 5, 11), node(&[], 8, 1, 12)], base());
    let mut c = DerivedCache::new(
        Limits {
            max_entries: 1,
            ..limits(16)
        },
        Policy::Recency,
    );
    c.activate(base());
    c.declare(&g.recipes[..1]).unwrap();
    let ticket = c.reserve(&base(), g.ids[0]).unwrap();
    assert_eq!(c.collect(), 0);
    assert_eq!(c.declare(&g.recipes[1..]), Err(CacheError::TooManyEntries));
    c.abandon(ticket);
    c.declare(&g.recipes[1..]).unwrap();
    g.check(&mut c, 1);
}

#[test]
fn simultaneous_identical_orders_publish_once() {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Barrier,
    };
    struct Slow(AtomicUsize);
    impl Backend for Slow {
        fn execute(&self, order: &WorkOrder) -> Result<Vec<u8>, Fault> {
            self.execute_metered(order).map(|p| p.0)
        }
    }
    impl Metered for Slow {
        fn execute_metered(&self, _: &WorkOrder) -> Result<(Vec<u8>, u64), Fault> {
            self.0.fetch_add(1, Ordering::SeqCst);
            std::thread::sleep(std::time::Duration::from_millis(12));
            Ok((vec![7; 8], 4))
        }
    }
    let backend = Slow(AtomicUsize::new(0));
    let mut cache = DerivedCache::new(limits(12), Policy::Recency);
    cache.activate(base());
    let mut cached = CachedBackend::new(&backend, cache, base().tenant);
    let plan = single(b"same", Effect::Pure);
    cached.declare(&plan).unwrap();
    let barrier = Barrier::new(8);
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                barrier.wait();
                let end = serial_reference(&plan, &cached).remove(0).end;
                assert!(matches!(end,End::Committed {output,..} if output.as_slice()==[7;8]));
            });
        }
    });
    assert_eq!(backend.0.load(Ordering::SeqCst), 1);
    assert_eq!(cached.cache().counters().hits, 7);
    assert_eq!(cached.cache().held_bytes(), 8);
}

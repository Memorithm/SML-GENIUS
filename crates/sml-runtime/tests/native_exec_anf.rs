//! NIR-01 on the existing PVP6 gate banks. The oracle evaluates the monomial
//! lists directly: it shares no code with the bank, the backend or the
//! scheduler. The corpus and its digests are the frozen NIR-00 fixture.
use sml_core::pvp6_executor::{Pvp6Bank, Pvp6Gate};
use sml_core::tutor::hash::{Canonical, Digest};
use sml_runtime::native_exec::{
    anf::{bank_registry, output_words, Addresses, AnfBackend, AnfPlanError},
    derived::{self, CachedBackend, DerivedCache, DerivedId, PlanSource, Policy, Scope},
    run_threaded, serial_reference, BackendClass, Binding, Cost, CostTable, Device, End, Limits,
    Need, OpId, Placement, Plan, Planner, Record, Rejection, Scheduler, Status, Target,
};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::Arc;

const BITS: usize = 1024;
const ADDRESSES: usize = 100;
/// Digest of the oracle words of the whole corpus.
const FROZEN: &str = "f6e9174769eda59b34d67db5ffef342989741b36dc50c5bc75ea07367ab8ec0c";
/// NIR-00 control budget: declared outputs and scratch, in bytes.
const BUDGET: u64 = 16 * 1024;

type Monomials = Vec<Vec<u16>>;

fn xorshift(x: &mut u64) -> u64 {
    *x ^= *x << 13;
    *x ^= *x >> 7;
    *x ^= *x << 17;
    *x
}

fn bank(seed: &mut u64, gates: usize, domain: u64) -> Monomials {
    (0..gates)
        .map(|_| {
            let wanted = 1 + xorshift(seed) % 24;
            let mut m: Vec<u16> = (0..wanted)
                .map(|_| (xorshift(seed) % domain) as u16)
                .collect();
            m.sort_unstable();
            m.dedup();
            m
        })
        .collect()
}

/// `XOR` over the monomials whose variables are all set.
fn oracle(bank: &Monomials, address: u64) -> u64 {
    bank.iter().enumerate().fold(0, |word, (g, monomials)| {
        let on = |m: &&u16| u64::from(**m) & address == u64::from(**m);
        word | (((monomials.iter().filter(on).count() & 1) as u64) << g)
    })
}

struct Case {
    plan: Plan,
    ids: Vec<OpId>,
    /// Oracle words, one row per operation.
    words: Vec<Vec<u64>>,
}

/// Six independent feature blocks, three blocks composed over pairs of them,
/// one readout composed over the three. Same shape as a factored network.
fn case(seed: u64, backend: &mut AnfBackend<BITS>, binding: Binding) -> Case {
    let mut x = 0x9e37_79b9_7f4a_7c15 ^ seed;
    let mut planner = Planner::new(Digest::of(&seed.to_le_bytes()), binding, 16);
    let compile = |m: &Monomials| {
        let gates = m.iter().map(|g| Pvp6Gate::from_monomials(g).unwrap());
        Arc::new(Pvp6Bank::<BITS>::new(gates.collect()).unwrap())
    };
    let (mut ids, mut words) = (Vec::new(), Vec::<Vec<u64>>::new());
    for _ in 0..6 {
        let gates = 2 + (xorshift(&mut x) % 4) as usize;
        let m = bank(&mut x, gates, BITS as u64);
        let addresses: Vec<usize> = (0..ADDRESSES)
            .map(|_| (xorshift(&mut x) % BITS as u64) as usize)
            .collect();
        words.push(addresses.iter().map(|&a| oracle(&m, a as u64)).collect());
        let direct = Addresses::Direct(addresses);
        ids.push(backend.push(&mut planner, &compile(&m), direct).unwrap());
    }
    let widths: Vec<usize> = ids.iter().map(|&id| backend.gates(id).unwrap()).collect();
    let mut compose = |deps: &[(usize, usize)], gates: usize| {
        let total: usize = deps.iter().map(|d| d.1).sum();
        let m = bank(&mut x, gates, 1 << total);
        let row = (0..ADDRESSES).map(|q| {
            let mut address = 0;
            let mut shift = 0;
            for &(d, width) in deps {
                address |= words[d][q] << shift;
                shift += width;
            }
            oracle(&m, address)
        });
        let row = row.collect();
        words.push(row);
        let composed = Addresses::Composed(deps.iter().map(|d| ids[d.0]).collect());
        ids.push(backend.push(&mut planner, &compile(&m), composed).unwrap());
    };
    for pair in 0..3 {
        // The order of the dependencies matters: the high block comes first.
        let (a, b) = (2 * pair + 1, 2 * pair);
        compose(&[(a, widths[a]), (b, widths[b])], 3);
    }
    compose(&[(6, 3), (7, 3), (8, 3)], 2);
    Case {
        plan: planner.finish().unwrap(),
        ids,
        words,
    }
}

fn binding() -> Binding {
    Binding {
        model: Digest::of(b"nir-00 synthetic bank"),
        memory: Digest::ZERO,
    }
}

fn corpus() -> (AnfBackend<BITS>, Vec<Case>) {
    let mut backend = AnfBackend::new();
    let cases = (0..24).map(|s| case(s, &mut backend, binding())).collect();
    (backend, cases)
}

fn assert_oracle(case: &Case, records: &[Record]) {
    assert_eq!(records.len(), case.words.len());
    for ((record, id), words) in records.iter().zip(&case.ids).zip(&case.words) {
        assert_eq!(record.op, *id);
        let End::Committed { output, digest } = &record.end else {
            panic!("{record:?}");
        };
        assert_eq!(output_words(output), *words);
        assert_eq!(*digest, Digest::of(output));
    }
}

#[test]
fn the_frozen_corpus_is_unchanged() {
    let (_, cases) = corpus();
    let mut c = Canonical::new("SML_NIR_00_ANF_FIXTURE_V1");
    for word in cases.iter().flat_map(|c| &c.words).flatten() {
        c.u64(*word);
    }
    assert_eq!(c.finish().to_hex(), FROZEN);
}

#[test]
fn the_serial_reference_equals_the_independent_oracle() {
    let (backend, cases) = corpus();
    for case in &cases {
        assert_oracle(case, &serial_reference(&case.plan, &backend));
    }
}

#[test]
fn scheduled_blocks_equal_the_oracle_and_the_reference() {
    let (backend, cases) = corpus();
    let plans: Vec<Plan> = cases.iter().map(|c| c.plan.clone()).collect();
    for (workers, max_in_flight, max_batch) in [(1, 1, 1), (4, 4, 1), (4, 16, 4)] {
        let limits = Limits {
            host_bytes: BUDGET,
            max_in_flight,
            max_live_ops: 64,
            max_batch,
            max_bypass: 8,
        };
        let mut s = Scheduler::new(limits, BackendClass::Cpu, binding()).unwrap();
        let run = AtomicBool::new(false);
        let results = run_threaded(&mut s, plans.clone(), &backend, workers, &run);
        for (case, result) in cases.iter().zip(results) {
            let records = result.unwrap();
            assert_oracle(case, &records);
            assert_eq!(records, serial_reference(&case.plan, &backend));
        }
        assert!(s.peak_bytes() <= BUDGET && s.held_bytes() == 0);
    }
}

#[test]
fn changed_coefficients_change_the_identity_and_invalid_blocks_are_refused() {
    let bank = |m: &[u16]| {
        let gate = Pvp6Gate::from_monomials(m).unwrap();
        Arc::new(Pvp6Bank::<BITS>::new(vec![gate; 6]).unwrap())
    };
    let mut backend = AnfBackend::new();
    let mut p = Planner::new(Digest::ZERO, binding(), 8);
    let direct = |a: &[usize]| Addresses::Direct(a.to_vec());
    let a = backend.push(&mut p, &bank(&[1]), direct(&[1, 2])).unwrap();
    let b = backend.push(&mut p, &bank(&[2]), direct(&[1, 2])).unwrap();
    let c = backend.push(&mut p, &bank(&[1]), direct(&[1])).unwrap();
    assert!(a != b && b != c && a != c);
    let mut refuse = |addresses| backend.push(&mut p, &bank(&[1]), addresses).unwrap_err();
    assert_eq!(refuse(direct(&[])), AnfPlanError::NoAddresses);
    assert_eq!(
        refuse(direct(&[0, BITS])),
        AnfPlanError::AddressOutOfRange(BITS)
    );
    let ghost = OpId(Digest::ZERO);
    assert_eq!(
        refuse(Addresses::Composed(vec![ghost])),
        AnfPlanError::UnknownBlock(ghost)
    );
    // Twelve gates cannot address a domain of ten variables.
    assert_eq!(
        refuse(Addresses::Composed(vec![a, b])),
        AnfPlanError::ShapeMismatch
    );
    assert_eq!(
        refuse(Addresses::Composed(vec![c, a])),
        AnfPlanError::ShapeMismatch
    );
    assert_eq!(p.finish().unwrap().len(), 3);
}

#[test]
fn every_bank_arm_equals_the_oracle_and_a_gpu_target_is_refused() {
    let registry = bank_registry::<BITS>();
    let names: Vec<_> = registry.entries().map(|(d, _)| d.name).collect();
    assert_eq!(names.len(), 6);
    let good = |s: &Status| matches!(s, Status::Qualified { .. });
    assert!(registry.entries().all(|(_, s)| good(s)));
    let placement = Placement {
        target: Target::Cpu,
        max_host_bytes: BUDGET,
        max_device_bytes: 0,
    };
    for name in names {
        for seed in 1..=8u64 {
            let mut x = seed;
            let count = [1, 63, 64, 65, 100, 128, 129, 7][seed as usize - 1];
            let (first, second) = (bank(&mut x, 10, BITS as u64), bank(&mut x, 3, BITS as u64));
            let compile = |m: &Monomials| {
                let gates = m.iter().map(|g| Pvp6Gate::from_monomials(g).unwrap());
                Arc::new(Pvp6Bank::<BITS>::new(gates.collect()).unwrap())
            };
            let cost = |m: &Monomials| Cost {
                implementation: name,
                revision: 1,
                device: Device::Cpu,
                class: Need {
                    operator: "",
                    target: Target::Cpu,
                    inputs: 10,
                    blocks: count,
                    size: m.iter().map(|g| g.len() as u64).sum(),
                    max_host_bytes: 0,
                    max_device_bytes: 0,
                }
                .class(),
                nanos: 1,
            };
            let mut costs = vec![cost(&first), cost(&second)];
            if costs[0].class == costs[1].class {
                costs.pop();
            }
            let costs = CostTable::freeze(costs).unwrap();
            let addresses: Vec<usize> = (0..count)
                .map(|_| (xorshift(&mut x) % BITS as u64) as usize)
                .collect();
            let words: Vec<u64> = addresses
                .iter()
                .map(|&a| oracle(&first, a as u64))
                .collect();
            let composed: Vec<u64> = words.iter().map(|&w| oracle(&second, w)).collect();

            let mut backend = AnfBackend::new();
            let mut p = Planner::new(Digest::ZERO, binding(), 8);
            let mut push = |m, a, placement| {
                backend.push_on(&mut p, &compile(m), a, placement, &registry, Some(&costs))
            };
            let direct = Addresses::Direct(addresses);
            let on_gpu = Placement {
                target: Target::Gpu,
                ..placement
            };
            let Err(AnfPlanError::NoImplementation(no)) = push(&first, direct.clone(), on_gpu)
            else {
                panic!("the bank has no GPU implementation");
            };
            assert!(no.rejected.iter().all(|r| r.1 == Rejection::OtherTarget));
            let a = push(&first, direct, placement).unwrap();
            let b = push(&second, Addresses::Composed(vec![a]), placement).unwrap();
            for id in [a, b] {
                assert_eq!(backend.selection(id).unwrap().implementation.name, name);
            }
            let case = Case {
                plan: p.finish().unwrap(),
                ids: vec![a, b],
                words: vec![words, composed],
            };
            assert_oracle(&case, &serial_reference(&case.plan, &backend));
        }
    }
}

const fn cache_limits(host_bytes: u64) -> derived::Limits {
    derived::Limits {
        host_bytes,
        storage_bytes: 1 << 20,
        max_entries: 1000,
        read_work_per_kib: 1,
    }
}

fn cache_scope() -> Scope {
    Scope {
        tenant: Digest::of(b"synthetic tenant"),
        binding: binding(),
    }
}

#[test]
fn scheduled_plans_through_the_cache_equal_the_oracle() {
    let (backend, cases) = corpus();
    let plans: Vec<Plan> = cases.iter().map(|c| c.plan.clone()).collect();
    let limits = Limits {
        host_bytes: BUDGET,
        max_in_flight: 4,
        max_live_ops: 64,
        max_batch: 2,
        max_bypass: 8,
    };
    // All 240 states, a few of them, and no room for a single reservation.
    for (host, all) in [(1 << 20, true), (12 * 1024, false), (1024, false)] {
        let mut cache = DerivedCache::new(cache_limits(host), Policy::WorkPerByte);
        cache.activate(cache_scope());
        let tenant = cache_scope().tenant;
        let mut cached = CachedBackend::new(&backend, cache, tenant);
        for plan in &plans {
            cached.declare(plan).unwrap();
        }
        for _ in 0..2 {
            let mut s = Scheduler::new(limits, BackendClass::Cpu, binding()).unwrap();
            let run = AtomicBool::new(false);
            let results = run_threaded(&mut s, plans.clone(), &cached, 4, &run);
            for (case, result) in cases.iter().zip(results) {
                assert_oracle(case, &result.unwrap());
            }
        }
        let cache = cached.cache();
        let c = cache.counters();
        assert!(c.peak_bytes <= host && cache.held_bytes() <= host);
        // The second run is served entirely when everything fits.
        assert_eq!(c.hits == 240, all, "{c:?}");
    }
}

/// Requests over the 240 states of the corpus. The seeds are fixed.
fn requests(name: &str) -> Vec<usize> {
    let mut x = 0x5851_f42d_4c95_7f2d;
    let mut below = |n: u64| (xorshift(&mut x) % n) as usize;
    (0..1200)
        .map(|i| match name {
            "uniform" => below(240),
            // Four requests in five go to a fifth of the plans.
            "skewed" if below(5) > 0 => below(48),
            "skewed" => below(240),
            // Final results only, always in the same order.
            "roots in a loop" => (i % 24) * 10 + 9,
            // The popular plans change every 200 requests.
            "moving" => (i / 200 * 40 + below(40)) % 240,
            _ => unreachable!(),
        })
        .collect()
}

/// Frozen monomial evaluations: trace, KiB, then first and second pass with
/// recency, first and second pass with work per byte. Lower is less work.
const WORK: [(&str, u64, [u64; 4]); 16] = [
    ("uniform", 16, [10543000, 10543000, 10079300, 10065300]),
    ("uniform", 48, [8248800, 8182800, 6878900, 6590000]),
    ("uniform", 96, [4997800, 4683400, 3194400, 2249600]),
    ("uniform", 256, [883700, 0, 883700, 0]),
    ("skewed", 16, [7640700, 7607500, 5398500, 5229100]),
    ("skewed", 48, [3080100, 2953900, 2289800, 1997800]),
    ("skewed", 96, [1534000, 1285100, 1195500, 679100]),
    ("skewed", 256, [831100, 0, 831100, 0]),
    (
        "roots in a loop",
        16,
        [42690500, 42660000, 43583500, 43869000],
    ),
    (
        "roots in a loop",
        48,
        [41088200, 41025000, 19309300, 11824800],
    ),
    ("roots in a loop", 96, [41088200, 41025000, 931700, 0]),
    ("roots in a loop", 256, [883700, 0, 883700, 0]),
    ("moving", 16, [5742100, 5742100, 4192100, 3641100]),
    ("moving", 48, [883700, 882500, 1589300, 1228100]),
    ("moving", 96, [883700, 880900, 1071800, 759100]),
    ("moving", 256, [883700, 0, 883700, 0]),
];

#[test]
fn both_policies_are_exact_and_their_work_is_frozen() {
    let (backend, cases) = corpus();
    let words: Vec<&Vec<u64>> = cases.iter().flat_map(|c| &c.words).collect();
    let tenant = cache_scope().tenant;
    let mut source = PlanSource::new(&backend);
    let mut ids: Vec<DerivedId> = Vec::new();
    let mut recipes = Vec::new();
    for case in &cases {
        ids.extend(source.add(&case.plan, tenant).unwrap());
        recipes.extend(derived::recipes(&case.plan, tenant).unwrap());
    }
    let measure = |trace: &str, host: u64, policy: Policy| {
        let mut cache = DerivedCache::new(cache_limits(host), policy);
        cache.activate(cache_scope());
        cache.declare(&recipes).unwrap();
        let requests = requests(trace);
        let mut before = 0;
        [(), ()].map(|()| {
            for &r in &requests {
                let found = cache.fetch(&cache_scope(), ids[r], &source).unwrap();
                assert_eq!(output_words(&found), *words[r]);
            }
            let c = cache.counters();
            assert!(c.peak_bytes <= host);
            let pass = c.rebuilt_work - before;
            before = c.rebuilt_work;
            pass
        })
    };
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                while let Some((trace, kib, expected)) = WORK.get(next.fetch_add(1, Relaxed)) {
                    let [a, b] = measure(trace, kib * 1024, Policy::Recency);
                    let [c, d] = measure(trace, kib * 1024, Policy::WorkPerByte);
                    assert_eq!([a, b, c, d], *expected, "{trace}, {kib} KiB");
                }
            });
        }
    });
}

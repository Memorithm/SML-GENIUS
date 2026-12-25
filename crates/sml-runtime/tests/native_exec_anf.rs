//! NIR-01 on the existing PVP6 gate banks. The oracle evaluates the monomial
//! lists directly: it shares no code with the bank, the backend or the
//! scheduler. The corpus and its digests are the frozen NIR-00 fixture.
use sml_core::pvp6_executor::{Pvp6Bank, Pvp6Gate};
use sml_core::tutor::hash::{Canonical, Digest};
use sml_runtime::native_exec::{
    anf::{output_words, Addresses, AnfBackend, AnfPlanError},
    run_threaded, serial_reference, BackendClass, Binding, End, Limits, OpId, Plan, Planner,
    Record, Scheduler,
};
use std::sync::{atomic::AtomicBool, Arc};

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

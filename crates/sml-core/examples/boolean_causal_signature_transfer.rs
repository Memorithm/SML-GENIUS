//! SML-BCD/14 topology-signature transfer panel, frozen in source before
//! any timing is collected. Offline research only: no runtime selection.
//!
//! Families. Four topology kinds, four seeded instances each (16 families):
//! - local: ring, gate i reads states i and i+1 (mod width) and the input;
//!   the seed only changes initial state and input data, so all local
//!   families share signatures (a deliberate positive-transfer sanity case);
//! - shuffled: each gate reads two seeded uniform random states;
//! - clustered: blocks of 8 states, each gate reads two seeded states of
//!   its own block;
//! - hub: four seeded hub states; each gate reads itself and one hub.
//!
//! Every gate has fan-in 3 (two states + input) and the function
//! `s_a ^ (s_b & x)`, whose ANF makes all three inputs essential. (The
//! BCD-12 fan-in-3 table reduces to `s_a ^ x ^ s_a x`: its second state is
//! inessential, which would make every kind look like self-feedback.)
//!
//! Grid per family: width {64, 256} x horizon {16, 64} x sources {1, 16, 64}.
//! Each sample: one untimed warm-up pair checked for equality, then the
//! seven alternating scalar/packed timing pairs of BCD-12/13.
//!
//! Frozen splits, evaluated with `audit_transfer`:
//! - A (seed held out): seeds 0, 1 TRAIN, seeds 2, 3 held out, all kinds.
//! - B (kind held out): for each kind, TRAIN on all instances of the other
//!   three kinds and hold out every instance of that kind.
//!
//! Wall-clock numbers are host-specific and unattested unless the workflow
//! provenance is retained. No performance assertion.
use sml_core::anf_local::{LocalAnfGate, LocalAnfNetwork};
use sml_core::boolean_causal_dispatch::{TimingPair, REPEATS};
use sml_core::boolean_causal_intervention::{intervene, MAX_GATE_EVALUATIONS};
use sml_core::boolean_causal_packed::intervene_packed;
use sml_core::boolean_causal_signature::{audit_transfer, signature, Sample, TransferReport};
use std::hint::black_box;
use std::time::Instant;

const KINDS: [Kind; 4] = [Kind::Local, Kind::Shuffled, Kind::Clustered, Kind::Hub];
const SEEDS: [u64; 4] = [0, 1, 2, 3];
const TRAIN_SEEDS: [u64; 2] = [0, 1];
const WIDTHS: [usize; 2] = [64, 256];
const HORIZONS: [usize; 2] = [16, 64];
const SOURCES: [usize; 3] = [1, 16, 64];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Local,
    Shuffled,
    Clustered,
    Hub,
}

impl Kind {
    fn id(self) -> u64 {
        match self {
            Kind::Local => 0,
            Kind::Shuffled => 1,
            Kind::Clustered => 2,
            Kind::Hub => 3,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Kind::Local => "local",
            Kind::Shuffled => "shuffled",
            Kind::Clustered => "clustered",
            Kind::Hub => "hub",
        }
    }
}

fn family(kind: Kind, seed: u64) -> u64 {
    kind.id() * 16 + seed
}

fn rng(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// Two distinct state sources for gate `i`.
fn wiring(kind: Kind, width: usize, i: usize, hubs: &[usize], state: &mut u64) -> [usize; 2] {
    let pick = |state: &mut u64, lo: usize, len: usize, avoid: Option<usize>| loop {
        let v = lo + (rng(state) % len as u64) as usize;
        if Some(v) != avoid {
            return v;
        }
    };
    match kind {
        Kind::Local => [i, (i + 1) % width],
        Kind::Shuffled => {
            let a = pick(state, 0, width, None);
            [a, pick(state, 0, width, Some(a))]
        }
        Kind::Clustered => {
            let lo = i / 8 * 8;
            let a = pick(state, lo, 8, None);
            [a, pick(state, lo, 8, Some(a))]
        }
        Kind::Hub => {
            let hub = hubs[(rng(state) % hubs.len() as u64) as usize];
            if hub == i {
                [
                    i,
                    hubs[(hubs.iter().position(|&h| h == hub).unwrap() + 1) % hubs.len()],
                ]
            } else {
                [i, hub]
            }
        }
    }
}

fn network(kind: Kind, seed: u64, width: usize) -> LocalAnfNetwork {
    let mut state = (seed << 32) ^ (kind.id() << 48) ^ width as u64;
    let mut hubs = Vec::new();
    while hubs.len() < 4 {
        let h = (rng(&mut state) % width as u64) as usize;
        if !hubs.contains(&h) {
            hubs.push(h);
        }
    }
    // s_a ^ (s_b & x): ANF a0 + a1 a2, every input essential.
    let table: Vec<_> = (0..8_usize).map(|a| (a & 1 != 0) ^ (a & 6 == 6)).collect();
    let gates = (0..width)
        .map(|i| {
            let [a, b] = wiring(kind, width, i, &hubs, &mut state);
            LocalAnfGate::from_truth_table(vec![a, b, width], &table, width + 1)
                .expect("fixed fan-in-3 gate")
        })
        .collect();
    let readout =
        LocalAnfGate::from_truth_table(vec![0, width - 1], &[false, true, true, false], width + 1)
            .expect("fixed readout");
    LocalAnfNetwork::new(width, gates, readout).expect("fixed network")
}

fn time_pair(
    network: &LocalAnfNetwork,
    initial: &[bool],
    inputs: &[bool],
    sources: &[usize],
    scalar_first: bool,
) -> TimingPair {
    let scalar = || {
        let start = Instant::now();
        let r = black_box(intervene(
            network,
            initial,
            inputs,
            sources,
            MAX_GATE_EVALUATIONS,
        ));
        (
            start.elapsed().as_nanos() as u64,
            r.expect("valid scalar panel"),
        )
    };
    let packed = || {
        let start = Instant::now();
        let r = black_box(intervene_packed(
            network,
            initial,
            inputs,
            sources,
            MAX_GATE_EVALUATIONS,
        ));
        (
            start.elapsed().as_nanos() as u64,
            r.expect("valid packed panel"),
        )
    };
    let ((st, a), (pt, b)) = if scalar_first {
        let s = scalar();
        (s, packed())
    } else {
        let p = packed();
        (scalar(), p)
    };
    assert_eq!(a, b.logical, "scalar/packed output equivalence");
    TimingPair {
        scalar_ns: st.max(1),
        packed_ns: pt.max(1),
    }
}

fn print_report(split: &str, held_out: &str, r: &TransferReport) {
    println!(
        "#report,{split},{held_out},{},{},{},{},{},{}",
        r.held_out,
        r.eligible,
        r.packed_recommended,
        r.false_admissions,
        r.missed_opportunities,
        r.abstentions
    );
}

fn main() {
    println!("kind,seed,family,width,horizon,sources,signature_hash,wins_of_7,median_scalar_ns,median_packed_ns");
    let mut samples: Vec<(Kind, u64, Sample)> = Vec::new();
    for kind in KINDS {
        for seed in SEEDS {
            for width in WIDTHS {
                let net = network(kind, seed, width);
                let mut data = seed ^ 0xa5a5_0000 ^ width as u64;
                let initial: Vec<_> = (0..width).map(|_| rng(&mut data) & 1 == 1).collect();
                for horizon in HORIZONS {
                    let inputs: Vec<_> = (0..horizon).map(|_| rng(&mut data) & 1 == 1).collect();
                    for count in SOURCES {
                        let sources: Vec<_> = (0..count).rev().collect();
                        let sig =
                            signature(&net, &initial, &inputs, &sources, MAX_GATE_EVALUATIONS)
                                .expect("fixed signature panel");
                        time_pair(&net, &initial, &inputs, &sources, true);
                        let pairs: [TimingPair; REPEATS] = core::array::from_fn(|repeat| {
                            time_pair(&net, &initial, &inputs, &sources, repeat % 2 == 0)
                        });
                        let wins = pairs
                            .iter()
                            .filter(|p| u128::from(p.packed_ns) * 10 <= u128::from(p.scalar_ns) * 9)
                            .count();
                        let median = |f: fn(&TimingPair) -> u64| {
                            let mut v: Vec<_> = pairs.iter().map(f).collect();
                            v.sort_unstable();
                            v[REPEATS / 2]
                        };
                        let mut h = 0xcbf2_9ce4_8422_2325_u64;
                        for byte in format!("{sig:?}").bytes() {
                            h = (h ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
                        }
                        println!(
                            "{},{seed},{},{width},{horizon},{count},{h:016x},{wins},{},{}",
                            kind.name(),
                            family(kind, seed),
                            median(|p| p.scalar_ns),
                            median(|p| p.packed_ns),
                        );
                        samples.push((
                            kind,
                            seed,
                            Sample {
                                family: family(kind, seed),
                                signature: sig,
                                pairs,
                            },
                        ));
                    }
                }
            }
        }
    }
    println!("#report,split,held_out,n,eligible,packed_recommended,false_admissions,missed_opportunities,abstentions");
    let split = |keep: &dyn Fn(Kind, u64) -> bool| -> Vec<Sample> {
        samples
            .iter()
            .filter(|(k, s, _)| keep(*k, *s))
            .map(|(_, _, x)| x.clone())
            .collect()
    };
    let train = split(&|_, s| TRAIN_SEEDS.contains(&s));
    let held = split(&|_, s| !TRAIN_SEEDS.contains(&s));
    print_report(
        "A_seed",
        "all",
        &audit_transfer(&train, &held).expect("split A"),
    );
    for kind in KINDS {
        let held = split(&|k, s| k == kind && !TRAIN_SEEDS.contains(&s));
        print_report(
            "A_seed",
            kind.name(),
            &audit_transfer(&train, &held).expect("split A kind"),
        );
    }
    for kind in KINDS {
        let train = split(&|k, _| k != kind);
        let held = split(&|k, _| k == kind);
        print_report(
            "B_kind",
            kind.name(),
            &audit_transfer(&train, &held).expect("split B"),
        );
    }
}

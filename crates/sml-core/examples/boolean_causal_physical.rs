//! BCD-12: fixed paired scalar/packed wall-clock panel.
//! Includes report construction; excludes fixture construction and comparison.
//! One process, single thread, no performance assertion in CI.

use sml_core::anf_local::{LocalAnfGate, LocalAnfNetwork};
use sml_core::boolean_causal_intervention::{intervene, InterventionReport, MAX_GATE_EVALUATIONS};
use sml_core::boolean_causal_packed::intervene_packed;
use std::hint::black_box;
use std::time::Instant;

const REPEATS: usize = 7;

fn fixture(width: usize, fan_in: usize) -> LocalAnfNetwork {
    let gates = (0..width)
        .map(|i| {
            let mut wiring: Vec<_> = (0..fan_in - 1).map(|j| (i + j) % width).collect();
            wiring.push(width);
            let table: Vec<_> = (0..1_usize << fan_in)
                .map(|a| {
                    let feedback = a & 1 != 0;
                    let nonlinear = a & 6 == 6;
                    let tail = a & (1 << (fan_in - 1)) != 0;
                    feedback ^ nonlinear ^ (tail && a.count_ones() % 2 == 1)
                })
                .collect();
            LocalAnfGate::from_truth_table(wiring, &table, width + 1).unwrap()
        })
        .collect();
    let readout =
        LocalAnfGate::from_truth_table(vec![0, width - 1], &[false, true, true, false], width + 1)
            .unwrap();
    LocalAnfNetwork::new(width, gates, readout).unwrap()
}

fn digest(report: &InterventionReport) -> u64 {
    // Diagnostic deterministic checksum, not a cryptographic certificate.
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    let mut add = |value: u64| {
        hash ^= value;
        hash = hash.wrapping_mul(0x100_0000_01b3);
    };
    add(report.width as u64);
    add(report.horizon as u64);
    for effect in &report.effects {
        add(effect.source as u64);
        for step in &effect.steps {
            add(step.depth as u64);
            add(u64::from(step.readout_changed));
            add(step.changed.len() as u64);
            for &coordinate in &step.changed {
                add(coordinate as u64);
            }
        }
    }
    hash
}

fn scalar(
    network: &LocalAnfNetwork,
    initial: &[bool],
    inputs: &[bool],
    sources: &[usize],
) -> (u128, InterventionReport) {
    let start = Instant::now();
    let report =
        black_box(intervene(network, initial, inputs, sources, MAX_GATE_EVALUATIONS).unwrap());
    (start.elapsed().as_nanos(), report)
}

fn packed(
    network: &LocalAnfNetwork,
    initial: &[bool],
    inputs: &[bool],
    sources: &[usize],
) -> (u128, InterventionReport, u64) {
    let start = Instant::now();
    let report = black_box(
        intervene_packed(network, initial, inputs, sources, MAX_GATE_EVALUATIONS).unwrap(),
    );
    let elapsed = start.elapsed().as_nanos();
    (elapsed, report.logical, report.word_gate_evaluations)
}

fn main() {
    println!("width,fan_in,horizon,sources,repeat,first,scalar_ns,packed_ns,logical_gates,word_gates,changed_coordinates,digest");
    for width in [16, 64, 128, 256] {
        for fan_in in [3, 8] {
            let network = fixture(width, fan_in);
            let initial: Vec<_> = (0..width).map(|i| i % 3 == 0).collect();
            for horizon in [16, 64] {
                let inputs: Vec<_> = (0..horizon).map(|i| i % 5 < 3).collect();
                for count in [1, 4, 16, 32, 63, 64, 128, 256] {
                    if count > width {
                        continue;
                    }
                    let sources: Vec<_> = (0..count).rev().collect();
                    // Warm both implementations before timing the seven pairs.
                    let (_, a) = scalar(&network, &initial, &inputs, &sources);
                    let (_, b, _) = packed(&network, &initial, &inputs, &sources);
                    assert_eq!(a, b);
                    drop((a, b));
                    for repeat in 0..REPEATS {
                        let (scalar_ns, a, packed_ns, b, word_gates) = if repeat % 2 == 0 {
                            let (st, a) = scalar(&network, &initial, &inputs, &sources);
                            let (pt, b, w) = packed(&network, &initial, &inputs, &sources);
                            (st, a, pt, b, w)
                        } else {
                            let (pt, b, w) = packed(&network, &initial, &inputs, &sources);
                            let (st, a) = scalar(&network, &initial, &inputs, &sources);
                            (st, a, pt, b, w)
                        };
                        assert_eq!(a, b);
                        let changed: usize = a
                            .effects
                            .iter()
                            .flat_map(|e| &e.steps)
                            .map(|s| s.changed.len())
                            .sum();
                        let first = if repeat % 2 == 0 { "scalar" } else { "packed" };
                        println!(
                            "{width},{fan_in},{horizon},{count},{repeat},{first},{scalar_ns},{packed_ns},{},{word_gates},{changed},{:016x}",
                            a.gate_evaluations,
                            digest(&a)
                        );
                    }
                }
            }
        }
    }
}

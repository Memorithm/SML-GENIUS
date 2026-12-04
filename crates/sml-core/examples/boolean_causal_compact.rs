//! BCD-27: controlled report shapes, not a causal model benchmark.
use sml_core::boolean_causal_compact::CompactReport;
use sml_core::boolean_causal_intervention::{InterventionReport, SourceEffect, StepEffect};
use std::hint::black_box;
use std::mem::size_of;
use std::time::Instant;

fn fixture(width: usize, horizon: usize, sources: usize, pattern: usize) -> InterventionReport {
    InterventionReport {
        width,
        horizon,
        gate_evaluations: (sources as u64 + 1) * horizon as u64 * (width as u64 + 1),
        effects: (0..sources)
            .rev()
            .map(|source| SourceEffect {
                source,
                steps: (1..=horizon)
                    .map(|depth| {
                        let changed = match pattern {
                            0 if depth > 1 => vec![],
                            0 | 1 => vec![source],
                            2 => vec![(source + depth) % width],
                            _ => (0..width)
                                .filter(|i| (i + depth + source) % 3 != 0)
                                .collect(),
                        };
                        StepEffect {
                            depth,
                            readout_changed: if pattern == 0 {
                                depth == 1
                            } else {
                                pattern >= 2 && depth % 2 == 0
                            },
                            changed,
                        }
                    })
                    .collect(),
            })
            .collect(),
    }
}

fn owned_bytes(report: &InterventionReport) -> usize {
    size_of::<InterventionReport>()
        + report.effects.capacity() * size_of::<SourceEffect>()
        + report
            .effects
            .iter()
            .map(|effect| {
                effect.steps.capacity() * size_of::<StepEffect>()
                    + effect
                        .steps
                        .iter()
                        .map(|step| step.changed.capacity() * size_of::<usize>())
                        .sum::<usize>()
            })
            .sum::<usize>()
}

fn main() {
    println!("width,horizon,sources,pattern,repeat,raw_bytes,compact_bytes,owned_bytes,retained_bytes,encode_ns,decode_ns");
    for width in [32, 128, 256] {
        for horizon in [16, 128] {
            for sources in [1, 16] {
                for pattern in 0..4 {
                    let report = fixture(width, horizon, sources, pattern);
                    // Explicit comparison format: 10-byte header, one byte per
                    // source, implicit depth, u16 count + readout byte per
                    // step, and one byte per changed coordinate.
                    let raw = 10
                        + sources
                        + report
                            .effects
                            .iter()
                            .flat_map(|e| &e.steps)
                            .map(|s| 3 + s.changed.len())
                            .sum::<usize>();
                    let owned = owned_bytes(&report);
                    assert_eq!(
                        CompactReport::encode(&report).unwrap().decode().unwrap(),
                        report
                    );
                    for repeat in 0..7 {
                        let start = Instant::now();
                        let compact = black_box(CompactReport::encode(black_box(&report)).unwrap());
                        let encode = start.elapsed().as_nanos();
                        let start = Instant::now();
                        let decoded = black_box(compact.decode().unwrap());
                        let decode = start.elapsed().as_nanos();
                        assert_eq!(decoded, report);
                        let retained = size_of::<CompactReport>() + compact.capacity_bytes();
                        println!("{width},{horizon},{sources},{pattern},{repeat},{raw},{},{owned},{retained},{encode},{decode}", compact.as_bytes().len());
                    }
                }
            }
        }
    }
}

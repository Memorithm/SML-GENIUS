//! BCD-29: matched legacy and adaptive payloads on controlled reports.
use sml_core::boolean_causal_compact::CompactReport;
use sml_core::boolean_causal_intervention::{InterventionReport, SourceEffect, StepEffect};
use std::hint::black_box;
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

fn main() {
    println!("width,horizon,sources,pattern,repeat,raw_bytes,legacy_bytes,adaptive_bytes,convert_ns,decode_ns");
    for width in [32, 128, 256] {
        for horizon in [16, 128] {
            for sources in [1, 16] {
                for pattern in 0..4 {
                    let report = fixture(width, horizon, sources, pattern);
                    let raw = 10
                        + sources
                        + report
                            .effects
                            .iter()
                            .flat_map(|e| &e.steps)
                            .map(|s| 3 + s.changed.len())
                            .sum::<usize>();
                    let legacy = CompactReport::encode(&report).unwrap();
                    for repeat in 0..7 {
                        let input = legacy.clone();
                        let start = Instant::now();
                        let adaptive = black_box(input.into_adaptive().unwrap());
                        let convert = start.elapsed().as_nanos();
                        let start = Instant::now();
                        let decoded = black_box(adaptive.decode().unwrap());
                        let decode = start.elapsed().as_nanos();
                        assert_eq!(decoded, report);
                        assert_eq!(adaptive, CompactReport::encode_adaptive(&report).unwrap());
                        assert!(adaptive.as_bytes().len() <= raw);
                        assert!(adaptive.as_bytes().len() <= legacy.as_bytes().len());
                        println!("{width},{horizon},{sources},{pattern},{repeat},{raw},{},{},{convert},{decode}",
                            legacy.as_bytes().len(), adaptive.as_bytes().len());
                    }
                }
            }
        }
    }
}

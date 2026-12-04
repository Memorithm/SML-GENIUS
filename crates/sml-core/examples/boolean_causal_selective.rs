//! BCD-30: compare selective causal summaries against full decoding.
use sml_core::boolean_causal_compact::{CompactReport, CoordinateSummary, SourceSummary};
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

fn summarize_full(
    report: &InterventionReport,
    source: usize,
    lo: usize,
    hi: usize,
) -> SourceSummary {
    let steps = &report.effects.iter().find(|e| e.source == source).unwrap().steps[lo - 1..hi];
    let mut coordinates = vec![None; report.width];
    let mut summary = SourceSummary {
        source,
        first_depth: lo,
        last_depth: hi,
        state_changed_steps: 0,
        readout_changed_steps: 0,
        first_effect_depth: None,
        last_effect_depth: None,
        max_changed_coordinates: 0,
        coordinates: Vec::new(),
    };
    for step in steps {
        if !step.changed.is_empty() {
            summary.state_changed_steps += 1;
        }
        if step.readout_changed {
            summary.readout_changed_steps += 1;
        }
        if !step.changed.is_empty() || step.readout_changed {
            summary.first_effect_depth.get_or_insert(step.depth);
            summary.last_effect_depth = Some(step.depth);
        }
        summary.max_changed_coordinates = summary.max_changed_coordinates.max(step.changed.len());
        for &i in &step.changed {
            let item = coordinates[i].get_or_insert(CoordinateSummary {
                coordinate: i,
                changed_steps: 0,
                first_depth: step.depth,
                last_depth: step.depth,
            });
            item.changed_steps += 1;
            item.last_depth = step.depth;
        }
    }
    summary.coordinates = coordinates.into_iter().flatten().collect();
    summary
}

fn run(
    compact: &CompactReport,
    source: usize,
    lo: usize,
    hi: usize,
    selective: bool,
) -> (u128, SourceSummary) {
    let start = Instant::now();
    let summary = if selective {
        compact.summarize_source(source, lo, hi).unwrap()
    } else {
        summarize_full(&compact.decode().unwrap(), source, lo, hi)
    };
    (start.elapsed().as_nanos(), black_box(summary))
}

fn main() {
    println!("width,horizon,sources,pattern,format,window,repeat,first,full_ns,selective_ns,bytes,coordinates");
    for width in [32, 128, 256] {
        for horizon in [16, 128] {
            for sources in [1, 16] {
                for pattern in 0..4 {
                    let report = fixture(width, horizon, sources, pattern);
                    for (format, compact) in [
                        (1, CompactReport::encode(&report).unwrap()),
                        (2, CompactReport::encode_adaptive(&report).unwrap()),
                    ] {
                        for (window, lo, hi) in [
                            (0, 1, horizon),
                            (1, horizon / 2, horizon / 2 + 3),
                        ] {
                            let source = sources / 2;
                            let oracle = summarize_full(&report, source, lo, hi);
                            let (_, a) = run(&compact, source, lo, hi, false);
                            let (_, b) = run(&compact, source, lo, hi, true);
                            assert_eq!(a, oracle);
                            assert_eq!(b, oracle);
                            for repeat in 0..7 {
                                let (full, selective, a, b) = if repeat % 2 == 0 {
                                    let (full, a) = run(&compact, source, lo, hi, false);
                                    let (selective, b) = run(&compact, source, lo, hi, true);
                                    (full, selective, a, b)
                                } else {
                                    let (selective, b) = run(&compact, source, lo, hi, true);
                                    let (full, a) = run(&compact, source, lo, hi, false);
                                    (full, selective, a, b)
                                };
                                assert_eq!(a, oracle);
                                assert_eq!(b, oracle);
                                let first = if repeat % 2 == 0 { "full" } else { "selective" };
                                println!("{width},{horizon},{sources},{pattern},{format},{window},{repeat},{first},{full},{selective},{},{}",
                                    compact.as_bytes().len(), b.coordinates.len());
                            }
                        }
                    }
                }
            }
        }
    }
}

//! BCD-31: amortization of a validated immutable source index.
use sml_core::boolean_causal_compact::{
    CompactReport, CoordinateSummary, SourceIndex, SourceSummary,
};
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
    let steps = &report
        .effects
        .iter()
        .find(|e| e.source == source)
        .unwrap()
        .steps[lo - 1..hi];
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

type Query = (usize, usize, usize);

fn linear(compact: &CompactReport, queries: &[Query]) -> (u128, Vec<SourceSummary>) {
    let start = Instant::now();
    let results = queries
        .iter()
        .map(|&(source, lo, hi)| black_box(compact.summarize_source(source, lo, hi).unwrap()))
        .collect();
    (start.elapsed().as_nanos(), results)
}

fn indexed(compact: &CompactReport, queries: &[Query]) -> (u128, u128, Vec<SourceSummary>) {
    let start = Instant::now();
    let index = black_box(SourceIndex::new(compact.as_bytes()).unwrap());
    let build = start.elapsed().as_nanos();
    let start = Instant::now();
    let results = queries
        .iter()
        .map(|&(source, lo, hi)| black_box(index.summarize_source(source, lo, hi).unwrap()))
        .collect();
    (build, start.elapsed().as_nanos(), results)
}

fn main() {
    println!("width,horizon,sources,pattern,format,queries,repeat,first,linear_ns,build_ns,query_ns,bytes,index_bytes");
    for width in [32, 128, 256] {
        for horizon in [16, 128] {
            for sources in [1, 16] {
                for pattern in 0..4 {
                    let report = fixture(width, horizon, sources, pattern);
                    for (format, compact) in [
                        (1, CompactReport::encode(&report).unwrap()),
                        (2, CompactReport::encode_adaptive(&report).unwrap()),
                    ] {
                        for count in [1, 8, 32] {
                            let queries: Vec<_> = (0..count)
                                .map(|q| {
                                    let source = (q * 7 + 3) % sources;
                                    if q % 2 == 0 {
                                        (source, 1, horizon)
                                    } else {
                                        let lo = 1 + (q * 11) % (horizon - 3);
                                        (source, lo, lo + 3)
                                    }
                                })
                                .collect();
                            let oracle: Vec<_> = queries
                                .iter()
                                .map(|&(source, lo, hi)| summarize_full(&report, source, lo, hi))
                                .collect();
                            let (_, a) = linear(&compact, &queries);
                            let (_, _, b) = indexed(&compact, &queries);
                            assert_eq!(a, oracle);
                            assert_eq!(b, oracle);
                            let index = SourceIndex::new(compact.as_bytes()).unwrap();
                            assert_eq!(index.offset_bytes(), 2048);
                            let source_bytes: usize =
                                (0..sources).map(|s| index.source_bytes(s).unwrap()).sum();
                            assert_eq!(source_bytes + 10 + sources, compact.as_bytes().len());
                            for repeat in 0..7 {
                                let (scan, build, query, a, b) = if repeat % 2 == 0 {
                                    let (scan, a) = linear(&compact, &queries);
                                    let (build, query, b) = indexed(&compact, &queries);
                                    (scan, build, query, a, b)
                                } else {
                                    let (build, query, b) = indexed(&compact, &queries);
                                    let (scan, a) = linear(&compact, &queries);
                                    (scan, build, query, a, b)
                                };
                                assert_eq!(a, oracle);
                                assert_eq!(b, oracle);
                                let first = if repeat % 2 == 0 { "linear" } else { "indexed" };
                                println!("{width},{horizon},{sources},{pattern},{format},{count},{repeat},{first},{scan},{build},{query},{},{}",
                                    compact.as_bytes().len(), index.offset_bytes());
                            }
                        }
                    }
                }
            }
        }
    }
}

//! BCD-33: exact reverse causal retrieval with and without a membership index.
use sml_core::boolean_causal_compact::{CompactReport, EffectTarget, InverseIndex, SourceHit};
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

type Query = (EffectTarget, usize, usize);

fn oracle(
    report: &InterventionReport,
    target: EffectTarget,
    lo: usize,
    hi: usize,
) -> Vec<SourceHit> {
    let mut hits = Vec::new();
    for effect in &report.effects {
        let mut depths = effect.steps[lo - 1..hi]
            .iter()
            .filter(|s| match target {
                EffectTarget::Coordinate(i) => s.changed.contains(&i),
                EffectTarget::Readout => s.readout_changed,
            })
            .map(|s| s.depth);
        if let Some(first) = depths.next() {
            let mut last = first;
            let mut count = 1;
            for depth in depths {
                count += 1;
                last = depth;
            }
            hits.push(SourceHit {
                source: effect.source,
                changed_steps: count,
                first_depth: first,
                last_depth: last,
            });
        }
    }
    hits.sort_by_key(|hit| hit.source);
    hits
}

fn linear(compact: &CompactReport, queries: &[Query]) -> (u128, Vec<Vec<SourceHit>>) {
    let start = Instant::now();
    let results = queries
        .iter()
        .map(|&(target, lo, hi)| black_box(compact.sources_for(target, lo, hi).unwrap()))
        .collect();
    (start.elapsed().as_nanos(), results)
}

fn indexed(compact: &CompactReport, queries: &[Query]) -> (u128, u128, Vec<Vec<SourceHit>>) {
    let start = Instant::now();
    let index = black_box(InverseIndex::new(compact.as_bytes()).unwrap());
    let build = start.elapsed().as_nanos();
    let start = Instant::now();
    let results = queries
        .iter()
        .map(|&(target, lo, hi)| black_box(index.sources_for(target, lo, hi).unwrap()))
        .collect();
    (build, start.elapsed().as_nanos(), results)
}

fn main() {
    println!("width,horizon,sources,pattern,format,queries,repeat,first,linear_ns,build_ns,query_ns,bytes,index_bytes,candidates,hits");
    for width in [32, 128, 256] {
        for horizon in [16, 128] {
            for sources in [1, 16, 32] {
                for pattern in 0..4 {
                    let report = fixture(width, horizon, sources, pattern);
                    for (format, compact) in [
                        (1, CompactReport::encode(&report).unwrap()),
                        (2, CompactReport::encode_adaptive(&report).unwrap()),
                    ] {
                        for count in [1, 8, 32] {
                            let queries: Vec<_> = (0..count)
                                .map(|q| {
                                    let target = if q % 4 == 3 {
                                        EffectTarget::Readout
                                    } else {
                                        EffectTarget::Coordinate((q * 13 + 19) % width)
                                    };
                                    if q % 2 == 0 {
                                        (target, 1, horizon)
                                    } else {
                                        let lo = 1 + (q * 11) % (horizon - 3);
                                        (target, lo, lo + 3)
                                    }
                                })
                                .collect();
                            let expected: Vec<_> = queries
                                .iter()
                                .map(|&(target, lo, hi)| oracle(&report, target, lo, hi))
                                .collect();
                            let (_, a) = linear(&compact, &queries);
                            let (_, _, b) = indexed(&compact, &queries);
                            assert_eq!(a, expected);
                            assert_eq!(b, expected);
                            let index = InverseIndex::new(compact.as_bytes()).unwrap();
                            assert_eq!(index.index_bytes(), 10272);
                            let candidates: usize = queries
                                .iter()
                                .map(|&(target, _, _)| {
                                    let count = index.candidate_count(target).unwrap();
                                    assert_eq!(count, oracle(&report, target, 1, horizon).len());
                                    count
                                })
                                .sum();
                            let hits: usize = expected.iter().map(Vec::len).sum();
                            assert!(hits <= candidates);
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
                                assert_eq!(a, expected);
                                assert_eq!(b, expected);
                                let first = if repeat % 2 == 0 { "linear" } else { "indexed" };
                                println!("{width},{horizon},{sources},{pattern},{format},{count},{repeat},{first},{scan},{build},{query},{},{},{candidates},{hits}",
                                    compact.as_bytes().len(), index.index_bytes());
                            }
                        }
                    }
                }
            }
        }
    }
}

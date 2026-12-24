//! Synthetic CPU qualification of the native wide ANF pruning modes.
use sml_core::anf_wide_sparse::{WideAnfGate, WideAnfLimits, WideAnfPruningPolicy};
use std::collections::BTreeSet;
use std::hint::black_box;
use std::time::Instant;
fn next(s: &mut u64) -> u64 {
    *s = s.wrapping_add(0x9e3779b97f4a7c15);
    let mut z = *s;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    z ^ (z >> 31)
}

fn main() {
    let mut verified = 0;
    for k in [256usize, 1024] {
        let mut seed = 0x9fe5abc9 + k as u64;
        let mut uniq = BTreeSet::new();
        uniq.insert(vec![]);
        while uniq.len() < 1024 {
            let g = (next(&mut seed) % 16) as usize;
            let mut t = vec![g * 3, g * 3 + 1, g * 3 + 2];
            let deg = 4 + (next(&mut seed) % 9) as usize;
            while t.len() < deg {
                let x = 48 + (next(&mut seed) % ((k - 48) as u64)) as usize;
                if !t.contains(&x) {
                    t.push(x)
                }
            }
            t.sort_unstable();
            uniq.insert(t);
        }
        let g = WideAnfGate::from_monomials(
            (0..k).collect(),
            uniq.into_iter().collect(),
            k,
            WideAnfLimits::new(1024, 2048, 1 << 20, 1 << 20, 1 << 18),
        )
        .unwrap();
        let plan = g.prepare_pruning(1 << 20).unwrap();
        let mut scratch = vec![0; g.scratch_words()];
        for dist in [
            "half",
            "quarter",
            "eighth",
            "dense",
            "structured-zero",
            "mixture",
        ] {
            let mut x = Vec::with_capacity(1024);
            for b in 0..1024 {
                let v = (0..k)
                    .map(|_| match dist {
                        "half" => next(&mut seed),
                        "quarter" => next(&mut seed) & next(&mut seed),
                        "eighth" => next(&mut seed) & next(&mut seed) & next(&mut seed),
                        "dense" => next(&mut seed) | next(&mut seed) | next(&mut seed),
                        "structured-zero" => {
                            if next(&mut seed) & 3 != 0 {
                                0
                            } else {
                                next(&mut seed)
                            }
                        }
                        "mixture" => {
                            if b % 2 == 0 {
                                next(&mut seed)
                            } else {
                                next(&mut seed) & next(&mut seed) & next(&mut seed)
                            }
                        }
                        _ => unreachable!(),
                    })
                    .collect::<Vec<_>>();
                x.push(v);
            }
            let mut prune = 0;
            let mut skip = 0;
            let mut sample = 0;
            for row in &x {
                let ref_out = g.evaluate_lanes(row, &mut scratch).unwrap();
                let q = plan
                    .evaluate_lanes(row, &mut scratch, WideAnfPruningPolicy::Adaptive)
                    .unwrap();
                assert_eq!(ref_out, q.output);
                prune += usize::from(q.used_pruning);
                skip += q.skipped_prefix_nodes;
                sample += q.sample_ands;
                verified += 1
            }
            let mut times = [Vec::new(), Vec::new(), Vec::new()];
            for r in 0..5 {
                for arm in [r % 3, (r + 1) % 3, (r + 2) % 3] {
                    let start = Instant::now();
                    let mut chk = 0u64;
                    for row in &x {
                        let v = if arm == 0 {
                            g.evaluate_lanes(black_box(row), black_box(&mut scratch))
                                .unwrap()
                        } else {
                            plan.evaluate_lanes(
                                black_box(row),
                                black_box(&mut scratch),
                                if arm == 1 {
                                    WideAnfPruningPolicy::ZeroSubtree
                                } else {
                                    WideAnfPruningPolicy::Adaptive
                                },
                            )
                            .unwrap()
                            .output
                        };
                        chk ^= black_box(v)
                    }
                    black_box(chk);
                    times[arm].push(start.elapsed().as_nanos())
                }
            }
            for y in &mut times {
                y.sort_unstable()
            }
            println!("k={k} dist={dist} nodes={} extra_bytes={} prune_batches={prune}/1024 skipped_pct={:.3} sample_ands={sample} forced_ratio={:.4} adaptive_ratio={:.4}",g.prefix_nodes(),plan.extra_payload_bytes(),100.0*skip as f64/(1024*g.prefix_nodes()) as f64,times[0][2]as f64/times[1][2]as f64,times[0][2]as f64/times[2][2]as f64)
        }
    }
    println!(
        "WIDE_ADAPTIVE_NATIVE_PASS packed_blocks={verified} lanes={}",
        verified * 64
    )
}

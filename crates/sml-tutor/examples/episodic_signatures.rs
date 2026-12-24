//! Lesson: learn boolean word signatures from public bilingual text.
//!
//! `episodic_signatures CORPUS NEW_OUTPUT`. The corpus has three columns, kind,
//! text and aligned text. `M` rows are monolingual, `B` rows give a sentence
//! and its translation. Counts, a truncated factorization of the positive
//! mutual information and classes are computed on the CPU, deterministically.
use sml_tutor::episodic::{
    signature::{Meaning, Signatures, WORDS},
    text::tokenize,
};
use std::{collections::HashMap, error::Error, fs, thread};

const ROWS: usize = 60_000;
const COLUMNS: usize = 24_000;
const RANK: usize = 96;
const THREADS: usize = 4;

fn random(state: &mut u64) -> f32 {
    // SplitMix64, two uniforms to one approximately normal value.
    let mut z = || {
        *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut v = *state;
        v = (v ^ (v >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        v = (v ^ (v >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((v ^ (v >> 31)) >> 40) as f32 / (1u64 << 24) as f32
    };
    (0..6).map(|_| z()).sum::<f32>() - 3.
}
struct Sparse {
    start: Vec<usize>,
    column: Vec<u32>,
    value: Vec<f32>,
}
fn parallel<T: Send>(n: usize, f: impl Fn(std::ops::Range<usize>) -> T + Sync) -> Vec<T> {
    thread::scope(|s| {
        let f = &f;
        let jobs: Vec<_> = (0..THREADS)
            .map(|k| s.spawn(move || f(n * k / THREADS..n * (k + 1) / THREADS)))
            .collect();
        jobs.into_iter()
            .map(|j| j.join().expect("worker"))
            .collect()
    })
}
fn orthonormal(m: &mut [f32], rank: usize) {
    for i in 0..rank {
        for pass in 0..2 {
            for j in 0..i {
                let d: f32 = m.chunks_exact(rank).map(|r| r[i] * r[j]).sum();
                m.chunks_exact_mut(rank).for_each(|r| r[i] -= d * r[j]);
            }
            let n = m
                .chunks_exact(rank)
                .map(|r| r[i] * r[i])
                .sum::<f32>()
                .sqrt()
                .max(1e-12);
            m.chunks_exact_mut(rank).for_each(|r| r[i] /= n);
            let _ = pass;
        }
    }
}
fn classes(x: &[f32], k: usize, rounds: usize) -> Vec<u16> {
    let n = x.len() / RANK;
    let mut c: Vec<f32> = (0..k)
        .flat_map(|i| x[i * RANK..(i + 1) * RANK].to_vec())
        .collect();
    let mut label = vec![0u16; n];
    for _ in 0..rounds {
        label = parallel(n, |r| {
            r.map(|i| {
                let v = &x[i * RANK..(i + 1) * RANK];
                (0..k)
                    .map(|j| {
                        let d: f32 = v.iter().zip(&c[j * RANK..]).map(|(a, b)| a * b).sum();
                        (d, j)
                    })
                    .max_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)))
                    .map_or(0, |v| v.1 as u16)
            })
            .collect::<Vec<_>>()
        })
        .concat();
        let mut sum = vec![0f32; k * RANK];
        for (i, &l) in label.iter().enumerate() {
            for d in 0..RANK {
                sum[l as usize * RANK + d] += x[i * RANK + d];
            }
        }
        for (j, row) in sum.chunks_exact_mut(RANK).enumerate() {
            let norm = row.iter().map(|v| v * v).sum::<f32>().sqrt();
            if norm > 0. {
                row.iter_mut().for_each(|v| *v /= norm);
                c[j * RANK..(j + 1) * RANK].copy_from_slice(row);
            }
        }
    }
    label
}
fn main() -> Result<(), Box<dyn Error>> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [input, output] = a.as_slice() else {
        return Err("CORPUS NEW_OUTPUT".into());
    };
    let raw = fs::read_to_string(input)?;
    let lines: Vec<&str> = raw.lines().collect();
    let read = |s: &str| -> Vec<String> { tokenize(s).into_iter().map(|t| t.lower).collect() };
    let mut count: HashMap<String, u64> = HashMap::new();
    for part in parallel(lines.len(), |r| {
        let mut m: HashMap<String, u64> = HashMap::new();
        for l in &lines[r] {
            for s in l.split('\t').skip(1) {
                for w in read(s) {
                    *m.entry(w).or_default() += 1;
                }
            }
        }
        m
    }) {
        for (w, n) in part {
            *count.entry(w).or_default() += n;
        }
    }
    let tokens = count.values().sum::<u64>() as f64;
    let mut words: Vec<(String, u64)> = count.into_iter().filter(|v| v.1 >= 8).collect();
    words.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    words.truncate(ROWS);
    let id: HashMap<&str, u32> = words
        .iter()
        .enumerate()
        .map(|(i, w)| (w.0.as_str(), i as u32))
        .collect();
    println!("words={} lines={}", words.len(), lines.len());
    // Each worker owns a block of rows, so no merge of large maps is needed.
    let mut blocks = Vec::new();
    for pass in 0..4 {
        let cells = parallel(lines.len(), |r| {
            let mut cell: Vec<u64> = Vec::new();
            for l in &lines[r] {
                let mut f = l.split('\t').skip(1);
                let ids = |s: &str| -> Vec<Option<u32>> {
                    read(s)
                        .iter()
                        .map(|w| id.get(w.as_str()).copied())
                        .collect()
                };
                let first = ids(f.next().unwrap_or(""));
                let second = ids(f.next().unwrap_or(""));
                let mut put = |x: u32, y: u32, n: u64| {
                    if x as usize % 4 == pass && (y as usize) < COLUMNS {
                        cell.push((u64::from(x) << 34) | (u64::from(y) << 8) | n);
                    }
                };
                for s in [&first, &second] {
                    for (i, x) in s.iter().enumerate() {
                        let Some(x) = *x else { continue };
                        for d in 1..=3 {
                            for y in [i.checked_sub(d), Some(i + d)].into_iter().flatten() {
                                if let Some(y) = s.get(y).copied().flatten() {
                                    // Direction of the closest neighbour is syntax.
                                    put(x, y, 8 * (4 - d as u64));
                                }
                            }
                        }
                    }
                }
                // Aligned sentences, a wide window along the diagonal.
                if !second.is_empty() && first.len() < 60 {
                    let ratio = second.len() as f32 / first.len().max(1) as f32;
                    for (i, x) in first.iter().enumerate() {
                        let Some(x) = *x else { continue };
                        let c = i as f32 * ratio;
                        let lo = (c - 3.).max(0.) as usize;
                        for y in second.iter().take((c + 4.) as usize).skip(lo).flatten() {
                            put(x, *y, 6);
                            put(*y, x, 6);
                        }
                    }
                }
            }
            cell.sort_unstable();
            let mut out: Vec<(u64, u32)> = Vec::new();
            for c in cell {
                let (k, n) = (c >> 8, (c & 255) as u32);
                match out.last_mut() {
                    Some(l) if l.0 == k => l.1 += n,
                    _ => out.push((k, n)),
                }
            }
            out
        });
        let mut all: Vec<(u64, u32)> = cells.concat();
        all.sort_unstable_by_key(|v| v.0);
        let mut out: Vec<(u64, u32)> = Vec::new();
        for (k, n) in all {
            match out.last_mut() {
                Some(l) if l.0 == k => l.1 += n,
                _ => out.push((k, n)),
            }
        }
        out.retain(|v| v.1 >= 24);
        blocks.push(out);
    }
    let mut cells = blocks.concat();
    drop(blocks);
    cells.sort_unstable_by_key(|v| v.0);
    let n = words.len();
    let (mut row, mut col) = (vec![0f64; n], vec![0f64; COLUMNS]);
    for &(k, v) in &cells {
        row[(k >> 26) as usize] += f64::from(v);
        col[(k & 0x3ff_ffff) as usize] += f64::from(v);
    }
    let smooth: Vec<f64> = col.iter().map(|v| v.powf(0.75)).collect();
    let mass: f64 = smooth.iter().sum();
    let mut m = Sparse {
        start: vec![0; n + 1],
        column: vec![],
        value: vec![],
    };
    for &(k, v) in &cells {
        let (x, y) = ((k >> 26) as usize, (k & 0x3ff_ffff) as usize);
        let p = (f64::from(v) * mass / (row[x] * smooth[y])).ln() - 0.7;
        if p > 0. {
            m.column.push(y as u32);
            m.value.push(p as f32);
            m.start[x + 1] += 1;
        }
    }
    drop(cells);
    for i in 0..n {
        m.start[i + 1] += m.start[i];
    }
    println!("nonzero={}", m.value.len());
    let forward = |q: &[f32]| -> Vec<f32> {
        parallel(n, |r| {
            let mut out = vec![0f32; r.len() * RANK];
            for (o, i) in out.chunks_exact_mut(RANK).zip(r) {
                for k in m.start[i]..m.start[i + 1] {
                    let v = m.value[k];
                    let c = m.column[k] as usize * RANK;
                    o.iter_mut()
                        .zip(&q[c..c + RANK])
                        .for_each(|(a, b)| *a += v * b);
                }
            }
            out
        })
        .concat()
    };
    let backward = |u: &[f32]| -> Vec<f32> {
        let parts = parallel(n, |r| {
            let mut out = vec![0f32; COLUMNS * RANK];
            for i in r {
                for k in m.start[i]..m.start[i + 1] {
                    let v = m.value[k];
                    let c = m.column[k] as usize * RANK;
                    out[c..c + RANK]
                        .iter_mut()
                        .zip(&u[i * RANK..])
                        .for_each(|(a, b)| *a += v * b);
                }
            }
            out
        });
        let mut out = vec![0f32; COLUMNS * RANK];
        for p in parts {
            out.iter_mut().zip(p).for_each(|(a, b)| *a += b);
        }
        out
    };
    let mut seed = 25;
    let mut q: Vec<f32> = (0..COLUMNS * RANK).map(|_| random(&mut seed)).collect();
    orthonormal(&mut q, RANK);
    for _ in 0..7 {
        let mut u = forward(&q);
        orthonormal(&mut u, RANK);
        q = backward(&u);
        orthonormal(&mut q, RANK);
    }
    let mut x = forward(&q);
    // Damp the dominant directions as a square root of the spectrum would.
    for d in 0..RANK {
        let s = x
            .chunks_exact(RANK)
            .map(|r| r[d] * r[d])
            .sum::<f32>()
            .sqrt()
            .sqrt()
            .max(1e-6);
        x.chunks_exact_mut(RANK).for_each(|r| r[d] /= s);
    }
    for r in x.chunks_exact_mut(RANK) {
        let s = r.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-9);
        r.iter_mut().for_each(|v| *v /= s);
    }
    let coarse = classes(&x, 64, 20);
    let fine = classes(&x, 1024, 8);
    let planes: Vec<f32> = (0..64 * WORDS * RANK).map(|_| random(&mut seed)).collect();
    let rows = words
        .iter()
        .enumerate()
        .map(|(i, w)| {
            let v = &x[i * RANK..(i + 1) * RANK];
            let bits = std::array::from_fn(|k| {
                (0..64).fold(0u64, |acc, b| {
                    let at = (k * 64 + b) * RANK;
                    let d: f32 = v.iter().zip(&planes[at..]).map(|(a, b)| a * b).sum();
                    acc | (u64::from(d > 0.) << b)
                })
            });
            let rarity = (tokens / w.1 as f64).ln().round() as u8;
            let (coarse, fine) = (coarse[i] as u8 + 1, fine[i] + 1);
            (
                w.0.clone(),
                Meaning {
                    bits,
                    coarse,
                    rarity,
                    fine,
                },
            )
        })
        .collect::<Vec<_>>();
    // A fixed list of probes makes the lesson inspectable without a benchmark.
    for p in [
        "doctor",
        "purchased",
        "voiture",
        "pump",
        "monday",
        "paris",
        "vendu",
    ] {
        let Some(i) = words.iter().position(|w| w.0 == p) else {
            continue;
        };
        let mut near: Vec<(f32, &str)> = rows
            .iter()
            .map(|r| (rows[i].1.similarity(&r.1), r.0.as_str()))
            .collect();
        near.sort_by(|a, b| b.0.total_cmp(&a.0));
        let near: Vec<_> = near[1..9]
            .iter()
            .map(|v| format!("{} {:.2}", v.1, v.0))
            .collect();
        println!("{p}: {}", near.join(", "));
    }
    let image = Signatures::new(rows).encode();
    println!(
        "bytes={} sha256={}",
        image.len(),
        sml_tutor::hash::Digest::of(&image).to_hex()
    );
    fs::write(output, image)?;
    Ok(())
}

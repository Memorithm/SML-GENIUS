//! Deterministic, averaged multiclass perceptron. No reader, history or benchmark input.
#[path = "../../crates/sml-tutor/src/bin/sml-tutor-a5/plan18.rs"]
mod plan;
use plan::*;
fn main() {
    let mut rows = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    let subjects = [
        "sticker", "pencil", "notebook", "bag", "ticket", "plant", "crayon", "carnet", "tomate",
        "timbre", "billet", "photo",
    ];
    let mut counts = [0usize; N];
    for line in include_str!("forms.txt").lines() {
        let (tag, form) = line.split_once(' ').unwrap();
        let k: usize = tag.parse().unwrap();
        for name in subjects {
            let s = form.replace('@', name);
            assert!(seen.insert(s.clone()));
            counts[k] += 1;
            rows.push((keys(&s), k, s));
        }
    }
    assert!(counts.iter().all(|n| *n > 0));
    let mut seed = 0x9b39221726c37e81u64;
    let mut p = vec![[0i32; N]; DIM];
    let mut sum = vec![[0i64; N]; DIM];
    let mut last = vec![0; DIM];
    let mut time = 0;
    for _ in 0..12 {
        for j in (1..rows.len()).rev() {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            rows.swap(j, (seed >> 32) as usize % (j + 1));
        }
        for (f, l, _) in &rows {
            let mut s = [0i32; N];
            for &i in f {
                for (v, u) in s.iter_mut().zip(p[i]) {
                    *v += u
                }
            }
            let alt = (0..N).filter(|i| i != l).max_by_key(|&i| s[i]).unwrap();
            if s[*l] <= s[alt] + 2 {
                for &i in f {
                    for (t, u) in sum[i].iter_mut().zip(p[i]) {
                        *t += i64::from(u) * (time - last[i])
                    }
                    last[i] = time;
                    p[i][*l] += 1;
                    p[i][alt] -= 1;
                }
            }
            time += 1;
        }
    }
    let mut bytes = KIND.to_vec();
    for i in 0..DIM {
        for (k, &v) in p[i].iter().enumerate() {
            let w = (sum[i][k] + i64::from(v) * (time - last[i])) * 32 / time;
            bytes.extend(i16::try_from(w).unwrap().to_le_bytes());
        }
    }
    let model = Planner::decode(&bytes).unwrap();
    let n = rows
        .iter()
        .filter(|(_, l, q)| model.predict(q) as usize == *l)
        .count();
    println!(
        "synthetic rows {} classes {counts:?} epochs 12 fit {n}",
        rows.len()
    );
    assert_eq!(n, rows.len());
    std::io::Write::write_all(
        &mut std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open("plan.bin")
            .unwrap(),
        &bytes,
    )
    .unwrap()
}

//! Fit a structured span decoder. Evaluation partitions never update weights.
#![allow(dead_code)]
mod reader {
    include!("../../crates/sml-tutor/src/bin/sml-tutor-a5/reader.rs");
    use std::io::Write;
    include!("updates.rs");
}
use reader::Pointer;
use std::{fs, path::Path};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn norm(s: &str) -> String {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}
fn main() -> Result<()> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if args.len() != 2 {
        return Err("training.tsv new_output_dir".into());
    }
    let dir = Path::new(&args[1]);
    fs::create_dir(dir)?;
    let text = fs::read_to_string(&args[0])?;
    let mut rows = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for line in text.lines() {
        let r = line.split('\t').collect::<Vec<_>>();
        if r.len() != 5
            || !matches!(r[0], "fr" | "en")
            || !matches!(r[1], "T" | "D" | "X")
            || r[3].len() > 16000
            || !seen.insert(norm(r[2]))
        {
            return Err("invalid or duplicate sample".into());
        }
        rows.push(r)
    }
    if rows.len() > 500_000 {
        return Err("too many rows".into());
    }
    let mut model = Pointer::blank();
    let mut sums = vec![0.; model.weights.len()];
    let mut steps = 0u32;
    let eval = |m: &Pointer, set: &str| {
        let mut v = [0; 4];
        for r in &rows {
            if r[1] != set {
                continue;
            }
            let k = if r[0] == "fr" { 0 } else { 2 };
            v[k + 1] += 1;
            v[k] += usize::from(
                m.predict(r[2], r[3])
                    .is_some_and(|p| norm(&r[3][p.lo..p.hi]) == norm(r[4])),
            );
        }
        v
    };
    let mut best = [0usize; 4];
    let mut accepted = None;
    for epoch in 1..=4 {
        let mut used = 0;
        for r in &rows {
            if r[1] == "T" && model.update(r[2], r[3], r[4], steps, &mut sums) {
                steps += 1;
                used += 1;
            }
        }
        if used == 0 {
            return Err("missing training records".into());
        }
        let mut avg = Pointer::blank();
        for (i, x) in avg.weights.iter_mut().enumerate() {
            *x = model.weights[i] - (sums[i] / f64::from(steps)) as f32
        }
        let dev = eval(&avg, "D");
        if dev[1] + dev[3] == 0 {
            return Err("missing dev".into());
        }
        let keep = dev[0] >= best[0] && dev[2] >= best[2] && (accepted.is_none() || dev != best);
        println!("epoch {epoch} fitted {used} dev {dev:?} keep {keep}");
        if keep {
            best = dev;
            accepted = Some(avg)
        }
    }
    let path = dir.join("pointer.bin");
    accepted.ok_or("no pass")?.save(&path)?;
    let model = Pointer::load(&path)?;
    if eval(&model, "D") != best {
        return Err("round trip".into());
    }
    let test = eval(&model, "X");
    if test[1] + test[3] == 0 {
        return Err("missing test".into());
    }
    println!("test {test:?}");
    Ok(())
}

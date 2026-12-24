//! Lesson: fit the integer votes of the inference judge on public pairs.
//!
//! `episodic_inference SIGNATURES KINDS SYNTAX NEW_IMAGE EPOCHS TRAIN... -- DEV...`
//! Rows are `label \t premise \t hypothesis`, 0 follows, 1 open, 2 contradicts.
//! Multinomial logistic regression with AdaGrad on four fixed shards whose
//! weights are averaged, so the image depends only on the inputs.
use sml_tutor::episodic::{
    inference::{Judge, Pair, Verdict, BITS, CLASSES},
    kinds::Kinds,
    signature::Signatures,
    syntax::Syntax,
};
use std::{error::Error, fs, path::Path, thread, time::Instant};

const THREADS: usize = 4;
type Fault = Box<dyn Error + Send + Sync>;
struct Tools {
    senses: Signatures,
    kinds: Kinds,
    syntax: Syntax,
}
fn rows(raw: &str) -> Result<Vec<(usize, &str, &str)>, Fault> {
    raw.lines()
        .map(|l| {
            let mut f = l.splitn(3, '\t');
            let (Some(y), Some(p), Some(h)) = (f.next(), f.next(), f.next()) else {
                return Err("three columns".into());
            };
            Ok((y.parse()?, p, h))
        })
        .collect()
}
/// Packed observations of every pair of a shard.
#[derive(Default)]
struct Shard {
    label: Vec<u8>,
    end: Vec<usize>,
    items: Vec<u32>,
}
fn read(rows: &[(usize, &str, &str)], t: &Tools, k: usize) -> Shard {
    let mut s = Shard::default();
    let mut f = Vec::new();
    for (y, p, h) in rows.iter().skip(k).step_by(THREADS) {
        Pair::new(p, h, &t.syntax, &t.senses, &t.kinds).features(&t.senses, &mut f);
        s.items.extend_from_slice(&f);
        s.end.push(s.items.len());
        s.label.push(*y as u8);
    }
    s
}
fn fit(s: &Shard, epochs: usize) -> Vec<f32> {
    let mut w = vec![0f32; CLASSES << BITS];
    let mut g = vec![0f32; CLASSES << BITS];
    let n = s.label.len();
    for epoch in 0..epochs {
        // A fixed odd stride visits every pair once in a mixed order.
        let step = (n / 2 + 7919 * (epoch + 1)) | 1;
        let step = (step..).find(|k| gcd(*k, n.max(1)) == 1).unwrap_or(1);
        let mut at = epoch % n.max(1);
        for visit in 0..n {
            at = (at + step) % n;
            let f = &s.items[if at == 0 { 0 } else { s.end[at - 1] }..s.end[at]];
            let salt = (visit as u32)
                .wrapping_mul(0x9e37_79b9)
                .wrapping_add(epoch as u32);
            let keep = |i: u32| (i ^ salt).wrapping_mul(0x85eb_ca6b) >> 29 != 0;
            let mut v = [0f32; CLASSES];
            for &i in f.iter().filter(|i| keep(**i)) {
                for (c, v) in v.iter_mut().enumerate() {
                    *v += w[i as usize * CLASSES + c];
                }
            }
            let top = v.iter().copied().fold(f32::MIN, f32::max);
            let e = v.map(|x| (x - top).exp());
            let z: f32 = e.iter().sum();
            for (c, e) in e.iter().enumerate() {
                let d = e / z - f32::from(u8::from(s.label[at] as usize == c));
                for &i in f.iter().filter(|i| keep(**i)) {
                    let i = i as usize * CLASSES + c;
                    g[i] += d * d;
                    w[i] -= 0.04 * d / (g[i].sqrt() + 1e-6);
                }
            }
        }
    }
    w
}
fn gcd(a: usize, b: usize) -> usize {
    if b == 0 {
        a
    } else {
        gcd(b, a % b)
    }
}
fn check(judge: &Judge, path: &str, t: &Tools) -> Result<(), Fault> {
    let raw = fs::read_to_string(path)?;
    let rows = rows(&raw)?;
    let (mut votes, mut whole) = (0, 0);
    let clock = Instant::now();
    for (y, p, h) in &rows {
        let pair = Pair::new(p, h, &t.syntax, &t.senses, &t.kinds);
        let v = judge.votes(&pair, &t.senses);
        votes += usize::from((0..CLASSES).all(|c| c == *y || v[c] < v[*y]));
        let own = match judge.judge(&pair, &t.senses) {
            Verdict::Follows => 0,
            Verdict::Open => 1,
            Verdict::Contradicts => 2,
        };
        whole += usize::from(own == *y);
    }
    let p = |k: usize| 100. * k as f64 / rows.len().max(1) as f64;
    println!(
        "{path}: votes {:.1} %, with proofs {:.1} % of {} ({:.0} µs/pair)",
        p(votes),
        p(whole),
        rows.len(),
        clock.elapsed().as_secs_f64() * 1e6 / rows.len().max(1) as f64
    );
    Ok(())
}
fn main() -> Result<(), Fault> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let cut = a.iter().position(|v| v == "--").ok_or("missing --")?;
    let [senses, kinds, syntax, out, epochs, train @ ..] = &a[..cut] else {
        return Err("SIGNATURES KINDS SYNTAX NEW_IMAGE EPOCHS TRAIN... -- DEV...".into());
    };
    let t = Tools {
        senses: Signatures::load(Path::new(senses))?,
        kinds: Kinds::load(Path::new(kinds))?,
        syntax: Syntax::decode(&fs::read(syntax)?).ok_or("invalid syntax image")?,
    };
    let epochs = epochs.parse()?;
    let raw = train
        .iter()
        .map(fs::read_to_string)
        .collect::<Result<Vec<_>, _>>()?;
    let mut all = Vec::new();
    for r in &raw {
        all.extend(rows(r)?);
    }
    let clock = Instant::now();
    let shards: Vec<Vec<f32>> = thread::scope(|s| {
        let h: Vec<_> = (0..THREADS)
            .map(|k| {
                let (all, t) = (&all, &t);
                s.spawn(move || fit(&read(all, t, k), epochs))
            })
            .collect();
        h.into_iter()
            .map(|h| h.join().map_err(|_| "shard"))
            .collect::<Result<_, _>>()
    })?;
    let mean: Vec<f32> = (0..CLASSES << BITS)
        .map(|i| shards.iter().map(|s| s[i]).sum::<f32>() / THREADS as f32)
        .collect();
    let mut top: Vec<f32> = mean.iter().map(|v| v.abs()).filter(|v| *v > 0.).collect();
    top.sort_unstable_by(f32::total_cmp);
    let limit = top[top.len().saturating_sub(1 + top.len() / 5000)].max(1e-6);
    let votes = mean
        .iter()
        .map(|v| (v / limit * 127.).round().clamp(-127., 127.) as i8)
        .collect();
    let judge = Judge::new(votes).ok_or("size")?;
    fs::write(out, judge.encode())?;
    println!(
        "{} pairs, {:.1} s",
        all.len(),
        clock.elapsed().as_secs_f64()
    );
    for d in &a[cut + 1..] {
        check(&judge, d, &t)?;
    }
    Ok(())
}

// CPU training. One process per shard, inputs are length-delimited UTF-8 documents.
#[path = "../../crates/sml-tutor/src/bin/sml-tutor-a5/vector.rs"]
mod vector;
use std::io::{self, BufReader, BufWriter, Read, Write};
use vector::*;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const SIZE: usize = TRI + N * DIM;
fn pair(weights: &mut [i32], w: u64, context: u64) {
    let start = TRI + index(w) * DIM;
    for shift in [20, 36] {
        let code = (context >> shift) as usize;
        weights[start + (code & (DIM - 1))] += if code & DIM == 0 { 1 } else { -1 };
    }
}
fn fit() -> Result<()> {
    let mut f = BufReader::new(io::stdin().lock());
    let mut weights = vec![0i32; SIZE];
    let (mut docs, mut bytes, mut words, mut features) = (0u64, 0u64, 0u64, 0u64);
    let mut b = Vec::new();
    loop {
        let mut header = [0; 4];
        f.read_exact(&mut header)?;
        let len = u32::from_le_bytes(header) as usize;
        if len == 0 {
            break;
        }
        if !(3..=4_194_304).contains(&len) {
            return Err("invalid length".into());
        }
        bytes += len as u64;
        if bytes > 2_100_000_000 {
            return Err("split the input batch".into());
        }
        b.resize(len, 0);
        f.read_exact(&mut b)?;
        docs += 1;
        let mut ctx = usize::from(b[0]) * 256 + usize::from(b[1]);
        for &c in &b[2..] {
            ctx = ((ctx << 8) | usize::from(c)) & (TRI - 1);
            weights[ctx] += 1;
        }
        let mut ring = [0; 3];
        let mut n = 0usize;
        for raw in std::str::from_utf8(&b)?
            .split(|c: char| !c.is_alphanumeric())
            .filter(|s| !s.is_empty())
        {
            words += 1;
            let w = raw.to_lowercase();
            if !informative(&w) {
                continue;
            }
            let k = key(&w);
            for &v in &ring[..n.min(3)] {
                pair(&mut weights, k, v);
                pair(&mut weights, v, k);
            }
            ring[n % 3] = k;
            n += 1;
        }
        features += n as u64;
    }
    if docs == 0 || f.bytes().next().is_some() {
        return Err("empty or trailing input".into());
    }
    let mut out = BufWriter::new(io::stdout().lock());
    out.write_all(b"SML10D01")?;
    for v in [docs, bytes, words, features] {
        out.write_all(&v.to_le_bytes())?;
    }
    for v in weights {
        out.write_all(&v.to_le_bytes())?
    }
    out.flush()?;
    eprintln!("{docs}\t{bytes}\t{words}\t{features}");
    Ok(())
}
fn reduce(count: usize) -> Result<()> {
    if !(1..=512).contains(&count) {
        return Err("invalid shard count".into());
    }
    let mut f = BufReader::new(io::stdin().lock());
    let mut totals = [0u64; 4];
    let mut v = vec![0i64; SIZE];
    for _ in 0..count {
        let mut h = [0; 8];
        f.read_exact(&mut h)?;
        if &h != b"SML10D01" {
            return Err("wrong input".into());
        }
        for t in &mut totals {
            f.read_exact(&mut h)?;
            *t = t.checked_add(u64::from_le_bytes(h)).ok_or("overflow")?;
        }
        let mut b = [0; 4];
        for x in &mut v {
            f.read_exact(&mut b)?;
            *x += i64::from(i32::from_le_bytes(b));
        }
    }
    if f.bytes().next().is_some()
        || v[..TRI].iter().any(|&x| x < 0)
        || v[..TRI].iter().sum::<i64>() as i128 != i128::from(totals[1]) - 2 * i128::from(totals[0])
    {
        return Err("inconsistent training volume".into());
    }
    let mut out = BufWriter::new(io::stdout().lock());
    out.write_all(b"SML10V01")?;
    for t in totals {
        out.write_all(&t.to_le_bytes())?;
    }
    for row in v[..TRI].chunks_exact(256) {
        let denom = row.iter().sum::<i64>() as f64 + 256.;
        for &x in row {
            let loss = (denom / (x as f64 + 1.)).log2();
            out.write_all(&[(loss * 8.).round().min(255.) as u8])?;
        }
    }
    for row in v[TRI..].chunks_exact(DIM) {
        let norm = row
            .iter()
            .map(|&x| x.unsigned_abs() as f64)
            .sum::<f64>()
            .sqrt()
            .max(1.);
        for &x in row {
            let z = (x as f64).abs().sqrt() * (x.signum() as f64) / norm;
            out.write_all(&[(z * 127.).round() as i8 as u8])?;
        }
    }
    out.flush()?;
    eprintln!("{totals:?}");
    Ok(())
}
fn main() -> Result<()> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    match &args[..] {
        [f] if f == "fit" => fit(),
        [f, n] if f == "reduce" => reduce(n.parse()?),
        _ => Err("expected fit or reduce N".into()),
    }
}

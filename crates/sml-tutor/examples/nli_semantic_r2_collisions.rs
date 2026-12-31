//! Exact grouping of full native A26-derived feature views, label-blind.
use serde::Deserialize;
use sml_core::{
    posit::{
        coupled::Mode,
        nli::semantic_r2::{Ledger, Views},
    },
    tutor::hash::Digest,
};
use sml_tutor::ccos::image::Image;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{BufRead, BufReader, BufWriter, Write},
    path::Path,
};
#[derive(Deserialize)]
struct Input {
    id: usize,
    p: String,
    h: String,
}
fn intern<K: Ord>(bank: &mut BTreeMap<K, usize>, key: K) -> usize {
    let next = bank.len();
    *bank.entry(key).or_insert(next)
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<_> = std::env::args().skip(1).collect();
    if a.len() != 4 {
        return Err("IMAGE PIN INPUT PIN".into());
    }
    let image = Image::open(Path::new(&a[0]), Digest::from_hex(&a[1]).ok_or("pin")?)?;
    let raw = std::fs::read(&a[2])?;
    if Digest::of(&raw).to_hex() != a[3] {
        return Err("input pin".into());
    }
    let mut hbank = BTreeMap::new();
    let mut rbank = BTreeMap::new();
    let mut fbank = BTreeMap::new();
    let mut ids = BTreeSet::new();
    let mut out = BufWriter::new(std::io::stdout().lock());
    for line in BufReader::new(raw.as_slice()).lines() {
        let r: Input = serde_json::from_str(&line?)?;
        if !ids.insert(r.id) {
            return Err("duplicate".into());
        }
        let p = image.experts.predict(&r.p, &r.h, Some(Mode::Apply))?;
        let v = Views::from_ledger(&Ledger::new(&r.p, &r.h), &p);
        let nh = v.hypothesis.len();
        let nr = v.relations.len();
        let hs = intern(&mut hbank, v.hypothesis);
        let rs = intern(&mut rbank, v.relations);
        let fs = intern(&mut fbank, (hs, rs));
        writeln!(out, "{}\t{}\t{}\t{}\t{}\t{}", r.id, hs, rs, fs, nh, nr)?;
    }
    out.flush()?;
    eprintln!(
        "SEMANTIC_R2_COLLISIONS_COMPLETE rows={} h={} r={} full={}",
        ids.len(),
        hbank.len(),
        rbank.len(),
        fbank.len()
    );
    Ok(())
}

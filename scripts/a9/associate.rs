//! Learn word associations on TRAIN only. Count adjacent content words in
//! each document, retaining positive, frequent and selective associations.
use std::{
    collections::HashMap,
    fs::File,
    io::{self, BufRead, BufReader, Write},
};
fn main() -> io::Result<()> {
    let mut unigram: HashMap<String, u32> = HashMap::new();
    let mut pairs: HashMap<(u32, u32), u32> = HashMap::new();
    let mut vocab = Vec::new();
    for path in std::env::args().skip(1) {
        for line in BufReader::new(File::open(path)?).lines() {
            for w in line?
                .split(|c: char| !c.is_alphabetic())
                .filter(|w| (4..=36).contains(&w.len()))
                .map(str::to_lowercase)
            {
                let n = unigram.entry(w.clone()).or_default();
                *n += 1;
                if *n == 8 {
                    vocab.push(w.clone());
                }
            }
        }
    }
    vocab.sort_by(|a, b| unigram[b].cmp(&unigram[a]).then(a.cmp(b)));
    vocab.truncate(30000);
    let map: HashMap<_, _> = vocab
        .iter()
        .enumerate()
        .map(|(i, w)| (w.clone(), i as u32))
        .collect();
    for path in std::env::args().skip(1) {
        for line in BufReader::new(File::open(path)?).lines() {
            let mut last = None;
            for w in line?
                .split(|c: char| !c.is_alphabetic())
                .filter(|w| (4..=36).contains(&w.len()))
            {
                let id = map.get(&w.to_lowercase()).copied();
                if let (Some(a), Some(b)) = (last, id) {
                    if a != b {
                        *pairs.entry((a, b)).or_default() += 1;
                    }
                }
                last = id;
            }
        }
    }
    let mut near = vec![vec![]; vocab.len()];
    for ((i, j), n) in pairs {
        if n < 12 || i < 100 || j < 100 {
            continue;
        }
        let s = n as f64
            / ((unigram[&vocab[i as usize]] as f64) * (unigram[&vocab[j as usize]] as f64)).sqrt();
        if s >= 0.045 {
            near[i as usize].push((s, j));
            near[j as usize].push((s, i));
        }
    }
    let mut out = io::BufWriter::new(io::stdout().lock());
    for (i, row) in near.iter_mut().enumerate() {
        row.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        let mut used = vec![];
        for &(s, j) in row.iter() {
            if used.contains(&j) {
                continue;
            }
            writeln!(out, "{}\t{}\t{:.6}", vocab[i], vocab[j as usize], s)?;
            used.push(j);
            if used.len() == 3 {
                break;
            }
        }
    }
    out.flush()
}

// CPU-only second stage; no evaluation files are accepted.
#![allow(dead_code)]
#[path = "../../crates/sml-tutor/src/bin/sml-tutor-a5/judge14.rs"]
mod judge;
#[path = "../../crates/sml-tutor/src/bin/sml-tutor-a5/span13.rs"]
mod span;
use judge::*;
use span::{norm, Specificity, Weights};
use std::collections::BTreeSet;
use std::io::Write;
struct Row {
    x: Features,
    y: f32,
    z: f32,
}
impl Row {
    fn new(x: Features, hit: bool) -> Self {
        Self {
            x,
            y: u8::from(hit) as f32,
            z: 0.,
        }
    }
}
#[derive(Clone, Copy, Default)]
struct Stats {
    g: f64,
    h: f64,
    n: usize,
}
impl Stats {
    fn add(&mut self, s: Self) {
        self.g += s.g;
        self.h += s.h;
        self.n += s.n;
    }
    fn merit(self) -> f64 {
        self.g * self.g / (self.h + 3.)
    }
}
fn grow(tree: &mut Tree, k: usize, data: &[Row], grad: &[Stats], idx: &[usize], nf: usize) {
    let mut total = Stats::default();
    let mut hist = [[Stats::default(); 64]; N];
    for &i in idx {
        total.add(grad[i]);
        if k < SIZE / 2 {
            for (bucket, &v) in hist[..nf].iter_mut().zip(&data[i].x) {
                bucket[v as usize].add(grad[i]);
            }
        }
    }
    let mut best = (0.5, 0, 0);
    if k < SIZE / 2 {
        for (f, buckets) in hist.iter().take(nf).enumerate() {
            let mut l = Stats::default();
            for (cut, &bin) in buckets.iter().enumerate() {
                l.add(bin);
                if bin.n == 0 || l.n < 12 || total.n - l.n < 12 {
                    continue;
                }
                let r = Stats {
                    g: total.g - l.g,
                    h: total.h - l.h,
                    n: total.n - l.n,
                };
                let gain = l.merit() + r.merit() - total.merit();
                if gain > best.0 {
                    best = (gain, f, cut as u8);
                }
            }
        }
    }
    let (_, f, cut) = best;
    if best.0 <= 0.5 {
        tree[k].step = (0.145 * total.g / (total.h + 3.)).clamp(-0.45, 0.45) as f32;
    } else {
        tree[k].feature = f as u8;
        tree[k].cut = cut;
        let (a, b): (Vec<_>, Vec<_>) = idx.iter().copied().partition(|&i| data[i].x[f] <= cut);
        grow(tree, 2 * k + 1, data, grad, &a, nf);
        grow(tree, 2 * k + 2, data, grad, &b, nf);
    }
}
fn fit(data: &mut [Row], nf: usize, rounds: usize) -> Forest {
    let idx = (0..data.len()).collect::<Vec<_>>();
    println!(
        "features {nf} rows {} hits {} rounds {rounds}",
        idx.len(),
        data.iter().filter(|r| r.y == 1.).count()
    );
    let mut forest = Forest::default();
    for _ in 0..rounds {
        let grad = data
            .iter()
            .map(|r| {
                let p = 1. / (1. + (-r.z as f64).exp());
                Stats {
                    g: r.y as f64 - p,
                    h: p * (1. - p),
                    n: 1,
                }
            })
            .collect::<Vec<_>>();
        let mut t = [Node {
            feature: 255,
            ..Node::default()
        }; SIZE];
        grow(&mut t, 0, data, &grad, &idx, nf);
        let one = Forest(vec![t]);
        for row in &mut *data {
            row.z += one.logit(&row.x);
        }
        forest.0.push(t);
    }
    forest
}
fn weights(dir: &std::path::Path) -> (Weights, Specificity) {
    let floats = |name: &str| {
        let b = std::fs::read(dir.join(name)).unwrap();
        b[8..]
            .chunks_exact(4)
            .map(|p| f32::from_le_bytes(p.try_into().unwrap()))
            .collect::<Vec<_>>()
            .into_iter()
    };
    let mut w = floats("spans.bin");
    let mut v = floats("anchors.bin");
    (
        Weights {
            span: w.by_ref().take(3 * span::DIM).collect(),
            verify: std::array::from_fn(|_| w.next().unwrap()),
            cutoff: w.next().unwrap(),
        },
        Specificity {
            idf: v.by_ref().take(span::VOCAB).collect(),
            cutoff: v.next().unwrap(),
        },
    )
}
fn chunks(mut doc: &str) -> Vec<&str> {
    let mut out = vec![];
    loop {
        let end = doc.char_indices().nth(512).map_or(doc.len(), |x| x.0);
        out.push(&doc[..end]);
        if end == doc.len() {
            return out;
        }
        doc = &doc[doc.char_indices().nth(448).unwrap().0..];
    }
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a = std::env::args().skip(1).collect::<Vec<_>>();
    let [input, dir, out] = a.as_slice() else {
        return Err("TRAIN_DEV A13_DIR NEW_FILE".into());
    };
    let (model, idf) = weights(dir.as_ref());
    let data = std::fs::read_to_string(input)?;
    let mut rows = vec![];
    let mut groups = [BTreeSet::new(), BTreeSet::new()];
    let mut seen = BTreeSet::new();
    for row in data.lines() {
        let cols = row.split('\t').collect::<Vec<_>>();
        let [fold, q, d, y] = cols.as_slice() else {
            return Err("columns".into());
        };
        if !matches!(*fold, "T" | "D") || !seen.insert(norm(q)) || norm(y).is_empty() {
            return Err("invalid fold, question or label".into());
        }
        let k = usize::from(*fold == "D");
        rows.push((k, *q, *d, norm(y)));
        groups[k].insert(*d);
    }
    let normed = |set: &BTreeSet<&str>| set.iter().map(|s| norm(s)).collect::<BTreeSet<_>>();
    if !normed(&groups[0]).is_disjoint(&normed(&groups[1])) {
        return Err("leaked context".into());
    }
    let mut judge = Judge {
        doc: Forest::default(),
        rank: Forest::default(),
        support: 0.,
        confidence: 0.,
    };
    let mut test = vec![];
    for (fold, group) in groups.iter().enumerate() {
        let mut topical = vec![];
        let mut spans = vec![];
        let docs = group
            .iter()
            .map(|s| (*s, format!(" {} ", norm(s)), chunks(s)))
            .collect::<Vec<_>>();
        let mut seed = 1743u64;
        for (_, q, d, y) in rows.iter().filter(|r| r.0 == fold) {
            let ctx = Context::new(q, &model, &idf);
            let gold = format!(" {y} ");
            let mut choices = vec![];
            let mut taken = BTreeSet::new();
            for _ in 0..96 {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                let id = seed as usize % docs.len();
                if !taken.insert(id) || docs[id].0 == *d || docs[id].1.contains(&gold) {
                    continue;
                }
                choices.push((ctx.q.overlap(docs[id].0).0, id));
            }
            if choices.len() < 6 {
                continue;
            }
            let mut hard = choices.clone();
            hard.sort_by_key(|t| std::cmp::Reverse(t.0));
            let original = chunks(d);
            if fold == 0 {
                let mut train = |s: &str, target: bool| {
                    let has = target && format!(" {} ", norm(s)).contains(&gold);
                    topical.push(Row::new(ctx.document(s), target));
                    for c in ctx.proposals(s, 1024) {
                        spans.push(Row::new(c.x, has && norm(c.text) == *y));
                    }
                };
                for s in original {
                    train(s, true);
                }
                let mut used = BTreeSet::new();
                for &(_, i) in hard.iter().take(2).chain(choices.iter().take(3)) {
                    if used.insert(i) {
                        for s in &docs[i].2 {
                            train(s, false);
                        }
                    }
                }
            } else {
                for (difficult, set) in [(false, &choices), (true, &hard)] {
                    for on in [true, false] {
                        let mut examples = if on { original.clone() } else { vec![] };
                        for &(_, i) in set.iter().take(if on { 4 } else { 5 }) {
                            examples.extend(&docs[i].2);
                        }
                        let best = judge.best(
                            examples.into_iter().enumerate().map(|(i, d)| (i as u64, d)),
                            &ctx,
                            1024,
                        );
                        let (s, r, ok) = best.map_or((-99., -99., false), |b| {
                            (b.relevance, b.rank, norm(b.text) == *y)
                        });
                        test.push((difficult, on, s, r, ok));
                    }
                }
            }
        }
        if fold == 0 {
            judge.doc = fit(&mut topical, SUPPORT, 64);
            judge.rank = fit(&mut spans, N, 88);
        }
    }
    let mut optimum = i32::MIN;
    for i in -12..=16 {
        for j in -24..=4 {
            let support = i as f32 / 4.;
            let confidence = j as f32 / 4.;
            let mut counts = [0i32; 6];
            for &(hard, on, s, r, hit) in &test {
                if s >= support && r >= confidence {
                    counts[usize::from(hard) * 3 + if !on { 2 } else { usize::from(!hit) }] += 1;
                }
            }
            let [a, b, c, d, e, f] = counts;
            // Do not promote a threshold on accuracy alone. The approval policy
            // penalizes unsupported assertions more than ordinary span mistakes.
            let value = 5 * (a + d) - (b + e) - 18 * c - 5 * f;
            if c <= 4 && f <= 20 && value > optimum {
                optimum = value;
                judge.support = support;
                judge.confidence = confidence;
                println!("DEV {support} {confidence} exact other unsupported {a} {b} {c} hard {d} {e} {f} utility {value}");
            }
        }
    }
    if optimum <= 0 {
        return Err("no operating point".into());
    }
    let mut b = b"SML14R01".to_vec();
    b.extend(judge.support.to_le_bytes());
    b.extend(judge.confidence.to_le_bytes());
    for model in [&judge.doc, &judge.rank] {
        b.push(model.0.len() as u8);
        for tree in &model.0 {
            for n in tree {
                b.push(n.feature);
                b.push(n.cut);
                b.extend(n.step.to_le_bytes());
            }
        }
    }
    assert!(Judge::read(&b).is_some());
    std::fs::File::create_new(out)?.write_all(&b)?;
    Ok(())
}

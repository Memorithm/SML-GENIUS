// Single CPU. Does not read the replay harness, its test histories or scores.
#![allow(dead_code)]
#[path = "../../crates/sml-tutor/src/bin/sml-tutor-a5/align17.rs"]
mod align;
#[path = "../../crates/sml-tutor/src/bin/sml-tutor-a5/span13.rs"]
mod span;
use align::*;
use span::{norm, Query, Sample, Specificity, Weights};
use std::io::Write;
use std::path::Path;
fn load(dir: &Path) -> Vec<(Weights, Specificity)> {
    let data = |name: &str| {
        std::fs::read(dir.join(name)).unwrap()[8..]
            .chunks_exact(4)
            .map(|p| f32::from_le_bytes(p.try_into().unwrap()))
            .collect::<Vec<_>>()
            .into_iter()
    };
    let mut s = data("spans.bin");
    let mut v = data("anchors.bin");
    (0..2)
        .map(|_| {
            (
                Weights {
                    span: s.by_ref().take(3 * span::DIM).collect(),
                    verify: std::array::from_fn(|_| s.next().unwrap()),
                    cutoff: s.next().unwrap(),
                },
                Specificity {
                    idf: v.by_ref().take(span::VOCAB).collect(),
                    cutoff: v.next().unwrap(),
                },
            )
        })
        .collect()
}
fn update<const D: usize>(w: &mut [f32; D], grad: &mut [f32; D], x: &[f32; D], y: bool) {
    let err = f32::from(u8::from(y)) - 1. / (1. + (-dot(w, x)).exp());
    for i in 0..D {
        let d = err * x[i];
        grad[i] += d * d;
        w[i] += 0.18 * d / grad[i].sqrt();
    }
}
fn mix<T>(a: &mut [T], seed: &mut u64) {
    for i in (1..a.len()).rev() {
        *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        a.swap(i, (*seed >> 32) as usize % (i + 1));
    }
}
fn sentences(s: &str) -> impl Iterator<Item = &str> {
    let mut start = 0;
    s.char_indices().filter_map(move |(i, c)| {
        let end = i + c.len_utf8();
        if end < s.len()
            && (!matches!(c, '.' | '!' | '?' | ';' | '。') || s.as_bytes()[end].is_ascii_digit())
        {
            return None;
        }
        let line = s[start..end].trim();
        start = end;
        (!line.ends_with('?') && (7..=512).contains(&line.len())).then_some(line)
    })
}
fn plans(m: &mut Aligner, seed: &mut u64) {
    let mut examples = Vec::new();
    let mut grad = vec![[1f32; CLASSES]; WIDTH];
    let names = [
        "le dîner",
        "la place",
        "mon voyage",
        "la sortie",
        "le chantier",
        "the entry",
        "my suitcase",
        "dinner",
        "the ride",
        "my appointment",
    ];
    for line in include_str!("forms.txt").lines() {
        let mut fields = line.split('|');
        let y = fields.next().unwrap().parse::<usize>().unwrap();
        for form in fields {
            for (i, &a) in names.iter().enumerate() {
                for j in 1..=4 {
                    let b = names[(i + j) % names.len()];
                    examples.push((cues(&form.replace('A', a).replace('B', b)), y));
                }
            }
        }
    }
    for _ in 0..7 {
        mix(&mut examples, seed);
        for (x, y) in &examples {
            let mut a = m.logits(x);
            let max = a.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            for p in &mut a {
                *p = (*p - max).exp();
            }
            let total = a.iter().sum::<f32>();
            for &i in x {
                for (j, p) in a.iter().enumerate() {
                    let g = f32::from(u8::from(*y == j)) - p / total;
                    grad[i][j] += g * g;
                    m.op[i][j] += 0.12 * g / grad[i][j].sqrt();
                }
            }
        }
    }
    println!("plan rows {} epochs 7", examples.len());
}
struct Row {
    x: [f32; PASS],
    y: bool,
    read: Option<([f32; READ], bool)>,
}
fn main() {
    let args: Vec<_> = std::env::args_os().collect();
    let data = std::fs::read_to_string(&args[1]).unwrap();
    let w = load(Path::new(&args[2]));
    let mut m = Aligner {
        op: vec![[0.; CLASSES]; WIDTH],
        pass: [0.; PASS],
        read: [0.; READ],
        cutoff: 0.,
    };
    plans(&mut m, &mut 17127);
    // Keep the original text shuffle independent of changes to the synthetic forms.
    let mut seed = 8280415758500313628;
    let mut train = Vec::new();
    let mut dev = Vec::new();
    let mut prev = [[""; 2]; 2];
    let mut counts = [0; 2];
    for line in data.lines() {
        let f = line.split('\t').collect::<Vec<_>>();
        let [lang, fold, q, doc, a] = f[..] else {
            panic!()
        };
        let l = usize::from(lang == "en");
        let d = usize::from(fold == "D");
        assert!(matches!(fold, "T" | "D"));
        counts[d] += 1;
        let (weights, idf) = &w[l];
        let query = Query::new(q);
        let gold = format!(" {} ", norm(a));
        let mut rows = Vec::new();
        let other = prev[l][d];
        for (source, is_real) in [(doc, true), (other, false)] {
            if !is_real && source == doc {
                continue;
            }
            for s in sentences(source).take(16) {
                let y = is_real && format!(" {} ", norm(s)).contains(&gold);
                let x = passage(&query, s, idf);
                let read = if query.overlap(s).0 > 0 {
                    Sample::new(&query, s)
                        .prediction(&weights.span)
                        .map(|(i, j, p)| {
                            let text = &s[i..j];
                            let z = span::logit(&weights.verify, &span::evidence(&query, s))
                                + 1.2 * p.max(1e-6).ln();
                            (
                                extraction(&query, s, text, p, z, &x),
                                y && norm(text) == norm(a),
                            )
                        })
                } else {
                    None
                };
                rows.push(Row { x, y, read });
            }
        }
        prev[l][d] = doc;
        if d == 0 {
            train.extend(rows)
        } else {
            dev.push(rows)
        }
    }
    assert_eq!(counts, [17329, 2497]);
    println!(
        "T/D {:?} sentences {} relevant {} extracts {}",
        counts,
        train.len(),
        train.iter().filter(|r| r.y).count(),
        train.iter().filter(|r| r.read.is_some()).count()
    );
    let mut pg = [1.; PASS];
    let mut rg = [1.; READ];
    for _ in 0..8 {
        mix(&mut train, &mut seed);
        for r in &train {
            update(&mut m.pass, &mut pg, &r.x, r.y);
            if let Some((x, y)) = &r.read {
                update(&mut m.read, &mut rg, x, *y);
            }
        }
    }
    let mut top = Vec::new();
    let mut recall = [0; 3];
    for rows in dev {
        if rows.iter().any(|r| r.y) {
            recall[0] += 1;
            recall[1] += usize::from(
                rows.iter()
                    .max_by(|a, b| a.x[1].total_cmp(&b.x[1]))
                    .unwrap()
                    .y,
            );
            recall[2] += usize::from(
                rows.iter()
                    .max_by(|a, b| dot(&m.pass, &a.x).total_cmp(&dot(&m.pass, &b.x)))
                    .unwrap()
                    .y,
            );
        }
        if let Some((z, y)) = rows
            .iter()
            .filter_map(|r| r.read.map(|(x, y)| (dot(&m.read, &x), y)))
            .max_by(|a, b| a.0.total_cmp(&b.0))
        {
            top.push((z, y));
        }
    }
    println!(
        "D with aligned answer, lexical top1, logistic top1 {:?}",
        recall
    );
    let mut best = i32::MIN;
    for i in (-8..=32).rev() {
        let cut = i as f32 / 8.;
        let mut ok = 0;
        let mut bad = 0;
        for &(z, y) in &top {
            if z >= cut {
                if y {
                    ok += 1
                } else {
                    bad += 1
                }
            }
        }
        let utility = ok - 2 * bad;
        if utility > best {
            best = utility;
            m.cutoff = cut;
            println!("D threshold {cut} matches {ok} misses {bad}");
        }
    }
    let mut bytes = MAGIC.to_vec();
    for x in
        m.op.iter()
            .flatten()
            .chain(&m.pass)
            .chain(&m.read)
            .chain([&m.cutoff])
    {
        bytes.extend(x.to_le_bytes());
    }
    assert!(Aligner::decode(&bytes).is_some());
    std::fs::File::create_new(&args[3])
        .unwrap()
        .write_all(&bytes)
        .unwrap();
}

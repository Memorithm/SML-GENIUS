// CPU-only second stage; no evaluation files are accepted.
#![allow(dead_code)]
#[path = "../../crates/sml-tutor/src/bin/sml-tutor-a5/bounds15.rs"]
mod bounds;
#[path = "../../crates/sml-tutor/src/bin/sml-tutor-a5/judge14.rs"]
mod judge;
#[path = "../../crates/sml-tutor/src/bin/sml-tutor-a5/span13.rs"]
mod span;
use bounds::{options, Editor, DIM};
use judge::{Context, Judge};
use span::{norm, Query, Sample, Specificity, Weights};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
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
    let judge = Judge::read(&std::fs::read(std::path::Path::new(dir).join("judge.bin"))?)
        .ok_or("bad judge")?;
    let mut editor = Editor {
        weights: vec![0.; DIM],
        policy: [bounds::Cut::default(); 2],
    };
    let mut g2 = vec![0.05f32; DIM];
    let mut examples = Vec::new();
    for (_, q, d, y) in rows.iter().filter(|x| x.0 == 0) {
        let n = norm(d);
        let words = n.split_whitespace().collect::<Vec<_>>();
        let label = y.split_whitespace().collect::<Vec<_>>();
        let Some(i) = words.windows(label.len()).position(|v| v == label) else {
            continue;
        };
        let seq = Sample::new(&Query::new(q), d);
        let j = i + label.len() - 1;
        let l = seq.seq[i.saturating_sub(14)].lo;
        let r = seq.seq[(j + 14).min(seq.seq.len() - 1)].hi;
        let s = &d[l..r];
        examples.push((
            *q,
            s,
            &d[seq.seq[i].lo..seq.seq[j].hi],
            seq.seq[i..=j].iter().map(|t| t.lo - l).collect::<Vec<_>>(),
        ));
    }
    if examples.len() < 16000 || groups[1].len() < 150 {
        return Err("small split".into());
    }
    println!(
        "T {} conditional training examples. D {} questions.",
        examples.len(),
        rows.len() - examples.len()
    );
    let mut seed = 96874u64;
    let mut draw = |len| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed as usize % len
    };
    for epoch in 0..5 {
        let mut hits = 0;
        let mut fitted = 0;
        let mut total = 0;
        for i in (1..examples.len()).rev() {
            let j = draw(i + 1);
            examples.swap(i, j)
        }
        for (q, s, gold, anchors) in &examples {
            let choices = options(q, s, anchors[draw(anchors.len())]);
            let Some(target) = choices.iter().position(|v| v.text == *gold) else {
                continue;
            };
            let mut scores = choices
                .iter()
                .map(|c| c.score(&editor.weights))
                .collect::<Vec<_>>();
            let high = scores.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            hits += usize::from(scores[target] == high);
            fitted += 1;
            total += choices.len();
            let mut z = 0.;
            for a in &mut scores {
                *a = (*a - high).exp();
                z += *a
            }
            let mut deltas = Vec::with_capacity(choices.len() * 44);
            for (j, c) in choices.iter().enumerate() {
                let g = f32::from(u8::from(j == target)) - scores[j] / z;
                for &idx in &c.features {
                    deltas.push((idx, g))
                }
            }
            deltas.sort_unstable_by_key(|r| r.0);
            for group in deltas.chunk_by(|x, y| x.0 == y.0) {
                let id = group[0].0;
                let grad = group.iter().map(|v| v.1).sum::<f32>();
                g2[id] += grad * grad;
                editor.weights[id] += 0.09 * grad / g2[id].sqrt()
            }
        }
        println!(
            "epoch {} trained {} alternatives {} online_top1 {}",
            epoch + 1,
            fitted,
            total,
            hits
        );
    }
    // Calibrate on held-out contexts only. All candidates use the A14 reader.
    let docs = groups[1]
        .iter()
        .map(|t| (*t, chunks(t)))
        .collect::<BTreeMap<_, _>>();
    let mut dev = vec![];
    for (_, q, d, y) in rows.iter().filter(|r| r.0 == 1) {
        let ctx = Context::new(q, &model, &idf);
        let mut pool = docs
            .keys()
            .copied()
            .filter(|t| *t != *d && !format!(" {} ", norm(t)).contains(&format!(" {y} ")))
            .collect::<Vec<_>>();
        for i in (1..pool.len()).rev() {
            let j = draw(i + 1);
            pool.swap(i, j)
        }
        let mut hard = pool
            .iter()
            .map(|s| (ctx.q.overlap(s).0, *s))
            .collect::<Vec<_>>();
        hard.sort_by_key(|k| std::cmp::Reverse(k.0));
        for difficult in [false, true] {
            for on in [true, false] {
                let mut candidates = if on { docs[d].clone() } else { vec![] };
                for k in 0..if on { 4 } else { 5 } {
                    candidates.extend(&docs[if difficult { hard[k].1 } else { pool[k] }]);
                }
                let Some(b) = judge.best(
                    candidates
                        .into_iter()
                        .enumerate()
                        .map(|(i, d)| (i as u64, d)),
                    &ctx,
                    1024,
                ) else {
                    continue;
                };
                let old = norm(b.text) == *y;
                let (gain, hit) = editor
                    .rank(q, b.support, b.text)
                    .map_or((0., old), |v| (v.gain, norm(v.text) == *y));
                let f = ctx.document(b.support);
                dev.push((
                    difficult,
                    on,
                    old,
                    hit,
                    gain,
                    b.relevance,
                    b.rank,
                    ctx.anchored(b.support, false),
                    bounds::backed(&f),
                ));
            }
        }
    }
    for wide in [false, true] {
        let mut best = i32::MIN;
        for threshold in [0.0, 0.25, 0.5, 0.75, 1., 1.5, 2., 3., 5., 10.] {
            for support in [5., 4., 3., 2.25, 1.5, 1.0, 0.5] {
                for rank in [
                    0., -0.5, -1., -1.5, -1.75, -2., -2.25, -2.5, -2.75, -3., -3.5,
                ] {
                    let mut scores = [0; 6];
                    let mut gains = 0;
                    let mut lost = 0;
                    for &(hard, on, old, hit, gain, r, z, anchored, other) in &dev {
                        if (r >= 0. && z >= judge.confidence && anchored)
                            || (other
                                && r >= support
                                && (if wide { bounds::route(r, z) } else { z }) >= rank)
                        {
                            let correct = if gain > threshold { hit } else { old };
                            gains += i32::from(on && correct && !old);
                            lost += i32::from(on && !correct && old);
                            scores[usize::from(hard) * 3
                                + if on { usize::from(!correct) } else { 2 }] += 1
                        }
                    }
                    let [a, b, c, d, e, f] = scores;
                    let value = 5 * (a + d) - b - e - 16 * c - 6 * f;
                    if c <= 3 && f <= 14 && value > best {
                        best = value;
                        editor.policy[usize::from(wide)] = bounds::Cut {
                            min_gain: threshold,
                            support,
                            floor: rank,
                        };
                        println!("DEV broad={wide} gain {threshold} support {support} floor {rank} scores {scores:?} paired +{gains} -{lost} utility {value}");
                    }
                }
            }
        }
        if best <= 0 {
            return Err("no operating point".into());
        }
    }
    let mut bytes = b"SML15E01".to_vec();
    for f in editor
        .policy
        .iter()
        .flat_map(|p| [p.min_gain, p.support, p.floor])
        .chain(editor.weights.iter().copied())
    {
        bytes.extend(f.to_le_bytes())
    }
    assert!(Editor::read(&bytes).is_some());
    std::fs::File::create_new(out)?.write_all(&bytes)?;
    Ok(())
}

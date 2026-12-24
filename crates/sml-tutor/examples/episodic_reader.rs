//! Lesson: fit the integer votes of the span reader on public questions.
//!
//! `episodic_reader SIGNATURES KINDS NEW_IMAGE EPOCHS TRAIN... -- DEV...`
//! Rows are `question \t passage \t answer start \t answer end`, in bytes.
//! The fit is a multinomial logistic regression over all spans of a passage
//! with AdaGrad, on four fixed shards whose weights are averaged, so the
//! image depends only on the inputs.
use sml_tutor::episodic::{
    kinds::Kinds,
    reader::{features, span, Place, Question, Reader, Sentence, SPAN},
    signature::Signatures,
    text::{sentences, tokenize},
};
use std::{collections::HashMap, error::Error, fs, path::Path, thread, time::Instant};

const BITS: u32 = 23;
const THREADS: usize = 4;

struct Passage {
    text: String,
    sentences: Vec<Sentence>,
    /// Byte bounds of every token of every sentence.
    bounds: Vec<Vec<(usize, usize)>>,
}
struct Row {
    question: Question,
    passage: usize,
    gold: Option<(usize, usize, usize)>,
    answer: String,
}
fn load(
    path: &str,
    senses: &Signatures,
    passages: &mut Vec<Passage>,
) -> Result<Vec<Row>, Box<dyn Error>> {
    let raw = fs::read_to_string(path)?;
    let mut known: HashMap<&str, usize> = HashMap::new();
    let mut rows = Vec::new();
    for l in raw.lines() {
        let f: Vec<&str> = l.split('\t').collect();
        let [q, c, a, b] = f.as_slice() else {
            return Err("four columns".into());
        };
        let (a, b): (usize, usize) = (a.parse()?, b.parse()?);
        let passage = *known.entry(c).or_insert_with(|| {
            let mut p = Passage {
                text: (*c).to_owned(),
                sentences: vec![],
                bounds: vec![],
            };
            for (x, y) in sentences(c) {
                let t = tokenize(&c[x..y]);
                p.sentences.push(Sentence::new(&t, &c[x..y], senses));
                p.bounds
                    .push(t.iter().map(|t| (x + t.lo, x + t.hi)).collect());
            }
            passages.push(p);
            passages.len() - 1
        });
        let gold = passages[passage]
            .bounds
            .iter()
            .enumerate()
            .find_map(|(k, t)| {
                let i = t
                    .iter()
                    .position(|v| v.0 <= a && a < v.1)
                    .or_else(|| t.iter().position(|v| v.0 >= a && v.0 < b))?;
                let j = t.iter().rposition(|v| v.0 < b && v.0 >= t[i].0)?;
                (b <= t.last()?.1 + 1 && j < i + SPAN).then_some((k, i, j))
            });
        rows.push(Row {
            question: Question::new(q, senses),
            passage,
            gold,
            answer: c[a..b].to_owned(),
        });
    }
    Ok(rows)
}
fn places(q: &Question, p: &Passage, senses: &Signatures) -> Vec<Place> {
    let c: Vec<f32> = p.sentences.iter().map(|s| q.cover(s, senses)).collect();
    let top = c.iter().copied().fold(0., f32::max);
    c.iter()
        .map(|&v| Place {
            cover: v,
            gap: top - v,
        })
        .collect()
}
struct Fit {
    w: Vec<f32>,
    g: Vec<f32>,
}
impl Fit {
    fn sum(&self, f: &[u32]) -> f32 {
        f.iter()
            .map(|i| self.w[(i & ((1 << BITS) - 1)) as usize])
            .sum()
    }
    fn step(&mut self, f: &[u32], d: f32, rate: f32) {
        for i in f {
            let i = (i & ((1 << BITS) - 1)) as usize;
            self.g[i] += d * d;
            self.w[i] -= rate * d / (self.g[i].sqrt() + 1e-6);
        }
    }
    /// `salt` hides a fixed eighth of the features during one visit, so that
    /// no answer depends on a single memorized word.
    fn learn(&mut self, r: &Row, p: &Passage, senses: &Signatures, rate: f32, salt: u32) -> f32 {
        let Some(gold) = r.gold else { return 0. };
        let place = places(&r.question, p, senses);
        let mut buffer = Vec::new();
        let mut parts = Vec::new();
        let mut scores: Vec<(usize, usize, usize, f32)> = Vec::new();
        for (k, s) in p.sentences.iter().enumerate() {
            let mut f = features(&r.question, s, senses, place[k]);
            let keep = |v: &u32| (v ^ salt).wrapping_mul(0x9e37_79b1) >> 29 != 0;
            f.start
                .iter_mut()
                .chain(&mut f.end)
                .for_each(|v| v.retain(keep));
            let a: Vec<f32> = f.start.iter().map(|v| self.sum(v)).collect();
            let b: Vec<f32> = f.end.iter().map(|v| self.sum(v)).collect();
            let c = self.sum(&f.common);
            for (i, a) in a.iter().enumerate() {
                for (j, b) in b.iter().enumerate().skip(i).take(SPAN) {
                    span(&r.question, s, senses, i, j, &mut buffer);
                    scores.push((k, i, j, c + a + b + self.sum(&buffer)));
                }
            }
            parts.push(f);
        }
        let top = scores.iter().map(|v| v.3).fold(f32::MIN, f32::max);
        let mass: f32 = scores.iter().map(|v| (v.3 - top).exp()).sum();
        let mut start: Vec<Vec<f32>> = p.sentences.iter().map(|s| vec![0.; s.len()]).collect();
        let mut end = start.clone();
        let mut common = vec![0f32; parts.len()];
        let mut loss = 0.;
        for &(k, i, j, v) in &scores {
            let y = (k, i, j) == gold;
            let pr = (v - top).exp() / mass;
            if y {
                loss = -pr.max(1e-9).ln();
            }
            let d = pr - f32::from(u8::from(y));
            start[k][i] += d;
            end[k][j] += d;
            common[k] += d;
            if d.abs() > 2e-3 {
                span(&r.question, &p.sentences[k], senses, i, j, &mut buffer);
                self.step(&buffer, d, rate);
            }
        }
        for (k, f) in parts.iter().enumerate() {
            for (d, v) in start[k]
                .iter()
                .zip(&f.start)
                .chain(end[k].iter().zip(&f.end))
            {
                if d.abs() > 2e-3 {
                    self.step(v, *d, rate);
                }
            }
            if common[k].abs() > 2e-3 {
                self.step(&f.common, common[k], rate);
            }
        }
        loss
    }
}
fn normal(s: &str) -> Vec<String> {
    tokenize(s)
        .into_iter()
        .map(|t| t.lower)
        .filter(|w| {
            !matches!(
                w.as_str(),
                "a" | "an" | "the" | "le" | "la" | "les" | "l" | "un" | "une" | "du" | "des"
            )
        })
        .collect()
}
fn score(reader: &Reader, rows: &[Row], passages: &[Passage]) -> (f32, f32, f32) {
    let parts: Vec<(f32, f32, f32)> = thread::scope(|s| {
        let jobs: Vec<_> = (0..THREADS)
            .map(|k| {
                s.spawn(move || {
                    let (mut em, mut f1, mut place) = (0., 0., 0.);
                    for r in rows.iter().skip(k).step_by(THREADS) {
                        let p = &passages[r.passage];
                        let Some(f) =
                            reader.best(&r.question, &p.sentences, &vec![0.; p.sentences.len()])
                        else {
                            continue;
                        };
                        let b = &p.bounds[f.sentence];
                        let text = &p.text[b[f.lo].0..b[f.hi].1];
                        let (x, mut y) = (normal(text), normal(&r.answer));
                        em += f32::from(u8::from(x == y));
                        place += f32::from(u8::from(r.gold.is_some_and(|g| g.0 == f.sentence)));
                        let (n, m) = (x.len() as f32, y.len() as f32);
                        let same = x
                            .iter()
                            .filter(|w| {
                                y.iter()
                                    .position(|v| v == *w)
                                    .map(|i| y.swap_remove(i))
                                    .is_some()
                            })
                            .count() as f32;
                        if same > 0. {
                            f1 += 2. * same / (n + m);
                        }
                    }
                    (em, f1, place)
                })
            })
            .collect();
        jobs.into_iter()
            .map(|j| j.join().expect("worker"))
            .collect()
    });
    let n = rows.len() as f32 / 100.;
    let t = parts
        .iter()
        .fold((0., 0., 0.), |a, b| (a.0 + b.0, a.1 + b.1, a.2 + b.2));
    (t.0 / n, t.1 / n, t.2 / n)
}
fn quantize(w: &[f32]) -> (Vec<i8>, f32) {
    let mut a: Vec<f32> = w.iter().map(|v| v.abs()).filter(|v| *v > 0.).collect();
    a.sort_by(f32::total_cmp);
    let top = a
        .get(a.len() * 9995 / 10000)
        .copied()
        .unwrap_or(1.)
        .max(1e-3);
    let scale = 127. / top;
    (
        w.iter()
            .map(|v| (v * scale).round().clamp(-127., 127.) as i8)
            .collect(),
        scale,
    )
}
fn main() -> Result<(), Box<dyn Error>> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [senses, kinds, output, epochs, files @ ..] = a.as_slice() else {
        return Err("SIGNATURES KINDS NEW_IMAGE EPOCHS TRAIN... -- DEV...".into());
    };
    let senses = Signatures::load(Path::new(senses))?;
    let kinds = Kinds::load(Path::new(kinds))?.encode();
    let cut = files.iter().position(|f| f == "--").unwrap_or(files.len());
    let mut passages = Vec::new();
    let mut train = Vec::new();
    for f in &files[..cut] {
        train.extend(load(f, &senses, &mut passages)?);
    }
    let dev: Vec<(String, Vec<Row>)> = files[(cut + 1).min(files.len())..]
        .iter()
        .map(|f| Ok((f.clone(), load(f, &senses, &mut passages)?)))
        .collect::<Result<_, Box<dyn Error>>>()?;
    println!(
        "train={} usable={} passages={}",
        train.len(),
        train.iter().filter(|r| r.gold.is_some()).count(),
        passages.len()
    );
    // A fixed permutation mixes the languages.
    let mut order: Vec<usize> = (0..train.len()).collect();
    order.sort_by_key(|&i| (i as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15));
    let n = 1usize << BITS;
    let mut w = vec![0f32; n];
    let mut g = vec![0f32; n];
    for epoch in 0..epochs.parse::<usize>()? {
        let start = Instant::now();
        let mut loss = 0.;
        const ROUNDS: usize = 4;
        for round in 0..ROUNDS {
            let parts: Vec<(Fit, f32)> = thread::scope(|s| {
                let jobs: Vec<_> = (0..THREADS)
                    .map(|k| {
                        let mut fit = Fit {
                            w: w.clone(),
                            g: g.clone(),
                        };
                        let (order, train, passages, senses) = (&order, &train, &passages, &senses);
                        s.spawn(move || {
                            let mut loss = 0.;
                            for &i in order
                                .iter()
                                .skip(round * THREADS + k)
                                .step_by(ROUNDS * THREADS)
                            {
                                loss += fit.learn(
                                    &train[i],
                                    &passages[train[i].passage],
                                    senses,
                                    0.1,
                                    (epoch * 1_000_003 + i) as u32,
                                );
                            }
                            (fit, loss)
                        })
                    })
                    .collect();
                jobs.into_iter()
                    .map(|j| j.join().expect("worker"))
                    .collect()
            });
            w.fill(0.);
            let old = g.clone();
            for (f, l) in parts {
                loss += l;
                for i in 0..n {
                    w[i] += f.w[i] / THREADS as f32;
                    g[i] += f.g[i] - old[i];
                }
            }
        }
        let (votes, scale) = quantize(&w);
        let used = votes.iter().filter(|v| **v != 0).count();
        let own = Signatures::decode(&senses.encode()).ok_or("signatures")?;
        let table = Kinds::decode(&kinds).ok_or("kinds")?;
        let reader = Reader::new(own, table, votes, scale).ok_or("reader")?;
        println!(
            "epoch={epoch} loss={:.4} votes={used} seconds={:.0}",
            loss / train.len() as f32,
            start.elapsed().as_secs_f32()
        );
        for (f, rows) in &dev {
            let (em, f1, place) = score(&reader, rows, &passages);
            println!(
                "  {} n={} em={em:.2} f1={f1:.2} sentence={place:.2}",
                Path::new(f)
                    .file_name()
                    .and_then(|v| v.to_str())
                    .unwrap_or(""),
                rows.len()
            );
        }
        if epoch + 1 == epochs.parse::<usize>()? {
            let image = reader.encode();
            println!(
                "bytes={} sha256={}",
                image.len(),
                sml_tutor::hash::Digest::of(&image).to_hex()
            );
            fs::write(output, image)?;
        }
    }
    Ok(())
}

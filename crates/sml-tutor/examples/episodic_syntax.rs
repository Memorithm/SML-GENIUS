//! Lesson: fit the integer votes of the directed parser on public treebanks.
//!
//! `episodic_syntax SIGNATURES FORMS NEW_IMAGE EPOCHS EN.train EN.dev FR.train FR.dev`
//! Rows are `form \t category \t head \t relation`; an empty line ends a
//! sentence. `FORMS` rows are `language \t form \t category \t dictionary form`.
//! Both voters are averaged perceptrons; the parser explores its own
//! mistakes with a dynamic oracle. One thread per language, no shared state.
use sml_tutor::episodic::{
    signature::Signatures,
    syntax::{
        cell, kind, tag_features, Cell, Forms, Move, State, Syntax, Votes, ARC_BITS, ARC_ROW,
        LABELS, TAGS, TAG_BITS, TAG_ROW,
    },
    text::lemma,
};
use std::{error::Error, fs, path::Path, thread, time::Instant};

type Fault = Box<dyn Error + Send + Sync>;
struct Sentence {
    cells: Vec<Cell>,
    tags: Vec<u8>,
    head: Vec<usize>,
    label: Vec<u8>,
}
fn load(path: &str, senses: &Signatures) -> Result<Vec<Sentence>, Fault> {
    let raw = fs::read_to_string(path)?;
    let mut out = Vec::new();
    for block in raw.split("\n\n").filter(|b| !b.trim().is_empty()) {
        let rows: Vec<Vec<&str>> = block.lines().map(|l| l.split('\t').collect()).collect();
        let n = rows.len();
        let mut s = Sentence {
            cells: vec![],
            tags: vec![],
            head: vec![],
            label: vec![],
        };
        for r in rows {
            let [form, tag, head, label] = r.as_slice() else {
                return Err("four columns".into());
            };
            s.cells.push(cell(form, senses));
            s.tags
                .push(TAGS.iter().position(|t| t == tag).unwrap_or(19) as u8);
            let h: usize = head.parse()?;
            s.head.push(if h == 0 { n } else { h - 1 });
            s.label
                .push(LABELS.iter().position(|t| t == label).unwrap_or(34) as u8);
        }
        s.head.push(usize::MAX);
        out.push(s);
    }
    Ok(out)
}
/// Averaged integer table.
struct Table {
    row: usize,
    now: Vec<i32>,
    sum: Vec<i64>,
    clock: i64,
}
impl Table {
    fn new(row: usize, bits: u32) -> Self {
        Self {
            row,
            now: vec![0; row << bits],
            sum: vec![0; row << bits],
            clock: 1,
        }
    }
    fn score(&self, f: &[u32]) -> Vec<i32> {
        let mut out = vec![0; self.row];
        for i in f {
            let at = *i as usize * self.row;
            for (o, v) in out.iter_mut().zip(&self.now[at..at + self.row]) {
                *o += v;
            }
        }
        out
    }
    fn step(&mut self, f: &[u32], good: usize, bad: usize) {
        for i in f {
            for (k, d) in [(good, 1), (bad, -1)] {
                let at = *i as usize * self.row + k;
                self.now[at] += d;
                self.sum[at] += i64::from(d) * self.clock;
            }
        }
    }
    /// Average, then one common scale into eight bits.
    fn votes(&self) -> Vec<i8> {
        let v: Vec<f32> = self
            .now
            .iter()
            .zip(&self.sum)
            .map(|(n, s)| *n as f32 - *s as f32 / self.clock as f32)
            .collect();
        let mut top: Vec<f32> = v.iter().map(|v| v.abs()).filter(|v| *v > 0.).collect();
        top.sort_unstable_by(f32::total_cmp);
        let limit = top
            .get(top.len().saturating_sub(1 + top.len() / 5000))
            .copied()
            .unwrap_or(1.)
            .max(1e-6);
        v.iter()
            .map(|v| (v / limit * 127.).round().clamp(-127., 127.) as i8)
            .collect()
    }
}
fn shuffle<T>(v: &mut [T], seed: &mut u64) {
    for i in (1..v.len()).rev() {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        v.swap(i, (*seed % (i as u64 + 1)) as usize);
    }
}
fn categories(data: &[&Sentence], epochs: usize) -> Votes {
    let mut t = Table::new(TAG_ROW, TAG_BITS);
    let mut order: Vec<usize> = (0..data.len()).collect();
    let mut seed = 0x9e37_79b9_7f4a_7c15;
    let mut f = Vec::new();
    for _ in 0..epochs {
        shuffle(&mut order, &mut seed);
        for &i in &order {
            let s = data[i];
            let mut own = Vec::with_capacity(s.tags.len());
            for k in 0..s.tags.len() {
                tag_features(&s.cells, &own, k, &mut f);
                let v = t.score(&f);
                let best = (0..TAGS.len()).max_by_key(|&k| v[k]).unwrap_or(0);
                if best != s.tags[k] as usize {
                    t.step(&f, s.tags[k] as usize, best);
                }
                t.clock += 1;
                own.push(best as u8);
            }
        }
    }
    Votes {
        tag: t.votes(),
        arc: vec![],
    }
}
/// Best zero-cost action, best action overall.
fn choices(s: &State, gold: &Sentence, v: &[i32]) -> (usize, usize) {
    let cost =
        [Move::Shift, Move::Left, Move::Right].map(|m| s.legal(m).then(|| s.cost(m, &gold.head)));
    let least = cost.iter().flatten().copied().min().unwrap_or(0);
    let (mut good, mut best) = (None::<usize>, None::<usize>);
    for a in 0..ARC_ROW {
        let m = kind(a);
        let Some(c) = cost[m as usize] else { continue };
        if best.is_none_or(|b| v[a] > v[b]) {
            best = Some(a);
        }
        if c != least {
            continue;
        }
        if m != Move::Shift {
            let d = s.stack[s.stack.len() - 1];
            let h = if m == Move::Left {
                s.next
            } else {
                s.stack[s.stack.len() - 2]
            };
            if gold.head[d] == h && (a - 1) % LABELS.len() != gold.label[d] as usize {
                continue;
            }
        }
        if good.is_none_or(|b| v[a] > v[b]) {
            good = Some(a);
        }
    }
    (good.unwrap_or(0), best.unwrap_or(0))
}
fn arcs(data: &[(&Sentence, Vec<u8>)], epochs: usize) -> Vec<i8> {
    let mut t = Table::new(ARC_ROW, ARC_BITS);
    let mut order: Vec<usize> = (0..data.len()).collect();
    let mut seed = 0x2545_f491_4f6c_dd1d;
    let mut f = Vec::new();
    for epoch in 0..epochs {
        shuffle(&mut order, &mut seed);
        for &i in &order {
            let (g, tags) = &data[i];
            let mut s = State::new(g.cells.len());
            while !s.done() {
                s.features(&g.cells, tags, &mut f);
                let v = t.score(&f);
                let (good, best) = choices(&s, g, &v);
                if good != best {
                    t.step(&f, good, best);
                }
                t.clock += 1;
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                s.apply(if epoch > 0 && seed % 10 != 0 {
                    best
                } else {
                    good
                });
            }
        }
    }
    t.votes()
}
fn check(v: &Votes, data: &[Sentence]) -> String {
    let punct = 1u8;
    let (mut n, mut tag, mut arc, mut lab) = (0, 0, 0, 0);
    let mut words = 0;
    let clock = Instant::now();
    for s in data {
        let tags = v.tags(&s.cells);
        let t = v.tree(&s.cells, &tags);
        for (i, own) in tags.iter().enumerate() {
            words += 1;
            tag += usize::from(*own == s.tags[i]);
            if s.label[i] != punct {
                n += 1;
                arc += usize::from(t.head[i] == s.head[i]);
                lab += usize::from(t.head[i] == s.head[i] && t.label[i] == s.label[i]);
            }
        }
    }
    let p = |a: usize, b: usize| 100. * a as f64 / b as f64;
    format!(
        "words {words} categories {:.2} heads {:.2} labelled {:.2} ({:.0} words/s)",
        p(tag, words),
        p(arc, n),
        p(lab, n),
        words as f64 / clock.elapsed().as_secs_f64()
    )
}
fn lesson(train: &str, dev: &str, epochs: usize, senses: &Signatures) -> Result<Votes, Fault> {
    const FOLDS: usize = 5;
    let (train, dev) = (load(train, senses)?, load(dev, senses)?);
    // The parser must meet the category errors it will see in use.
    let mut own: Vec<(&Sentence, Vec<u8>)> = Vec::new();
    for fold in 0..FOLDS {
        let rest: Vec<&Sentence> = train
            .iter()
            .enumerate()
            .filter(|(i, _)| i % FOLDS != fold)
            .map(|v| v.1)
            .collect();
        let v = categories(&rest, 3);
        own.extend(
            train
                .iter()
                .skip(fold)
                .step_by(FOLDS)
                .map(|s| (s, v.tags(&s.cells))),
        );
    }
    let all: Vec<&Sentence> = train.iter().collect();
    let mut v = categories(&all, 5);
    v.arc = arcs(&own, epochs);
    println!("{}", check(&v, &dev));
    Ok(v)
}
fn main() -> Result<(), Fault> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [senses, forms, out, epochs, et, ed, ft, fd] = a.as_slice() else {
        return Err("SIGNATURES FORMS NEW_IMAGE EPOCHS EN.train EN.dev FR.train FR.dev".into());
    };
    let senses = Signatures::load(Path::new(senses))?;
    let epochs = epochs.parse()?;
    let clock = Instant::now();
    let (en, fr) = thread::scope(|s| {
        let en = s.spawn(|| lesson(et, ed, epochs, &senses));
        let fr = s.spawn(|| lesson(ft, fd, epochs, &senses));
        (en.join(), fr.join())
    });
    let en = en.map_err(|_| "English lesson")??;
    let fr = fr.map_err(|_| "French lesson")??;
    let forms = fs::read_to_string(forms)?;
    let forms = ["en", "fr"].map(|language| {
        // Keep what the suffix rules of the memory cannot already reduce.
        Forms::new(forms.lines().filter_map(|l| {
            let mut f = l.split('\t');
            let (l, w, c, b) = (f.next()?, f.next()?, f.next()?, f.next()?);
            (l == language && lemma(w) != lemma(b)).then_some((w, c, b))
        }))
    });
    let image = Syntax::new([en, fr], forms).ok_or("sizes")?.encode();
    fs::write(out, &image)?;
    println!(
        "{} bytes, {:.1} s",
        image.len(),
        clock.elapsed().as_secs_f64()
    );
    Ok(())
}

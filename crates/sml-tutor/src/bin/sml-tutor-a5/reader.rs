// Structured pointer decoder. Two learned boundaries plus length and shape.
// No token from the question or an example is stored in the checkpoint.
use std::io::{self, Read};
use std::path::Path;
const BINS: usize = 1 << 18;
const MAX_SPAN: usize = 12;
pub struct Pointer {
    pub weights: Vec<f32>,
}
pub struct Span {
    pub lo: usize,
    pub hi: usize,
    pub margin: f32,
}
struct Word {
    start: usize,
    end: usize,
    key: u32,
    shape: u32,
    sentence: usize,
    hit: bool,
}
fn hash(s: &str) -> u32 {
    let mut h = 2166136261u32;
    for b in s.to_lowercase().bytes() {
        h = (h ^ u32::from(b)).wrapping_mul(16777619)
    }
    h
}
fn lex(s: &str) -> Vec<Word> {
    let mut out = vec![];
    let mut sent = 0;
    let mut begin = None;
    for (i, c) in s.char_indices().chain(std::iter::once((s.len(), ' '))) {
        if c.is_alphanumeric() {
            begin.get_or_insert(i);
            continue;
        }
        if let Some(start) = begin.take() {
            let w = &s[start..i];
            let first = w.chars().next().unwrap();
            let shape = if first.is_numeric() {
                3
            } else if first.is_uppercase() {
                2
            } else if w.len() < 4 {
                1
            } else {
                0
            };
            out.push(Word {
                start,
                end: i,
                key: hash(w),
                shape,
                sentence: sent,
                hit: false,
            });
        }
        if matches!(c, '.' | '!' | '?' | ';') {
            sent += 1;
        }
    }
    out
}
fn feature(tag: u32, value: u32) -> usize {
    let h = tag.wrapping_mul(0x9e3779b9) ^ value.wrapping_mul(0x85ebca6b);
    ((h ^ (h >> 16)) as usize) & (BINS - 1)
}
struct Sample {
    tokens: Vec<Word>,
    features: Vec<[usize; 22]>,
    kind: u32,
}
impl Sample {
    fn new(q: &str, text: &str) -> Self {
        let mut tokens = lex(text);
        let query = lex(q);
        let first = query.first().map_or(0, |t| t.key);
        let kind = if ["when", "quand", "date", "year", "année"]
            .iter()
            .any(|w| query.iter().any(|v| v.key == hash(w)))
        {
            1
        } else if ["many", "much", "long", "combien", "number"]
            .iter()
            .any(|w| query.iter().any(|v| v.key == hash(w)))
        {
            2
        } else if ["who", "qui", "whom", "whose"]
            .iter()
            .any(|s| hash(s) == first)
        {
            3
        } else if ["where", "où"].iter().any(|s| hash(s) == first) {
            4
        } else {
            0
        };
        let mut coverage = vec![0u32; tokens.last().map_or(0, |w| w.sentence + 1)];
        for t in &mut tokens {
            t.hit = query.iter().any(|a| a.key == t.key && a.end - a.start > 2);
            coverage[t.sentence] += u32::from(t.hit);
        }
        let mut features = Vec::with_capacity(tokens.len());
        for (i, w) in tokens.iter().enumerate() {
            let left = i.checked_sub(1).map(|p| &tokens[p]);
            let right = tokens.get(i + 1);
            let a = left.map_or(0, |z| z.key);
            let b = right.map_or(0, |z| z.key);
            let prev = left.map_or(4, |z| z.shape);
            let next = right.map_or(4, |z| z.shape);
            let side = |p: usize, e: usize| {
                tokens[p..e]
                    .iter()
                    .filter(|z| z.hit && z.sentence == w.sentence)
                    .count()
                    .min(4) as u32
            };
            let before = side(i.saturating_sub(6), i);
            let after = side(i + 1, (i + 7).min(tokens.len()));
            let shape = prev * 25 + 5 * w.shape + next;
            let punctuation = |p: usize| text.as_bytes().get(p).map_or(0, |v| u32::from(*v));
            let fs = [
                w.key,
                a,
                b,
                a ^ b.rotate_left(7),
                kind * 8 + w.shape,
                shape,
                kind * 128 + shape,
                u32::from(w.hit),
                before,
                after,
                before * 5 + after,
                coverage[w.sentence].min(12),
                u32::from(left.is_some_and(|t| t.hit)),
                u32::from(right.is_some_and(|t| t.hit)),
                first ^ a,
                first ^ b,
                first ^ w.key,
                punctuation(w.start.wrapping_sub(1)),
                punctuation(w.end),
                i.min(4) as u32,
                (w.end - w.start).min(12) as u32,
                kind ^ w.key.rotate_left(11),
            ];
            features.push(std::array::from_fn(|j| feature(j as u32, fs[j])));
        }
        Self {
            tokens,
            features,
            kind,
        }
    }
    fn joint(&self, i: usize, j: usize) -> [usize; 3] {
        let len = (j - i) as u32;
        [
            feature(23, len),
            feature(24, len + self.kind * 16),
            feature(
                25,
                self.tokens[i].shape * 4 + self.tokens[j].shape + len * 16,
            ),
        ]
    }
    fn best(&self, m: &Pointer) -> Option<(usize, usize, f32)> {
        let scores = self
            .features
            .iter()
            .map(|fs| {
                let mut l = 0.;
                let mut r = 0.;
                for &f in fs {
                    l += m.weights[f];
                    r += m.weights[BINS + f];
                }
                (l, r)
            })
            .collect::<Vec<_>>();
        let mut top = f32::NEG_INFINITY;
        let mut second = top;
        let mut pair = None;
        for (i, &(l, _)) in scores.iter().enumerate() {
            for (j, &(_, r)) in scores.iter().enumerate().skip(i).take(MAX_SPAN) {
                let mut score = l + r;
                for k in self.joint(i, j) {
                    score += m.weights[k + 2 * BINS]
                }
                if score > top {
                    second = top;
                    top = score;
                    pair = Some((i, j))
                } else if score > second {
                    second = score
                }
            }
        }
        pair.map(|(i, j)| (i, j, (top - second).min(1000.)))
    }
}
impl Pointer {
    pub fn blank() -> Self {
        Self {
            weights: vec![0.; 3 * BINS],
        }
    }
    pub fn load(path: &Path) -> io::Result<Self> {
        let mut file = std::io::BufReader::new(std::fs::File::open(path)?);
        let mut head = [0; 8];
        file.read_exact(&mut head)?;
        if &head != b"SML11P01" {
            return Err(io::Error::other("bad pointer version"));
        }
        let mut out = Self::blank();
        let mut b = [0; 4];
        for x in &mut out.weights {
            file.read_exact(&mut b)?;
            *x = f32::from_le_bytes(b);
            if !x.is_finite() || x.abs() > 1e5 {
                return Err(io::Error::other("invalid pointer"));
            }
        }
        if file.read(&mut [0])? > 0 {
            return Err(io::Error::other("trailing bytes"));
        }
        Ok(out)
    }
    pub fn predict(&self, q: &str, text: &str) -> Option<Span> {
        let sample = Sample::new(q, text);
        let (i, j, margin) = sample.best(self)?;
        Some(Span {
            lo: sample.tokens[i].start,
            hi: sample.tokens[j].end,
            margin,
        })
    }
}

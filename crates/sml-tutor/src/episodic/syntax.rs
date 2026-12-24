//! Directed syntax: a word-category voter followed by a greedy transition
//! parser. Every decision is a sum of small integer votes indexed by boolean
//! observations; one table per language, no matrix product. The tree says who
//! acts, on whom, and which clause is asserted; it never decides an answer.
use super::signature::{Meaning, Signatures};
use std::ops::Range;

pub const TAGS: [&str; 25] = [
    "NOUN",
    "ADP",
    "PUNCT",
    "DET",
    "PROPN",
    "ADJ",
    "PRON",
    "AUX.Fin",
    "VERB.Fin",
    "ADV",
    "CCONJ",
    "VERB.Inf",
    "VERB.Ppart",
    "NUM",
    "SCONJ",
    "VERB.Ger",
    "PART",
    "PRON.Rel",
    "ADV.Neg",
    "X",
    "PART.Neg",
    "AUX.Inf",
    "SYM",
    "AUX.Ppart",
    "AUX.Ger",
];
pub const LABELS: [&str; 36] = [
    "case",
    "punct",
    "det",
    "nmod",
    "nsubj",
    "obl",
    "root",
    "amod",
    "advmod",
    "obj",
    "conj",
    "cc",
    "mark",
    "aux",
    "flat",
    "cop",
    "compound",
    "xcomp",
    "advcl",
    "appos",
    "acl",
    "acl:relcl",
    "nummod",
    "aux:pass",
    "nsubj:pass",
    "ccomp",
    "expl",
    "fixed",
    "parataxis",
    "iobj",
    "obl:agent",
    "discourse",
    "list",
    "csubj",
    "dep",
    "vocative",
];
/// Votes of one tag observation, then of one transition observation.
pub const TAG_ROW: usize = 32;
pub const ARC_ROW: usize = 1 + 2 * LABELS.len();
pub const TAG_BITS: u32 = 16;
pub const ARC_BITS: u32 = 16;
const MAGIC: &[u8; 8] = b"SML25Y02";
const NONE: usize = usize::MAX;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Word {
    pub lo: usize,
    pub hi: usize,
    pub lower: String,
}
/// One word of a parsed sentence. `head` is a word position, or the word
/// itself for the root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub word: Word,
    pub tag: u8,
    pub head: usize,
    pub label: u8,
}
impl Node {
    pub fn tag(&self) -> &'static str {
        TAGS[self.tag as usize]
    }
    pub fn label(&self) -> &'static str {
        LABELS[self.label as usize]
    }
}

/// Words and marks, with the elisions and contractions of both languages.
pub fn words(s: &str, french: bool) -> Vec<Word> {
    let c: Vec<(usize, char)> = s.char_indices().collect();
    let at = |i: usize| c.get(i).map_or(s.len(), |v| v.0);
    let quote = |c: char| matches!(c, '\'' | '’');
    let mut cuts: Vec<Range<usize>> = Vec::new();
    let mut i = 0;
    while i < c.len() {
        let v = c[i].1;
        if v.is_whitespace() {
            i += 1;
            continue;
        }
        let start = i;
        if !v.is_alphanumeric() {
            // A contraction such as 's or 're, otherwise a single mark.
            let tail = c[i + 1..]
                .iter()
                .take_while(|v| v.1.is_alphanumeric())
                .count();
            let glued = i > 0 && c[i - 1].1.is_alphanumeric();
            i += if quote(v) && !french && glued && (1..=2).contains(&tail) {
                1 + tail
            } else {
                1
            };
            cuts.push(start..i);
            continue;
        }
        while i < c.len() {
            let v = c[i].1;
            let next = c.get(i + 1).is_some_and(|n| n.1.is_alphanumeric());
            let digits = c[i - usize::from(i > start)].1.is_ascii_digit()
                && c.get(i + 1).is_some_and(|n| n.1.is_ascii_digit());
            let short = v == '.' && next && (i - start == 1 || (i > 1 && c[i - 2].1 == '.'));
            if v.is_alphanumeric() || (matches!(v, ',' | '.' | ':') && digits) || short {
                i += 1;
            } else if french && quote(v) && next {
                let w: String = c[start..i]
                    .iter()
                    .map(|v| v.1)
                    .collect::<String>()
                    .to_lowercase();
                i += 1;
                if w != "aujourd" && w != "quelqu" {
                    break;
                }
            } else if french && v == '-' && next {
                let w: String = c[i + 1..]
                    .iter()
                    .take_while(|v| v.1.is_alphanumeric())
                    .map(|v| v.1)
                    .collect();
                if matches!(
                    w.as_str(),
                    "t" | "il"
                        | "elle"
                        | "on"
                        | "ils"
                        | "elles"
                        | "vous"
                        | "tu"
                        | "je"
                        | "nous"
                        | "ce"
                        | "le"
                        | "la"
                        | "les"
                        | "ci"
                        | "là"
                ) {
                    break;
                }
                i += 1;
            } else {
                break;
            }
        }
        // English "didn't" is "did" + "n't".
        let not = !french
            && i >= start + 2
            && c.get(i).is_some_and(|v| quote(v.1))
            && matches!(c[i - 1].1, 'n' | 'N')
            && c.get(i + 1).is_some_and(|v| matches!(v.1, 't' | 'T'));
        if not {
            cuts.push(start..i - 1);
            cuts.push(i - 1..i + 2);
            i += 2;
        } else {
            cuts.push(start..i);
        }
    }
    cuts.into_iter()
        .map(|r| {
            let (lo, hi) = (at(r.start), at(r.end));
            Word {
                lo,
                hi,
                lower: s[lo..hi].to_lowercase().replace('’', "'"),
            }
        })
        .collect()
}

/// What the voters see of a word.
#[derive(Clone, Copy, Default)]
pub struct Cell {
    form: u32,
    suffix: [u32; 2],
    coarse: u32,
    fine: u32,
    shape: u32,
}
fn hash(s: &str) -> u32 {
    s.bytes().fold(0x811c_9dc5, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
    })
}
fn mix(t: u32, a: u32, b: u32, c: u32) -> u32 {
    let mut h = t.wrapping_mul(0x9e37_79b1) ^ a.wrapping_mul(0x85eb_ca6b);
    h = (h ^ (h >> 15)).wrapping_mul(0xc2b2_ae35) ^ b.wrapping_mul(0x27d4_eb2f);
    h = (h ^ (h >> 13)).wrapping_mul(0x1656_67b1) ^ c.wrapping_mul(0x9e37_79b1);
    h = (h ^ (h >> 16)).wrapping_mul(0x85eb_ca6b);
    h ^ (h >> 14)
}
/// `raw` keeps the case of the source.
pub fn cell(raw: &str, senses: &Signatures) -> Cell {
    let lower = raw.to_lowercase().replace('’', "'");
    let tail = |n: usize| {
        let k = lower.char_indices().rev().nth(n - 1).map_or(0, |v| v.0);
        hash(&lower[k..])
    };
    let m: Meaning = senses.get(lower.trim_end_matches('\''));
    let digit = lower.bytes().any(|b| b.is_ascii_digit());
    let letters = lower.chars().any(char::is_alphabetic);
    let upper = raw.chars().filter(|c| c.is_uppercase()).count();
    let shape = u32::from(digit)
        | u32::from(letters) << 1
        | (upper.min(2) as u32) << 2
        | u32::from(lower.contains('-')) << 4;
    Cell {
        form: if digit {
            7 + lower.len() as u32
        } else {
            hash(&lower)
        },
        suffix: [tail(2), tail(3)],
        coarse: m.coarse.into(),
        fine: m.fine.into(),
        shape,
    }
}

pub fn tag_features(c: &[Cell], tags: &[u8], i: usize, out: &mut Vec<u32>) {
    out.clear();
    let g = |k: isize| {
        usize::try_from(i as isize + k)
            .ok()
            .and_then(|k| c.get(k))
            .copied()
            .unwrap_or(Cell {
                form: 1,
                ..Cell::default()
            })
    };
    let p = |k: usize| i.checked_sub(k).map_or(99, |k| u32::from(tags[k]));
    let (a, l, r, l2, r2) = (g(0), g(-1), g(1), g(-2), g(2));
    let first = u32::from(i == 0);
    for (t, x, y, z) in [
        (1, a.form, 0, 0),
        (2, a.suffix[0], 0, 0),
        (3, a.suffix[1], 0, 0),
        (4, a.shape, first, 0),
        (5, a.coarse, 0, 0),
        (6, a.fine, 0, 0),
        (7, p(1), 0, 0),
        (8, p(1), p(2), 0),
        (9, a.form, p(1), 0),
        (10, l.form, 0, 0),
        (11, r.form, 0, 0),
        (12, l2.form, 0, 0),
        (13, r2.form, 0, 0),
        (14, a.suffix[1], p(1), 0),
        (15, r.suffix[1], 0, 0),
        (16, l.suffix[1], 0, 0),
        (17, r.coarse, a.coarse, 0),
        (18, r.fine, 0, 0),
        (19, l.fine, 0, 0),
        (20, a.fine, p(1), 0),
        (21, a.form, r.form, 0),
        (22, l.form, a.form, 0),
        (23, a.suffix[1], r.coarse, p(1)),
        (24, a.shape, p(1), first),
        (25, a.suffix[0], r.suffix[0], 0),
        (26, p(1), r.coarse, r2.coarse),
        (27, a.coarse, p(1), p(2)),
        (28, a.form, r.coarse, 0),
        (29, l.form, r.form, 0),
        (30, 0, 0, 0),
    ] {
        out.push(mix(t, x, y, z) >> (32 - TAG_BITS));
    }
}

/// Partial tree. The artificial root is the last buffer position.
pub struct State {
    pub stack: Vec<usize>,
    pub next: usize,
    pub n: usize,
    pub head: Vec<usize>,
    pub label: Vec<u8>,
    /// Outermost children on each side, latest first.
    left: Vec<[usize; 2]>,
    right: Vec<[usize; 2]>,
    count: Vec<[u32; 2]>,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Move {
    Shift,
    Left,
    Right,
}
pub fn kind(action: usize) -> Move {
    match action {
        0 => Move::Shift,
        a if a <= LABELS.len() => Move::Left,
        _ => Move::Right,
    }
}
impl State {
    pub fn new(n: usize) -> Self {
        Self {
            stack: Vec::with_capacity(n + 1),
            next: 0,
            n,
            head: vec![NONE; n + 1],
            label: vec![0; n + 1],
            left: vec![[NONE; 2]; n + 1],
            right: vec![[NONE; 2]; n + 1],
            count: vec![[0; 2]; n + 1],
        }
    }
    pub fn done(&self) -> bool {
        self.next == self.n && self.stack.is_empty()
    }
    pub fn legal(&self, m: Move) -> bool {
        match m {
            Move::Shift => self.next < self.n,
            Move::Left => !self.stack.is_empty() && (self.next < self.n || self.stack.len() == 1),
            Move::Right => self.stack.len() > 1,
        }
    }
    pub fn apply(&mut self, action: usize) {
        match kind(action) {
            Move::Shift => {
                self.stack.push(self.next);
                self.next += 1;
            }
            m => {
                let Some(d) = self.stack.pop() else { return };
                let l = (action - 1) % LABELS.len();
                let h = if m == Move::Left {
                    self.next
                } else {
                    self.stack[self.stack.len() - 1]
                };
                self.head[d] = h;
                self.label[d] = l as u8;
                let side = if m == Move::Left {
                    &mut self.left[h]
                } else {
                    &mut self.right[h]
                };
                *side = [d, side[0]];
                self.count[h][usize::from(m == Move::Right)] += 1;
            }
        }
    }
    /// Gold arcs that a move makes unreachable (Goldberg and Nivre, 2013).
    pub fn cost(&self, m: Move, gold: &[usize]) -> usize {
        let b = self.next;
        let s = self.stack.last().copied();
        let below = &self.stack[..self.stack.len().saturating_sub(1)];
        let later = |from: usize, d: usize| (from..self.n).filter(|&k| gold[k] == d).count();
        match m {
            Move::Shift => {
                usize::from(below.contains(&gold[b]))
                    + self.stack.iter().filter(|&&d| gold[d] == b).count()
            }
            Move::Left => {
                let s = s.unwrap_or(0);
                usize::from(gold[s] != b && (below.last() == Some(&gold[s]) || gold[s] > b))
                    + later(b, s)
            }
            Move::Right => {
                let s = s.unwrap_or(0);
                usize::from(gold[s] >= b) + later(b, s)
            }
        }
    }
    pub fn features(&self, c: &[Cell], tags: &[u8], out: &mut Vec<u32>) {
        out.clear();
        let nil = Cell {
            form: 2,
            ..Cell::default()
        };
        let get = |i: usize| c.get(i).copied().unwrap_or(nil);
        let tag = |i: usize| {
            if i == self.n {
                98
            } else {
                tags.get(i).map_or(99, |&t| u32::from(t))
            }
        };
        let lab = |i: usize| {
            if i == NONE {
                99
            } else {
                u32::from(self.label[i])
            }
        };
        let st = |k: usize| {
            self.stack
                .len()
                .checked_sub(k + 1)
                .map_or(NONE, |i| self.stack[i])
        };
        let bf = |k: usize| {
            if self.next + k <= self.n {
                self.next + k
            } else {
                NONE
            }
        };
        let edge = |v: &Vec<[usize; 2]>, i: usize, k: usize| if i == NONE { NONE } else { v[i][k] };
        let num = |i: usize, k: usize| {
            if i == NONE {
                9
            } else {
                self.count[i][k].min(4)
            }
        };
        let (s0, s1, s2, b0, b1, b2) = (st(0), st(1), st(2), bf(0), bf(1), bf(2));
        let [w0, w1, w2, v0, v1, _] = [s0, s1, s2, b0, b1, b2].map(get);
        let [p0, p1, p2, q0, q1, q2] = [s0, s1, s2, b0, b1, b2].map(tag);
        let (l0, r0) = (edge(&self.left, s0, 0), edge(&self.right, s0, 0));
        let (l1, r1) = (edge(&self.left, s1, 0), edge(&self.right, s1, 0));
        let (m0, m1) = (edge(&self.left, b0, 0), edge(&self.left, b0, 1));
        let (l02, r02, r12) = (
            edge(&self.left, s0, 1),
            edge(&self.right, s0, 1),
            edge(&self.right, s1, 1),
        );
        let far = if s0 == NONE || b0 == NONE {
            0
        } else {
            (b0 - s0).min(8) as u32
        };
        let gap = if s0 == NONE || s1 == NONE {
            0
        } else {
            (s0 - s1).min(8) as u32
        };
        let pair = |a: u32, b: u32| a.wrapping_mul(131).wrapping_add(b);
        let l2 = edge(&self.left, s2, 0);
        // Finite verbs still to come and heads still waiting on the stack:
        // a greedy parser cannot otherwise see that a main clause is missing.
        let later = tags[self.next.min(self.n)..]
            .iter()
            .skip(1)
            .filter(|&&t| matches!(TAGS[t as usize], "VERB.Fin" | "AUX.Fin"))
            .count();
        let open = pair(later.min(2) as u32, self.stack.len().min(4) as u32);
        for (t, x, y, z) in [
            (1, w0.form, p0, 0),
            (2, w0.form, 0, 0),
            (3, p0, 0, 0),
            (4, w1.form, p1, 0),
            (5, w1.form, 0, 0),
            (6, p1, 0, 0),
            (7, v0.form, q0, 0),
            (8, v0.form, 0, 0),
            (9, q0, 0, 0),
            (10, v1.form, q1, 0),
            (11, q1, q2, 0),
            (12, p2, w2.form, 0),
            (13, w0.form, v0.form, 0),
            (14, w0.form, q0, p0),
            (15, p0, v0.form, q0),
            (16, p0, q0, far),
            (17, w1.form, w0.form, 0),
            (18, w1.form, p0, p1),
            (19, p1, w0.form, p0),
            (20, p1, p0, gap),
            (21, p0, q0, q1),
            (22, pair(p0, q0), q1, q2),
            (23, p1, p0, q0),
            (24, pair(p2, p1), p0, q0),
            (25, p0, tag(l0), q0),
            (26, p0, tag(r0), q0),
            (27, p1, tag(r1), p0),
            (28, p1, tag(l1), p0),
            (29, p0, q0, tag(m0)),
            (30, p1, p0, tag(l0)),
            (31, p1, p0, tag(r0)),
            (32, w0.form, num(s0, 1), 1),
            (33, w0.form, num(s0, 0), 2),
            (34, p0, num(s0, 1), num(s0, 0)),
            (35, v0.form, num(b0, 0), 3),
            (36, q0, num(b0, 0), 0),
            (37, w0.form, lab(r0), 0),
            (38, w0.form, lab(l0), 0),
            (39, w1.form, lab(r1), p0),
            (40, v0.form, lab(m0), 0),
            (41, p0, lab(r0), lab(r02)),
            (42, p0, lab(l0), lab(l02)),
            (43, p1, lab(r1), lab(r12)),
            (44, q0, lab(m0), lab(m1)),
            (45, w0.fine, v0.fine, 0),
            (46, w1.fine, w0.fine, 0),
            (47, w0.coarse, v0.coarse, pair(p0, q0)),
            (48, w1.coarse, w0.coarse, pair(p1, p0)),
            (49, w0.fine, q0, 0),
            (50, p0, v0.fine, 0),
            (51, w1.fine, p0, 1),
            (52, p1, w0.fine, 2),
            (53, w1.form, v0.form, p0),
            (54, pair(p1, lab(r1)), p0, q0),
            (55, pair(p0, lab(r0)), q0, lab(m0)),
            (56, w0.form, v1.form, q0),
            (57, get(m0).form, v0.form, p0),
            (58, get(l0).form, p0, q0),
            (59, get(r0).form, p0, q0),
            (60, get(r1).form, w0.form, p1),
            (61, w0.fine, v0.fine, p1),
            (62, p0, q0, pair(num(s0, 1), num(b0, 0))),
            (63, w1.form, num(s1, 1), p0),
            (64, 0, 0, 0),
            (65, pair(p2, p1), pair(tag(l1), p0), q0),
            (66, pair(p1, tag(l1)), pair(p0, q0), open),
            (67, pair(p1, p0), q0, open),
            (68, pair(p0, tag(l0)), q0, open),
            (69, pair(p2, tag(l2)), pair(p1, tag(l1)), pair(p0, q0)),
            (70, open, q0, pair(num(s0, 0), num(s1, 0))),
            (71, w1.form, tag(l1), pair(p0, q0)),
            (72, pair(p1, lab(r1)), pair(tag(l1), p0), pair(q0, open)),
        ] {
            out.push(mix(t, x, y, z) >> (32 - ARC_BITS));
        }
    }
}

/// Integer votes of one language.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Votes {
    pub tag: Vec<i8>,
    pub arc: Vec<i8>,
}
impl Votes {
    fn valid(&self) -> bool {
        self.tag.len() == TAG_ROW << TAG_BITS && self.arc.len() == ARC_ROW << ARC_BITS
    }
    fn sum<const N: usize>(table: &[i8], features: &[u32]) -> [i32; N] {
        let mut out = [0i32; N];
        for f in features {
            let at = *f as usize * N;
            for (o, v) in out.iter_mut().zip(&table[at..at + N]) {
                *o += i32::from(*v);
            }
        }
        out
    }
    pub fn tags(&self, c: &[Cell]) -> Vec<u8> {
        let mut out = Vec::with_capacity(c.len());
        let mut f = Vec::new();
        for i in 0..c.len() {
            tag_features(c, &out, i, &mut f);
            let s: [i32; TAG_ROW] = Self::sum(&self.tag, &f);
            out.push(
                (0..TAGS.len())
                    .max_by_key(|&k| (s[k], TAGS.len() - k))
                    .unwrap_or(0) as u8,
            );
        }
        out
    }
    pub fn tree(&self, c: &[Cell], tags: &[u8]) -> State {
        let mut s = State::new(c.len());
        let mut f = Vec::new();
        while !s.done() {
            s.features(c, tags, &mut f);
            let v: [i32; ARC_ROW] = Self::sum(&self.arc, &f);
            let best = (0..ARC_ROW)
                .filter(|&a| s.legal(kind(a)))
                .max_by_key(|&a| (v[a], ARC_ROW - a));
            s.apply(best.unwrap_or(0));
        }
        s
    }
}
/// Dictionary form of the inflected forms a suffix rule cannot reduce.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Forms(Vec<(u32, String)>);
impl Forms {
    /// Rows are word, category initial (`V`, `N` or `A`) and dictionary form.
    pub fn new<'a>(rows: impl Iterator<Item = (&'a str, &'a str, &'a str)>) -> Self {
        let mut v: Vec<(u32, String)> = rows
            .map(|(w, c, l)| (Self::key(w, c), l.to_owned()))
            .collect();
        v.sort_unstable();
        v.dedup_by_key(|v| v.0);
        Self(v)
    }
    fn key(word: &str, class: &str) -> u32 {
        hash(word).wrapping_mul(31).wrapping_add(hash(class))
    }
    pub fn get(&self, word: &str, tag: &str) -> Option<&str> {
        let class = match tag {
            "NOUN" | "PROPN" => "N",
            "ADJ" => "A",
            t if t.starts_with("VERB") || t.starts_with("AUX") => "V",
            _ => return None,
        };
        let i = self
            .0
            .binary_search_by_key(&Self::key(word, class), |v| v.0)
            .ok()?;
        Some(&self.0[i].1)
    }
    fn encode(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&(self.0.len() as u32).to_le_bytes());
        for (k, w) in &self.0 {
            out.extend_from_slice(&k.to_le_bytes());
            out.push(w.len() as u8);
            out.extend_from_slice(w.as_bytes());
        }
    }
    fn decode(b: &mut &[u8]) -> Option<Self> {
        let mut take = |n: usize| {
            let (a, rest) = b.split_at_checked(n)?;
            *b = rest;
            Some(a)
        };
        let n = u32::from_le_bytes(take(4)?.try_into().ok()?);
        let mut v: Vec<(u32, String)> = Vec::new();
        for _ in 0..n {
            let k = u32::from_le_bytes(take(4)?.try_into().ok()?);
            let size = take(1)?[0].into();
            let w = String::from_utf8(take(size)?.to_vec()).ok()?;
            if v.last().is_some_and(|p| p.0 >= k) {
                return None;
            }
            v.push((k, w));
        }
        Some(Self(v))
    }
}
/// The two languages, in the order English, French.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Syntax {
    votes: [Votes; 2],
    forms: [Forms; 2],
}
impl Syntax {
    pub fn new(votes: [Votes; 2], forms: [Forms; 2]) -> Option<Self> {
        votes
            .iter()
            .all(Votes::valid)
            .then_some(Self { votes, forms })
    }
    /// Dictionary form of a word in its category, or the word itself.
    pub fn base<'a>(&'a self, word: &'a str, tag: &str, french: bool) -> &'a str {
        self.forms[usize::from(french)]
            .get(word, tag)
            .unwrap_or(word)
    }
    pub fn is_empty(&self) -> bool {
        self.votes[0].tag.is_empty()
    }
    pub fn encode(&self) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        for t in self.votes.iter().flat_map(|v| [&v.tag, &v.arc]) {
            out.extend(t.iter().map(|v| *v as u8));
        }
        self.forms.iter().for_each(|f| f.encode(&mut out));
        out
    }
    pub fn decode(b: &[u8]) -> Option<Self> {
        let mut b = b.strip_prefix(MAGIC)?;
        let mut take = |n: usize| {
            let (a, rest) = b.split_at_checked(n)?;
            b = rest;
            Some(a.iter().map(|v| *v as i8).collect::<Vec<i8>>())
        };
        let mut one = || {
            Some(Votes {
                tag: take(TAG_ROW << TAG_BITS)?,
                arc: take(ARC_ROW << ARC_BITS)?,
            })
        };
        let votes = [one()?, one()?];
        let forms = [Forms::decode(&mut b)?, Forms::decode(&mut b)?];
        b.is_empty().then_some(Self { votes, forms })
    }
    /// Treebank sentences end with a mark. A bare statement gets one while it
    /// is read, and loses it again.
    pub fn parse(&self, s: &str, french: bool, senses: &Signatures) -> Vec<Node> {
        let w = words(s, french);
        if self.is_empty() || w.is_empty() {
            return Vec::new();
        }
        let votes = &self.votes[usize::from(french)];
        let mut c: Vec<Cell> = w.iter().map(|w| cell(&s[w.lo..w.hi], senses)).collect();
        if w.last()
            .is_some_and(|w| w.lower.chars().all(char::is_alphanumeric))
        {
            c.push(cell(".", senses));
        }
        let tags = votes.tags(&c);
        let t = votes.tree(&c, &tags);
        let n = w.len();
        let root = (0..n).find(|&i| t.head[i] == c.len()).unwrap_or(0);
        w.into_iter()
            .enumerate()
            .map(|(i, word)| {
                let head = if t.head[i] < n {
                    t.head[i]
                } else if t.head[i] == c.len() {
                    i
                } else {
                    root
                };
                Node {
                    word,
                    tag: tags[i],
                    head,
                    label: t.label[i],
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn cut(s: &str, french: bool) -> Vec<String> {
        words(s, french).into_iter().map(|w| w.lower).collect()
    }
    #[test]
    fn contractions_and_elisions() {
        assert_eq!(
            cut("He didn't see John's U.S. car.", false),
            ["he", "did", "n't", "see", "john", "'s", "u.s", ".", "car", "."]
        );
        assert_eq!(
            cut("L’opérateur n'a-t-il pas vu Saint-Denis, 3,5 fois ?", true),
            [
                "l'",
                "opérateur",
                "n'",
                "a",
                "-",
                "t",
                "-",
                "il",
                "pas",
                "vu",
                "saint-denis",
                ",",
                "3,5",
                "fois",
                "?"
            ]
        );
    }
    #[test]
    fn a_zero_cost_move_always_exists_and_rebuilds_a_projective_tree() {
        // The pump powers the press . -> heads 1 2 5 4 2 2, root at 6
        let gold = [1, 2, 6, 4, 2, 2, 6];
        let mut s = State::new(6);
        while !s.done() {
            let a = [0, 1, 1 + LABELS.len()]
                .into_iter()
                .find(|&a| s.legal(kind(a)) && s.cost(kind(a), &gold) == 0);
            s.apply(a.expect("zero cost"));
        }
        assert_eq!(s.head[..6], gold[..6]);
    }
}

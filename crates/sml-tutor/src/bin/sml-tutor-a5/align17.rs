//! Shared by the offline fitter and the optional decoder. No session state.
use super::span::{self, hash, norm, Query, Specificity};

pub const WIDTH: usize = 2048;
pub const CLASSES: usize = 8;
pub const PASS: usize = 30;
pub const READ: usize = PASS + 10;
pub const SUM: usize = 1;
pub const DIFF: usize = 2;
pub const LESS: usize = 3;
pub const MORE: usize = 4;
pub const BEFORE: usize = 5;
pub const AFTER: usize = 6;
pub const GAP: usize = 7;

pub struct Aligner {
    pub op: Vec<[f32; CLASSES]>,
    pub pass: [f32; PASS],
    pub read: [f32; READ],
    pub cutoff: f32,
}
pub const BYTES: usize = 8 + 4 * (WIDTH * CLASSES + PASS + READ + 1);
pub const MAGIC: &[u8] = b"SML17R01";

pub fn cues(q: &str) -> Vec<usize> {
    let mut keys = vec![0];
    let mut prev = hash("^");
    for w in norm(q).split_whitespace().take(48) {
        let v = hash(w);
        for k in [v, v ^ prev.rotate_left(13)] {
            keys.push(1 + k as usize % (WIDTH - 1));
        }
        prev = v;
    }
    keys
}
impl Aligner {
    pub fn logits(&self, x: &[usize]) -> [f32; CLASSES] {
        let mut a = [0.; CLASSES];
        for &i in x {
            for (p, w) in a.iter_mut().zip(self.op[i]) {
                *p += w;
            }
        }
        a
    }
    pub fn operation(&self, q: &str) -> Option<usize> {
        let a = self.logits(&cues(q));
        let best = (1..CLASSES).max_by(|&i, &j| a[i].total_cmp(&a[j]))?;
        (0..CLASSES)
            .all(|j| j == best || a[best] - a[j] > 1.0)
            .then_some(best)
    }
    pub fn decode(b: &[u8]) -> Option<Self> {
        if b.len() != BYTES || !b.starts_with(MAGIC) {
            return None;
        }
        let mut v = b[8..]
            .chunks_exact(4)
            .map(|p| f32::from_le_bytes(p.try_into().unwrap()));
        if !v.clone().all(f32::is_finite) {
            return None;
        }
        Some(Self {
            op: (0..WIDTH)
                .map(|_| std::array::from_fn(|_| v.next().unwrap()))
                .collect(),
            pass: std::array::from_fn(|_| v.next().unwrap()),
            read: std::array::from_fn(|_| v.next().unwrap()),
            cutoff: v.next()?,
        })
    }
}
pub fn dot<const N: usize>(w: &[f32; N], x: &[f32; N]) -> f32 {
    w.iter().zip(x).map(|(a, b)| a * b).sum()
}
fn flag(b: bool) -> f32 {
    u8::from(b) as f32
}

pub fn passage(q: &Query, s: &str, idf: &Specificity) -> [f32; PASS] {
    let mut out = [0.; PASS];
    let (weight, ratio) = idf.alignment(q, s);
    let len = s.split_whitespace().count().min(64) as f32;
    let (m, k) = q.overlap(s);
    out[..span::SUPPORT].copy_from_slice(&span::evidence(q, s));
    out[span::SUPPORT..].copy_from_slice(&[
        weight.min(40.) / 12.,
        ratio,
        ratio * ratio,
        flag(q.final_topic(s)),
        flag(m == k && m >= 2),
        len / 32.,
        m as f32 / (len + 1.),
        flag(s.contains([':', ';'])),
        flag(s.chars().any(|c| c.is_ascii_digit())),
        flag(
            s.split_whitespace()
                .skip(1)
                .any(|s| s.starts_with(char::is_uppercase)),
        ),
    ]);
    out
}
pub fn extraction(
    q: &Query,
    s: &str,
    answer: &str,
    prob: f32,
    base: f32,
    pass: &[f32; PASS],
) -> [f32; READ] {
    let mut v = [0.; READ];
    let ans = norm(answer);
    v[..PASS].copy_from_slice(pass);
    v[PASS..].copy_from_slice(&[
        prob,
        prob.max(1e-6).ln() / 6.,
        base.clamp(-12., 12.) / 8.,
        prob * pass[21],
        q.overlap(answer).0.min(3) as f32,
        flag(answer.starts_with(char::is_uppercase)),
        flag(answer.chars().any(|c| c.is_ascii_digit())),
        flag(answer.contains([',', ';', ':'])),
        ans.split_whitespace().count() as f32 / 6.,
        flag(s.matches(answer).count() == 1),
    ]);
    v
}

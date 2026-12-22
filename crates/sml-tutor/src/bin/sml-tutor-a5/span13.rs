// Joint conditional distribution over contiguous answer spans. Boundaries are
// UTF-8 byte offsets into the source. Training code lives under scripts/a13.
use std::collections::BTreeSet;

pub const DIM: usize = 1 << 19;
pub const MAX: usize = 12;
pub const SUPPORT: usize = 20;
pub type Features = [f32; SUPPORT];
pub struct Weights {
    pub span: Vec<f32>,
    pub verify: Features,
    pub cutoff: f32,
}
pub fn norm(s: &str) -> String {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}
pub fn hash(s: &str) -> u32 {
    s.bytes()
        .fold(2166136261, |a, b| (a ^ u32::from(b)).wrapping_mul(16777619))
}
fn feature(tag: u32, key: u32) -> usize {
    let h = tag.wrapping_mul(0x9e3779b9) ^ key.wrapping_mul(0x85ebca6b);
    ((h ^ (h >> 16)) as usize) & (DIM - 1)
}
fn stop(w: &str) -> bool {
    matches!(
        w,
        "a" | "an"
            | "the"
            | "for"
            | "of"
            | "by"
            | "then"
            | "in"
            | "on"
            | "with"
            | "to"
            | "did"
            | "do"
            | "is"
            | "are"
            | "were"
            | "was"
            | "has"
            | "have"
            | "had"
            | "at"
            | "from"
            | "and"
            | "or"
            | "be"
            | "been"
            | "what"
            | "who"
            | "which"
            | "when"
            | "where"
            | "how"
            | "much"
            | "many"
            | "this"
            | "that"
            | "it"
            | "their"
            | "his"
            | "her"
            | "my"
            | "i"
            | "me"
            | "myself"
            | "can"
            | "s"
            | "does"
            | "there"
            | "you"
            | "your"
            | "as"
            | "about"
            | "its"
            | "il"
            | "elle"
            | "de"
            | "des"
            | "la"
            | "un"
            | "une"
            | "le"
            | "les"
            | "au"
            | "aux"
            | "son"
            | "mon"
            | "ma"
            | "mes"
            | "du"
            | "l"
            | "ce"
            | "ces"
            | "que"
            | "en"
            | "quel"
            | "quels"
            | "quelles"
            | "quelle"
            | "par"
            | "sur"
            | "dans"
            | "pour"
            | "pas"
            | "où"
            | "qui"
            | "qu"
            | "quand"
            | "est"
            | "sont"
            | "à"
            | "et"
            | "était"
            | "ont"
            | "t"
            | "d"
            | "sous"
            | "ils"
            | "ou"
            | "se"
            | "y"
            | "avec"
            | "été"
            | "j"
            | "je"
            | "comment"
            | "combien"
            | "ai"
            | "plus"
            | "nous"
            | "sa"
            | "ses"
            | "ne"
    )
}
pub fn stem(w: &str) -> &str {
    if w.len() < 5 {
        return w;
    }
    for suffix in ["ées", "ée", "es", "ed", "er", "s", "e", "é"] {
        if let Some(t) = w.strip_suffix(suffix).filter(|s| s.len() >= 4) {
            return t;
        }
    }
    w
}
pub struct Query {
    keys: BTreeSet<String>,
    all: Vec<String>,
    kind: u32,
    first: u32,
    head: u32,
}
impl Query {
    pub fn final_topic(&self, s: &str) -> bool {
        let sentence = norm(s);
        self.all
            .iter()
            .rev()
            .map(|w| stem(w))
            .find(|w| self.keys.contains(*w))
            .is_some_and(|last| sentence.split_whitespace().map(stem).any(|x| x == last))
    }

    pub fn new(q: &str) -> Self {
        let all: Vec<_> = norm(q)
            .split_whitespace()
            .take(100)
            .map(str::to_owned)
            .collect();
        let has = |ws: &[&str]| all.iter().any(|w| ws.contains(&w.as_str()));
        let first = all.first().map_or("", String::as_str);
        let kind = if has(&[
            "when", "quand", "date", "année", "year", "siècle", "century",
        ]) {
            1
        } else if has(&[
            "many",
            "much",
            "combien",
            "nombre",
            "number",
            "long",
            "pourcentage",
        ]) {
            2
        } else if matches!(first, "who" | "qui" | "whose" | "whom")
            || has(&["nom", "name", "personne"])
        {
            3
        } else if has(&["où", "where", "pays", "ville", "city", "country", "lieu"]) {
            4
        } else if has(&["why", "pourquoi", "cause"]) {
            5
        } else {
            0
        };
        let keys = all
            .iter()
            .filter(|w| !stop(w))
            .map(|w| stem(w).to_owned())
            .collect();
        let head = all.iter().find(|w| !stop(w)).map_or(0, |w| hash(w));
        Self {
            keys,
            kind,
            head,
            first: hash(first),
            all,
        }
    }
    pub fn overlap(&self, s: &str) -> (usize, usize) {
        let mut matched = BTreeSet::new();
        let n = norm(s);
        for w in n.split_whitespace() {
            let a = stem(w);
            if self.keys.contains(a) {
                matched.insert(a);
            }
        }
        (matched.len(), self.keys.len())
    }
}
pub struct Token {
    pub lo: usize,
    pub hi: usize,
    key: u32,
    shape: u32,
    flag: u32,
}
fn lex(s: &str, q: &Query) -> Vec<Token> {
    let mut start = None;
    let mut seq = vec![];
    for (i, c) in s.char_indices().chain(std::iter::once((s.len(), ' '))) {
        if c.is_alphanumeric() {
            start.get_or_insert(i);
            continue;
        }
        if let Some(lo) = start.take() {
            let w = &s[lo..i];
            let lower = w.to_lowercase();
            let first = w.chars().next().unwrap();
            let shape = if first.is_numeric() {
                3
            } else if first.is_uppercase() {
                2
            } else if stop(&lower) {
                1
            } else {
                0
            };
            let flag = if q.keys.contains(stem(&lower)) {
                2
            } else {
                u32::from(q.all.contains(&lower))
            };
            seq.push(Token {
                lo,
                hi: i,
                key: hash(&lower),
                shape,
                flag,
            });
        }
    }
    seq
}
const N: usize = 32;
pub struct Sample {
    pub seq: Vec<Token>,
    pub bounds: Vec<[usize; N]>,
    kind: u32,
    hit: Vec<u32>,
    caps: Vec<u32>,
    nums: Vec<u32>,
}
impl Sample {
    pub fn new(q: &Query, s: &str) -> Self {
        let seq = lex(s, q);
        let mut hit = vec![0];
        let mut caps = vec![0];
        let mut nums = vec![0];
        for (i, t) in seq.iter().enumerate() {
            hit.push(hit[i] + u32::from(t.flag == 2));
            caps.push(caps[i] + u32::from(t.shape == 2));
            nums.push(nums[i] + u32::from(t.shape == 3));
        }
        let mut bounds = Vec::with_capacity(seq.len());
        for (i, t) in seq.iter().enumerate() {
            let near = |j: usize| seq.get(j).map_or((0, 4, 3), |a| (a.key, a.shape, a.flag));
            let (l, ls, lf) = near(i.wrapping_sub(1));
            let (r, rs, rf) = near(i + 1);
            let shape = ls * 25 + t.shape * 5 + rs;
            let before = (hit[i] - hit[i.saturating_sub(6)]).min(4);
            let after = (hit[(i + 7).min(seq.len())] - hit[i + 1]).min(4);
            let punct = |p: usize| s.as_bytes().get(p).map_or(0, |x| u32::from(*x));
            let feats = [
                t.key,
                l,
                r,
                q.kind * 8 + t.shape,
                shape,
                shape + q.kind * 128,
                t.flag,
                lf,
                rf,
                before * 5 + after,
                q.first ^ l,
                q.first ^ r,
                q.first ^ t.key,
                q.kind ^ l.rotate_left(11),
                q.kind ^ r.rotate_left(11),
                punct(t.lo.wrapping_sub(1)),
                punct(t.hi),
                i.min(4) as u32,
                (seq.len() - i).min(4) as u32,
                (t.hi - t.lo).min(12) as u32,
                t.flag * 128 + shape,
                lf * 16 + t.flag * 4 + rf,
                q.head ^ t.shape,
                q.head ^ l.rotate_left(17),
                q.head ^ r.rotate_left(13),
                q.kind * 32 + before * 5 + after,
                ls * 16 + lf * 4 + t.shape,
                rs * 16 + rf * 4 + t.shape,
                q.first ^ shape,
                near(i.wrapping_sub(2)).0,
                near(i + 2).0,
                q.kind ^ t.key.rotate_left(9),
            ];
            bounds.push(std::array::from_fn(|j| feature(j as u32, feats[j])));
        }
        Self {
            seq,
            bounds,
            kind: q.kind,
            hit,
            caps,
            nums,
        }
    }
    pub fn joint(&self, i: usize, j: usize) -> [usize; 9] {
        let len = (j - i) as u32;
        let a = &self.seq[i];
        let b = &self.seq[j];
        let shape = a.shape * 4 + b.shape;
        let caps = self.caps[j + 1] - self.caps[i];
        let nums = self.nums[j + 1] - self.nums[i];
        let m = (self.hit[j + 1] - self.hit[i]).min(3);
        let flags = u32::from(caps > 0)
            + 2 * u32::from(nums > 0)
            + 4 * u32::from(caps > len)
            + 8 * u32::from(nums > len);
        let f = [
            len,
            len + self.kind * 16,
            shape + 16 * len,
            m,
            flags + 16 * self.kind,
            shape * 8 + self.kind,
            m * 16 + len,
            16 * a.flag + 4 * b.flag + self.kind * 64 + len.min(3),
            flags + 16 * len,
        ];
        std::array::from_fn(|k| feature(64 + k as u32, f[k]))
    }
    pub fn distribution(&self, w: &[f32]) -> Vec<(usize, usize, f32)> {
        let bounds = self
            .bounds
            .iter()
            .map(|b| {
                let mut a = 0.;
                let mut z = 0.;
                for &k in b {
                    a += w[k];
                    z += w[k + DIM]
                }
                (a, z)
            })
            .collect::<Vec<_>>();
        let mut out = Vec::with_capacity(bounds.len() * MAX);
        let mut best = f32::NEG_INFINITY;
        for (i, &(l, _)) in bounds.iter().enumerate() {
            for (j, &(_, r)) in bounds.iter().enumerate().skip(i).take(MAX) {
                let mut score = l + r;
                for k in self.joint(i, j) {
                    score += w[k + 2 * DIM]
                }
                best = best.max(score);
                out.push((i, j, score))
            }
        }
        let mut z = 0.;
        for (_, _, s) in &mut out {
            *s = (*s - best).exp();
            z += *s
        }
        for (_, _, s) in &mut out {
            *s /= z
        }
        out
    }
    pub fn prediction(&self, w: &[f32]) -> Option<(usize, usize, f32)> {
        let (a, b, p) = self
            .distribution(w)
            .into_iter()
            .max_by(|a, b| a.2.total_cmp(&b.2))?;
        Some((self.seq[a].lo, self.seq[b].hi, p))
    }
}
pub fn evidence(q: &Query, s: &str) -> Features {
    let n = norm(s);
    let a = n.split_whitespace().collect::<Vec<_>>();
    let (m, k) = q.overlap(s);
    let frac = m as f32 / k.max(1) as f32;
    let contains = |w: &str| a.iter().any(|v| stem(v) == stem(w));
    let digit = |w: &str| w.chars().any(|c| c.is_ascii_digit());
    let strong = q
        .keys
        .iter()
        .filter(|w| w.len() >= 5 && contains(w))
        .count();
    let pairs = q
        .all
        .windows(2)
        .filter(|g| {
            (!stop(&g[0]) || !stop(&g[1])) && a.windows(2).any(|p| p[0] == g[0] && p[1] == g[1])
        })
        .count();
    let missing_digit = q.all.iter().any(|w| digit(w) && !contains(w));
    let places = a
        .iter()
        .enumerate()
        .filter(|(_, w)| q.keys.contains(stem(w)))
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    let max_local = places
        .iter()
        .map(|i| places.iter().filter(|j| i.abs_diff(**j) <= 5).count())
        .max()
        .unwrap_or(0);
    let flag = |b: bool| u8::from(b) as f32;
    [
        1.,
        frac,
        frac * frac,
        flag(m == k),
        flag(m == 0),
        flag(m == 1),
        flag(k == 1),
        m.min(7) as f32 / 4.,
        (k - m).min(6) as f32 / 4.,
        strong.min(6) as f32 / 3.,
        pairs.min(6) as f32 / 3.,
        flag(missing_digit),
        max_local.min(6) as f32 / 4.,
        flag(q.kind == 1 && a.iter().any(|w| digit(w) && w.len() == 4)),
        flag(q.kind == 2 && a.iter().any(|w| digit(w))),
        flag(a.len() < 5),
        flag(a.len() > 35),
        flag(m >= 2),
        flag(m >= 3),
        flag(q.keys.iter().any(|w| w.len() >= 8 && contains(w))),
    ]
}
pub fn logit(w: &Features, x: &Features) -> f32 {
    w.iter().zip(x).map(|(a, b)| a * b).sum()
}

pub const VOCAB: usize = 1 << 18;
pub struct Specificity {
    pub idf: Vec<f32>,
    pub cutoff: f32,
}
impl Specificity {
    pub fn alignment(&self, q: &Query, s: &str) -> (f32, f32) {
        let n = norm(s);
        let known = n.split_whitespace().map(stem).collect::<BTreeSet<_>>();
        let (mut found, mut total) = (0., 0.);
        for w in &q.keys {
            let weight = self.idf[hash(w) as usize % VOCAB];
            total += weight;
            if known.contains(w.as_str()) {
                found += weight
            }
        }
        (found, found / total.max(0.01))
    }
}

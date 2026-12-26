//! Learned span extraction. The question, the statements and the candidate
//! span are described by boolean features. Each feature owns one signed vote
//! in an integer table fitted on public question corpora, never on a memory
//! benchmark. Inference adds integers: no matrix and no floating point state.
use super::{
    kinds::Kinds,
    memory::{Memory, Statement},
    reason::Answer,
    signature::{key, Meaning, Signatures},
    text::{self, Token},
};
use std::{io, path::Path};

/// Longest span in tokens.
pub const SPAN: usize = 12;
const MAGIC: &[u8; 8] = b"SML25R02";

/// Question form. The value is a feature, not a routing decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Other,
    Who,
    What,
    When,
    Where,
    Why,
    How,
    Many,
    Much,
    Long,
    Old,
    Often,
}
#[derive(Clone, Copy, Default)]
pub struct Cell {
    word: u32,
    lemma: u32,
    sense: u32,
    shape: u8,
    /// Separator class before the token.
    before: u8,
    stop: bool,
}
pub struct Sentence {
    cells: Vec<Cell>,
}
pub struct Question {
    kind: Kind,
    /// Requested type: the noun after `what`, `which`, `quel`.
    focus: Cell,
    focus_sense: Meaning,
    /// Content words with their weight.
    content: Vec<(Cell, Meaning, f32)>,
    /// First content word after the focus, usually the main verb.
    verb: Cell,
    mass: f32,
}
fn separator(s: &str) -> u8 {
    let s = s.trim();
    match s.chars().next() {
        None => 0,
        Some(',') => 1,
        Some('\'' | '’') => 2,
        Some('"' | '“' | '«') => 3,
        Some('(') => 4,
        Some(')') => 5,
        Some('-' | '–') => 6,
        Some('$' | '€' | '£') => 7,
        Some(':' | ';') => 8,
        _ => 9,
    }
}
fn shape(t: &Token, raw: &str) -> u8 {
    let digits = raw.bytes().filter(u8::is_ascii_digit).count();
    if digits > 0 {
        return match (digits == raw.len(), raw.len()) {
            (true, 4) => 1,
            (true, _) => 2,
            _ => 3,
        };
    }
    let n = raw.chars().count();
    match (t.capital, n) {
        (true, 1) => 4,
        (true, _) if raw.chars().all(char::is_uppercase) => 5,
        (true, _) => 6,
        (false, 1..=2) => 7,
        (false, 3..=4) => 8,
        _ => 9,
    }
}
fn cells(tokens: &[Token], s: &str, senses: &Signatures) -> Vec<Cell> {
    let mut end = 0;
    tokens
        .iter()
        .map(|t| {
            let before = separator(&s[end..t.lo]);
            end = t.hi;
            Cell {
                word: key(&t.lower) as u32,
                lemma: key(super::lexicon::concept(&t.lemma)) as u32,
                sense: senses.index(&t.lower),
                shape: shape(t, &s[t.lo..t.hi]),
                before,
                stop: text::stop(&t.lower),
            }
        })
        .collect()
}
impl Sentence {
    pub fn new(tokens: &[Token], s: &str, senses: &Signatures) -> Self {
        Self {
            cells: cells(tokens, s, senses),
        }
    }
    pub fn len(&self) -> usize {
        self.cells.len()
    }
    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }
}
impl Question {
    pub fn new(q: &str, senses: &Signatures) -> Self {
        let t = text::tokenize(q);
        let c = cells(&t, q, senses);
        let w = |i: usize| t.get(i).map_or("", |v| v.lower.as_str());
        let mut kind = Kind::Other;
        let mut at = t.len();
        for i in 0..t.len() {
            kind = match (w(i), w(i + 1)) {
                ("who" | "whom" | "whose" | "qui", _) => Kind::Who,
                (
                    "what" | "which" | "quel" | "quelle" | "quels" | "quelles" | "que" | "quoi"
                    | "qu",
                    _,
                ) => Kind::What,
                ("when" | "quand", _) => Kind::When,
                ("where" | "où", _) => Kind::Where,
                ("why" | "pourquoi", _) => Kind::Why,
                ("how", "many") | ("combien", "de" | "d") => Kind::Many,
                ("how", "much") | ("combien", _) => Kind::Much,
                ("how", "long") => Kind::Long,
                ("how", "old" | "far" | "tall" | "big" | "large") => Kind::Old,
                ("how", "often") => Kind::Often,
                ("how" | "comment", _) => Kind::How,
                _ => continue,
            };
            at = i;
            break;
        }
        let two = matches!(kind, Kind::Many | Kind::Long | Kind::Old | Kind::Often);
        let mut f = at + 1 + usize::from(two);
        let mut focus = Cell::default();
        if matches!(kind, Kind::What | Kind::Many | Kind::Other | Kind::Much) {
            // `what is the name of the X`, `what kind of X`: skip the frame.
            let mut last = None;
            while f < t.len() {
                let frame = matches!(
                    w(f),
                    "name" | "type" | "kind" | "sort" | "nom" | "genre" | "sorte" | "title"
                );
                if !c[f].stop && !frame {
                    // A compound noun ends with its head in English.
                    last = Some(f);
                    let next = c.get(f + 1);
                    let glued = next.is_some_and(|n| !n.stop && n.before == 0);
                    if !glued || last.is_some_and(|l| l + 2 < f) {
                        break;
                    }
                    if !matches!(
                        w(at + 1),
                        "is" | "was" | "are" | "were" | "did" | "do" | "does"
                    ) {
                        f += 1;
                        continue;
                    }
                    break;
                }
                f += 1;
            }
            if let Some(l) = last {
                focus = c[l];
            }
        }
        let verb = c
            .iter()
            .enumerate()
            .skip(f + 1)
            .find(|(_, v)| !v.stop)
            .map_or_else(Cell::default, |(_, v)| *v);
        let content: Vec<_> = c
            .iter()
            .filter(|v| !v.stop)
            .map(|v| {
                let m = senses.at(v.sense);
                let weight = if m.coarse == 0 {
                    12.
                } else {
                    f32::from(m.rarity)
                };
                (*v, m, weight)
            })
            .collect();
        let mass = content.iter().map(|v| v.2).sum::<f32>().max(1.);
        Self {
            kind,
            focus,
            focus_sense: senses.at(focus.sense),
            content,
            verb,
            mass,
        }
    }
    /// Weighted part of the question present in the sentence, in [0, 1].
    /// Each word contributes its best exact or learned correspondence.
    pub fn cover(&self, s: &Sentence, senses: &Signatures) -> f32 {
        let mut sum = 0.;
        for (c, m, w) in &self.content {
            let mut best = 0f32;
            for x in s.cells.iter().filter(|x| !x.stop) {
                if x.lemma == c.lemma {
                    best = 1.;
                    break;
                }
                let y = m.similarity(&senses.at(x.sense));
                best = best.max((y - 0.5).max(0.) * 1.2);
            }
            sum += w * best;
        }
        sum / self.mass
    }
}

/// Content word of a question, its interrogative left out.
fn asked(t: &Token) -> bool {
    let form = matches!(
        t.lower.as_str(),
        "who"
            | "whom"
            | "whose"
            | "what"
            | "which"
            | "when"
            | "where"
            | "why"
            | "how"
            | "qui"
            | "quel"
            | "quelle"
            | "quels"
            | "quelles"
            | "que"
            | "quoi"
            | "quand"
            | "où"
            | "comment"
            | "combien"
            | "pourquoi"
    );
    !form && !text::stop(&t.lower)
}

/// The words of the question are no answer to it.
fn echo(said: &[Token], question: &[Token]) -> bool {
    let mut said = said.iter().filter(|t| !text::stop(&t.lower));
    let known = |t: &Token| question.iter().any(|w| w.lemma == t.lemma);
    said.next().is_some_and(known) && said.all(known)
}
/// Shares of the votes that an answer keeps when the question is asked again
/// without each of its words in turn. An answer that hangs on a single word is
/// a guess. A question of one word cannot be asked again.
fn steady(kept: &[f64]) -> bool {
    const MEAN: f64 = 0.2;
    kept.len() < 2 || kept.iter().sum::<f64>() >= MEAN * kept.len() as f64
}

fn mix(template: u32, a: u32, b: u32, c: u32) -> u32 {
    let mut h = u64::from(template).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    for v in [a, b, c] {
        h = (h ^ u64::from(v)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        h ^= h >> 29;
    }
    (h >> 16) as u32
}
fn bucket(d: usize) -> u32 {
    match d {
        0..=4 => d as u32,
        5..=6 => 5,
        7..=9 => 6,
        10..=14 => 7,
        _ => 8,
    }
}
fn level(x: f32) -> u32 {
    (x.clamp(0., 1.) * 9.99) as u32
}

/// Features of every token boundary and every span of one sentence.
pub struct Features {
    pub start: Vec<Vec<u32>>,
    pub end: Vec<Vec<u32>>,
    /// Shared by all spans of the sentence.
    pub common: Vec<u32>,
}
/// Position of a sentence among the candidates of one question.
#[derive(Clone, Copy)]
pub struct Place {
    pub cover: f32,
    /// Best cover of the pool minus own cover.
    pub gap: f32,
}
pub fn features(q: &Question, s: &Sentence, senses: &Signatures, p: Place) -> Features {
    let n = s.cells.len();
    let t = q.kind as u32;
    let blank = Cell::default();
    let sense: Vec<Meaning> = s.cells.iter().map(|c| senses.at(c.sense)).collect();
    // Correspondence of each token with the question.
    let mut link = vec![0u32; n];
    let mut heavy = (0f32, n);
    for i in 0..n {
        if s.cells[i].stop {
            continue;
        }
        for (c, m, w) in &q.content {
            if c.lemma == s.cells[i].lemma {
                link[i] = 3;
                if *w > heavy.0 {
                    heavy = (*w, i);
                }
            } else {
                let y = m.similarity(&sense[i]);
                link[i] = link[i].max(if y > 0.72 { 2 } else { u32::from(y > 0.58) });
            }
        }
    }
    let left: Vec<usize> = (0..n)
        .map(|i| (0..i).rev().find(|&k| link[k] >= 2).map_or(20, |k| i - k))
        .collect();
    let right: Vec<usize> = (0..n)
        .map(|i| (i + 1..n).find(|&k| link[k] >= 2).map_or(20, |k| k - i))
        .collect();
    let at = |i: isize| -> (&Cell, u32, u32, u32) {
        if i < 0 {
            return (&blank, 200, 0, 9);
        }
        let i = i as usize;
        match s.cells.get(i) {
            Some(c) => (
                c,
                u32::from(sense[i].coarse),
                u32::from(sense[i].fine),
                link[i],
            ),
            None => (&blank, 201, 0, 9),
        }
    };
    let (fw, ff, fc) = (
        q.focus.lemma,
        u32::from(q.focus_sense.fine),
        u32::from(q.focus_sense.coarse),
    );
    let side = |i: usize, dir: isize| -> Vec<u32> {
        // `o` looks outside of the span, `n` looks inside.
        let k = i as isize;
        let base = if dir < 0 { 0 } else { 100 };
        let f = |a: u32, x: u32, y: u32, z: u32| mix(base + a, x, y, z);
        let (c0, k0, f0, m0) = at(k);
        let (o1, ko, fo, mo) = at(k + dir);
        let (o2, ko2, _, _) = at(k + 2 * dir);
        let (n1, kn, _, mn) = at(k - dir);
        let s0 = u32::from(c0.shape);
        let gap = if dir < 0 {
            c0.before
        } else {
            at(k + 1).0.before
        };
        let gap = u32::from(gap) + if at(k + dir).1 >= 200 { 20 } else { 0 };
        let same = (q.focus_sense.similarity(&sense[i]).max(0.) * 8.) as u32;
        let (dl, dr) = (bucket(left[i]), bucket(right[i]));
        let far = if heavy.1 == n {
            40
        } else {
            bucket(heavy.1.abs_diff(i)) + if heavy.1 < i { 20 } else { 0 }
        };
        let mut v = vec![
            f(1, t, c0.word, 0),
            f(2, t, o1.word, 0),
            f(3, t, o1.word, o2.word),
            f(4, t, k0, s0),
            f(5, t, f0, 0),
            f(6, t, ko, k0),
            f(7, t, k0, kn),
            f(8, t, s0, u32::from(o1.shape) * 16 + u32::from(n1.shape)),
            f(9, t, s0, gap),
            f(10, t, m0 * 16 + mo * 4, mn),
            f(11, ff, f0, 0),
            f(12, ff, k0, s0),
            f(13, ff, o1.word, 0),
            f(14, fw, c0.word, 0),
            f(15, fw, f0, 0),
            f(16, t, dl, s0),
            f(17, t, dr, s0),
            f(18, t, o1.word, s0),
            f(19, t, same, s0),
            f(20, ff, s0, u32::from(o1.shape)),
            f(21, c0.word, 0, 0),
            f(22, o1.word, gap, 0),
            f(23, t, far, s0),
            f(24, fc, k0, ko),
            f(25, t, dl, dr),
            f(26, fw, o1.word, 0),
            f(27, t, ko, ko2),
            f(28, t, fo, s0),
            f(29, t, q.verb.word, o1.word),
            f(30, t, u32::from(senses.at(q.verb.sense).fine), k0),
            f(31, t, u32::from(senses.at(q.verb.sense).coarse), o1.word),
            f(32, fw, k0, s0),
            f(33, t, o1.word, m0 * 8 + dl.min(4)),
            f(34, t, u32::from(q.verb.lemma == o1.lemma), k0),
        ];
        // Apposition: the requested type stands next to the span.
        for d in 1..=3isize {
            let (c, _, _, _) = at(k + dir * d);
            if c.lemma != 0 && c.lemma == q.focus.lemma {
                v.push(f(40, t, d as u32, s0));
                v.push(f(41, d as u32, at(k + dir).0.word, 0));
            }
        }
        v
    };
    let (c, g) = (level(p.cover), level(p.gap));
    Features {
        start: (0..n).map(|i| side(i, -1)).collect(),
        end: (0..n).map(|i| side(i, 1)).collect(),
        common: vec![mix(200, c, 0, 0), mix(201, g, 0, 0), mix(202, t, c, g)],
    }
}
/// Features of a complete span, both bounds included.
pub fn span(
    q: &Question,
    s: &Sentence,
    senses: &Signatures,
    i: usize,
    j: usize,
    out: &mut Vec<u32>,
) {
    out.clear();
    let t = q.kind as u32;
    let n = (j - i + 1) as u32;
    let c = &s.cells[i..=j];
    let inside = c
        .iter()
        .filter(|x| !x.stop && q.content.iter().any(|(y, _, _)| y.lemma == x.lemma))
        .count() as u32;
    let content = c.iter().filter(|x| !x.stop).count() as u32;
    let upper = c.iter().filter(|x| (4..=6).contains(&x.shape)).count() as u32;
    let breaks = c[1..].iter().filter(|x| x.before == 1).count() as u32;
    let hard = c[1..]
        .iter()
        .filter(|x| x.before > 1 && x.before != 6 && x.before != 2)
        .count() as u32;
    let outside = |k: Option<&Cell>| k.is_some_and(|x| (4..=6).contains(&x.shape));
    let open = u32::from(outside(i.checked_sub(1).map(|k| &s.cells[k])))
        + 2 * u32::from(outside(s.cells.get(j + 1)));
    let ff = u32::from(q.focus_sense.fine);
    let head = u32::from(c.iter().any(|x| x.lemma == q.focus.lemma && x.lemma != 0));
    let (a, b) = (u32::from(c[0].shape), u32::from(c[c.len() - 1].shape));
    let numbers = c.iter().filter(|x| (1..=3).contains(&x.shape)).count() as u32;
    let k1 = u32::from(senses.at(c[c.len() - 1].sense).coarse);
    let k0 = u32::from(senses.at(c[0].sense).coarse);
    out.extend([
        mix(300, t, n, 0),
        mix(301, ff, n, 0),
        mix(302, t, inside, content),
        mix(303, t, a * 16 + b, n.min(5)),
        mix(304, upper, n, open),
        mix(305, t, breaks, hard),
        mix(306, t, head, n.min(5)),
        mix(307, t, numbers, n.min(4)),
        mix(308, inside, n, 0),
        mix(309, t, k0, k1),
        mix(310, q.focus.lemma, a * 16 + b, n.min(4)),
        mix(311, open, t, upper),
    ]);
}

/// Token bounds of the entry of a described list item.
fn head(s: &Statement) -> Option<(usize, usize)> {
    let n = s.text.bytes().take_while(u8::is_ascii_digit).count();
    let body = s.text[n..].strip_prefix(['.', ')'])?;
    if n == 0 {
        return None;
    }
    let from = s.text.len() - body.len();
    let end = [": ", " - ", " \u{2013} ", ":** ", "** ", " ("]
        .iter()
        .filter_map(|e| body.find(e))
        .min()?
        + from;
    let hi = s.tokens.iter().rposition(|t| t.hi <= end)?;
    (1..=8).contains(&hi).then_some((1, hi))
}

/// Fitted votes. Table size is a power of two.
pub struct Reader {
    pub senses: Signatures,
    pub kinds: Kinds,
    votes: Vec<i8>,
    /// Votes per unit of log-probability.
    scale: f32,
}
#[derive(Clone, Copy, Debug)]
pub struct Found {
    pub sentence: usize,
    pub lo: usize,
    pub hi: usize,
    /// Natural logarithm of an unnormalized score.
    pub score: f32,
}
impl Reader {
    pub fn new(senses: Signatures, kinds: Kinds, votes: Vec<i8>, scale: f32) -> Option<Self> {
        (votes.len().is_power_of_two() && scale > 0.).then_some(Self {
            senses,
            kinds,
            votes,
            scale,
        })
    }
    pub fn encode(&self) -> Vec<u8> {
        let (s, k) = (self.senses.encode(), self.kinds.encode());
        let mut out = MAGIC.to_vec();
        out.extend_from_slice(&self.scale.to_le_bytes());
        for n in [self.votes.len(), s.len(), k.len()] {
            out.extend_from_slice(&(n as u32).to_le_bytes());
        }
        out.extend(self.votes.iter().map(|v| *v as u8));
        out.extend_from_slice(&s);
        out.extend_from_slice(&k);
        out
    }
    pub fn decode(b: &[u8]) -> Option<Self> {
        let b = b.strip_prefix(MAGIC)?;
        let word = |i: usize| <[u8; 4]>::try_from(b.get(4 * i..4 * i + 4)?).ok();
        let scale = f32::from_le_bytes(word(0)?);
        let size = |i| Some(u32::from_le_bytes(word(i)?) as usize);
        let (n, s, k) = (size(1)?, size(2)?, size(3)?);
        let body = b.get(16..)?;
        if body.len() != n.checked_add(s)?.checked_add(k)? {
            return None;
        }
        let votes = body[..n].iter().map(|v| *v as i8).collect();
        let senses = Signatures::decode(&body[n..n + s])?;
        Self::new(senses, Kinds::decode(&body[n + s..])?, votes, scale)
    }
    pub fn load(path: &Path) -> io::Result<Self> {
        Self::decode(&std::fs::read(path)?).ok_or_else(|| io::Error::other("invalid reader image"))
    }
    fn sum(&self, f: &[u32]) -> i32 {
        let m = self.votes.len() as u32 - 1;
        f.iter()
            .map(|i| i32::from(self.votes[(i & m) as usize]))
            .sum()
    }
    /// Every span of the pool. `prior` is added per sentence, in log units.
    fn spans(&self, q: &Question, pool: &[Sentence], prior: &[f32]) -> Vec<Found> {
        let cover: Vec<f32> = pool.iter().map(|s| q.cover(s, &self.senses)).collect();
        let top = cover.iter().copied().fold(0., f32::max);
        let mut all: Vec<Found> = Vec::new();
        let mut buffer = Vec::new();
        for (k, s) in pool.iter().enumerate() {
            let f = features(
                q,
                s,
                &self.senses,
                Place {
                    cover: cover[k],
                    gap: top - cover[k],
                },
            );
            let start: Vec<i32> = f.start.iter().map(|v| self.sum(v)).collect();
            let end: Vec<i32> = f.end.iter().map(|v| self.sum(v)).collect();
            let common = self.sum(&f.common);
            for (i, a) in start.iter().enumerate() {
                for (j, z) in end.iter().enumerate().skip(i).take(SPAN) {
                    span(q, s, &self.senses, i, j, &mut buffer);
                    let v = common + a + z + self.sum(&buffer);
                    let score = v as f32 / self.scale + prior[k];
                    all.push(Found {
                        sentence: k,
                        lo: i,
                        hi: j,
                        score,
                    });
                }
            }
        }
        all.sort_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then((a.sentence, a.lo, a.hi).cmp(&(b.sentence, b.lo, b.hi)))
        });
        all
    }
    pub fn best(&self, q: &Question, pool: &[Sentence], prior: &[f32]) -> Option<Found> {
        self.spans(q, pool, prior).into_iter().next()
    }
    /// Best score of a span that contains the tokens `lo..hi` of a sentence.
    pub fn rate(&self, q: &Question, s: &Sentence, place: Place, lo: usize, hi: usize) -> f32 {
        let f = features(q, s, &self.senses, place);
        let mut buffer = Vec::new();
        let mut best = i32::MIN;
        for i in lo.saturating_sub(1)..=lo {
            for j in hi.max(lo + 1) - 1..s.len().min(hi + 3) {
                span(q, s, &self.senses, i, j, &mut buffer);
                best = best.max(self.sum(&f.start[i]) + self.sum(&f.end[j]) + self.sum(&buffer));
            }
        }
        (best + self.sum(&f.common)) as f32 / self.scale
    }
    /// Best supported text among the statements of the pool. Repeated
    /// assertions of one text add up. For a state, a later statement of the
    /// same shape revises the best one.
    pub fn extract(
        &self,
        m: &Memory,
        q: &str,
        pool: &[(usize, f32)],
        latest: bool,
        weight: f32,
        certainty: f32,
    ) -> Option<Answer> {
        let question = Question::new(q, &self.senses);
        let sentences: Vec<Sentence> = pool
            .iter()
            .map(|&(id, _)| {
                let s = &m.statements[id];
                Sentence::new(&s.tokens, &s.text, &self.senses)
            })
            .collect();
        let prior: Vec<f32> = pool.iter().map(|v| weight * v.1).collect();
        let profile = m.analysis.filter(|a| a.profiling());
        let start = profile.map(|_| std::time::Instant::now());
        let mut all = self.spans(&question, &sentences, &prior);
        if let Some((a, t)) = profile.zip(start) {
            a.record(
                "span_features_and_scoring",
                t,
                all.len() * size_of::<Found>(),
                || {
                    pool.iter().zip(&prior).fold(
                        super::nir_analysis::hint(q),
                        |k, (&(id, _), p)| {
                            super::nir_analysis::hint((k, &m.statements[id].text, p.to_bits()))
                        },
                    )
                },
            );
        }
        // `4. Old Mill - A bakery that sells bread` answers with its entry.
        let heads: Vec<Option<(usize, usize)>> =
            pool.iter().map(|v| head(&m.statements[v.0])).collect();
        all.retain(|f| heads[f.sentence].is_none() || f.lo > 0);
        let named = matches!(question.kind, Kind::What | Kind::Who | Kind::Where);
        let settle = |all: &mut Vec<Found>, named: bool| {
            for f in all.iter_mut() {
                if named && heads[f.sentence] == Some((f.lo, f.hi)) {
                    f.score += 4.;
                }
            }
            all.sort_by(|a, b| {
                b.score
                    .total_cmp(&a.score)
                    .then((a.sentence, a.lo, a.hi).cmp(&(b.sentence, b.lo, b.hi)))
            });
            all.truncate(2000);
        };
        settle(&mut all, named);
        let text = |f: &Found| {
            let s = &m.statements[pool[f.sentence].0];
            &s.text[s.tokens[f.lo].lo..s.tokens[f.hi].hi]
        };
        let count = |all: &[Found]| {
            let mut votes: Vec<(String, f64, Found)> = Vec::new();
            for f in all {
                let e = f64::from(f.score - all[0].score).exp();
                if e < 1e-4 {
                    break;
                }
                let key = text(f).to_lowercase();
                match votes.iter_mut().find(|v| v.0 == key) {
                    Some(v) => v.1 += e,
                    None => votes.push((key, e, *f)),
                }
            }
            votes
        };
        let mut votes = count(&all);
        let cast: f64 = votes.iter().map(|v| v.1).sum();
        let words = text::tokenize(q);
        if certainty > 0.
            && !words
                .iter()
                .any(|w| matches!(w.lower.as_str(), "or" | "ou"))
        {
            let said = |f: &Found| &m.statements[pool[f.sentence].0].tokens[f.lo..=f.hi];
            // Nor is the name of the author, "Ana: ", part of what is told.
            let own = |f: &Found| f.lo >= m.statements[pool[f.sentence].0].label;
            votes.retain(|v| own(&v.2) && !echo(said(&v.2), &words));
            all.retain(|f| own(f) && !echo(said(f), &words));
        }
        let mut best = votes
            .iter()
            .max_by(|a, b| a.1.total_cmp(&b.1).then(b.2.score.total_cmp(&a.2.score)))?
            .2;
        let first = best;
        if latest {
            let shape = |f: &Found| {
                let c = &sentences[f.sentence].cells;
                (
                    (1..=3).contains(&c[f.lo].shape),
                    (4..=6).contains(&c[f.hi].shape),
                )
            };
            let day = |f: &Found| m.statements[pool[f.sentence].0].day;
            for (k, _) in pool.iter().enumerate() {
                let Some(f) = all.iter().find(|f| f.sentence == k) else {
                    continue;
                };
                // Compare the readings alone: a revision repeats fewer words.
                let own = |f: &Found| f.score - prior[f.sentence];
                let related = pool[k].1 > 0.5 * pool[first.sentence].1;
                if day(f) > day(&best)
                    && related
                    && own(f) > own(&first) - 2.5
                    && shape(f) == shape(&first)
                {
                    best = *f;
                }
            }
        }
        /// Support from which a statement answers even among many readings.
        const COVERED: f32 = 0.9;
        if certainty > 0. && pool[best.sentence].1 < COVERED {
            // A revised measure and the one it replaces are one reading. Two
            // names are two readings.
            let measure = text(&first).starts_with(|c: char| c.is_ascii_digit());
            let first = if measure { &first } else { &best };
            let keys = [first, &best].map(|f| text(f).to_lowercase());
            let own = votes.iter().filter(|v| keys.contains(&v.0)).map(|v| v.1);
            if own.sum::<f64>() < f64::from(certainty) * cast {
                return None;
            }
        }
        if certainty > 0. {
            let keys = [&first, &best].map(|f| text(f).to_lowercase());
            let again = words.iter().filter(|t| asked(t)).map(|t| {
                let q = format!("{}{}", &q[..t.lo], &q[t.hi..]);
                let mut all = self.spans(&Question::new(&q, &self.senses), &sentences, &prior);
                all.retain(|f| heads[f.sentence].is_none() || f.lo > 0);
                settle(&mut all, named);
                let votes = count(&all);
                let own = votes.iter().filter(|v| keys.contains(&v.0)).map(|v| v.1);
                own.sum::<f64>() / votes.iter().map(|v| v.1).sum::<f64>()
            });
            if !steady(&again.collect::<Vec<_>>()) {
                return None;
            }
        }
        let s = &m.statements[pool[best.sentence].0];
        // A measure keeps the unit that follows it.
        let unit = s.tokens.get(best.hi + 1).filter(|u| {
            let n = &s.tokens[best.hi];
            best.lo == best.hi
                && question.kind == Kind::What
                && n.lower
                    .bytes()
                    .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b','))
                && s.text.get(n.hi..u.lo) == Some(" ")
                && !u.capital
                && u.lower.len() > 2
                && !super::text::stop(&u.lower)
                && u.lower.chars().all(char::is_alphabetic)
        });
        let end = unit.map_or(s.tokens[best.hi].hi, |u| u.hi);
        let text = s.text[s.tokens[best.lo].lo..end].to_owned();
        Some(Answer {
            text,
            evidence: vec![pool[best.sentence].0],
            operator: "span",
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_answer_must_hold_when_the_question_is_asked_again() {
        assert!(steady(&[0.9, 0.1, 0.8]));
        assert!(!steady(&[0.5, 0.02, 0.03]));
        assert!(steady(&[0.01]) && steady(&[]));
        let words = text::tokenize("Où ai-je rangé la caméra de Lina ?");
        let kept: Vec<_> = words.iter().filter(|t| asked(t)).collect();
        assert!(kept.iter().all(|t| t.lower != "où"));
        assert!(kept.iter().any(|t| t.lower == "caméra"));
    }
    #[test]
    fn the_words_of_a_question_are_no_answer_to_it() {
        let q = text::tokenize("Where am I planning to stay for my trip to Hawaii?");
        let echoes = |s: &str| echo(&text::tokenize(s), &q);
        assert!(echoes("Hawaii") && echoes("the trip"));
        assert!(!echoes("Oahu") && !echoes("Oahu, Hawaii"));
        // A word without content is not judged here.
        assert!(!echoes("the"));
    }
}

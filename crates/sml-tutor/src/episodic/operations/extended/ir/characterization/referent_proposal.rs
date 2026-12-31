//! Learned referent candidates; never arithmetic roles or semantic proof.
//! Raw byte spans, exact typed distinctions, private pinned model, dynamic limits.
use serde::{Deserialize, Serialize};
use sml_core::tutor::hash::Digest;
use std::collections::BTreeMap;
#[path = "ranked_span_lattice.rs"]
pub mod lattice;
use lattice::{rank_joint, Limits};
const T: usize = 18;
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub enum ReferentError {
    ModelBytes,
    ModelPin,
    ModelSchema,
    SourceBytes,
    Arithmetic,
    Rank(lattice::Refusal),
    Geometry,
}
#[derive(Clone)]
struct Point {
    start: usize,
    end: usize,
    base: Vec<String>,
}
fn cls(c: Option<char>) -> &'static str {
    match c {
        None => "edge",
        Some(x) if x.is_whitespace() => "space",
        Some(x) if x.is_uppercase() => "upper",
        Some(x) if x.is_lowercase() => "lower",
        Some(x) if x.is_numeric() => "digit",
        Some(x) if x.is_alphabetic() => "letter",
        _ => "other",
    }
}
fn points(s: &str) -> Vec<Point> {
    let ch: Vec<_> = s.char_indices().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < ch.len() {
        if ch[i].1.is_whitespace() {
            i += 1;
            continue;
        }
        let a = i;
        while i < ch.len() && !ch[i].1.is_whitespace() {
            i += 1;
        }
        let b = i;
        let len = b - a;
        // The admitted base arm is the coarse endpoint scorer. Do not copy
        // full token/context strings repeatedly at every scalar position.
        for (off, &(byte, c)) in ch[a..b].iter().enumerate() {
            let base = vec![
                format!("S:{}", off == 0),
                format!("E:{}", off + 1 == len),
                format!("C:{}", cls(Some(c))),
                format!("L:{}", len),
                format!("F:{}", cls(Some(ch[a].1))),
                format!("R:{}", cls(Some(ch[b - 1].1))),
            ];
            out.push(Point {
                start: byte,
                end: byte + c.len_utf8(),
                base,
            });
        }
    }
    out
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Frozen {
    priors: [i64; T],
    weights: BTreeMap<String, [i64; T]>,
}
impl Frozen {
    fn score(&self, p: &Point) -> Result<[i64; T], ReferentError> {
        let mut s = self.priors;
        for k in &p.base {
            if let Some(row) = self.weights.get(k) {
                for t in 0..T {
                    s[t] = s[t].checked_add(row[t]).ok_or(ReferentError::Arithmetic)?;
                }
            }
        }
        Ok(s)
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Model {
    start: Frozen,
    end: Frozen,
    train_rows: usize,
    train_points: usize,
    typed_mentions: usize,
    fold: usize,
    type_prior: [i64; T],
    length: Vec<[i64; T]>,
}
#[derive(Clone)]
struct Word {
    start: usize,
    end: usize,
    lex: String,
    shape: String,
}
struct Features<'a> {
    s: &'a str,
    words: Vec<Word>,
    points: Vec<usize>,
    punc: Vec<usize>,
    upper: Vec<usize>,
    alpha: Vec<usize>,
}
impl<'a> Features<'a> {
    fn new(s: &'a str) -> Self {
        let mut w = vec![];
        let mut first = None;
        for (i, c) in s.char_indices() {
            if c.is_whitespace() {
                if let Some(a) = first.take() {
                    let t = &s[a..i];
                    w.push(Word {
                        start: a,
                        end: i,
                        lex: t.to_lowercase(),
                        shape: t
                            .chars()
                            .map(|x| cls(Some(x)))
                            .collect::<Vec<_>>()
                            .join(","),
                    });
                }
            } else if first.is_none() {
                first = Some(i);
            }
        }
        if let Some(a) = first {
            let t = &s[a..];
            w.push(Word {
                start: a,
                end: s.len(),
                lex: t.to_lowercase(),
                shape: t
                    .chars()
                    .map(|x| cls(Some(x)))
                    .collect::<Vec<_>>()
                    .join(","),
            });
        }
        let (mut points, mut punc, mut upper, mut alpha) = (vec![], vec![0], vec![0], vec![0]);
        for (i, c) in s.char_indices() {
            if !c.is_whitespace() {
                points.push(i);
                punc.push(punc.last().unwrap() + usize::from(!c.is_alphanumeric()));
                upper.push(upper.last().unwrap() + usize::from(c.is_uppercase()));
                alpha.push(alpha.last().unwrap() + usize::from(c.is_alphabetic()));
            }
        }
        Self {
            s,
            words: w,
            points,
            punc,
            upper,
            alpha,
        }
    }
    fn get(&self, q: &Pred) -> Result<Vec<String>, ReferentError> {
        let a = self.words.partition_point(|w| w.end <= q.start);
        let b = self
            .words
            .partition_point(|w| w.start < q.end)
            .checked_sub(1)
            .ok_or(ReferentError::Geometry)?;
        let x = self.words.get(a).ok_or(ReferentError::Geometry)?;
        let y = self.words.get(b).ok_or(ReferentError::Geometry)?;
        if q.start < x.start || q.end > y.end || q.start >= q.end || a > b {
            return Err(ReferentError::Geometry);
        }
        let i = self
            .points
            .binary_search(&q.start)
            .map_err(|_| ReferentError::Geometry)?;
        let j = self.points.partition_point(|z| *z < q.end);
        let n = j - i;
        if n == 0 || self.s.get(q.start..q.end).is_none() {
            return Err(ReferentError::Geometry);
        }
        let pct = |v: &Vec<usize>| ((v[j] - v[i]) * 8) / n;
        let before = self
            .words
            .get(a.wrapping_sub(1))
            .map_or("<edge>", |w| w.lex.as_str());
        let after = self.words.get(b + 1).map_or("<edge>", |w| w.lex.as_str());
        let same = a == b;
        let f = vec![
            format!("BOUND:{}:{}", q.start == x.start, q.end == y.end),
            format!("LENGTH:{}", bin(n)),
            format!("WORDS:{}", bin(b - a + 1)),
            format!("PUNC:{}", pct(&self.punc)),
            format!("UPPER:{}", pct(&self.upper)),
            format!("ALPHA:{}", pct(&self.alpha)),
            format!("FIRST:{}", x.lex),
            format!("LAST:{}", y.lex),
            format!("PAIR:{:?}", (&x.lex, &y.lex)),
            format!("SHAPE:{:?}", (&x.shape, &y.shape)),
            format!("PREV:{before}"),
            format!("NEXT:{after}"),
            format!(
                "SURFACE:{}",
                if same {
                    self.s[q.start..q.end].to_lowercase()
                } else {
                    "<multi>".to_owned()
                }
            ),
            format!("BASE:{}", q.score.div_euclid(256)),
            format!("JOINT:{}:{}:{}", bin(n), q.start == x.start, q.end == y.end),
            format!("EDGE:{}", q.start == x.start && q.end == y.end && same),
        ];
        Ok(f)
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RF {
    training_total: u64,
    training_positive: u64,
    prior: i64,
    weights: BTreeMap<String, i64>,
}
fn bin(n: usize) -> usize {
    (usize::BITS - n.leading_zeros() - 1) as usize
}
#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
pub struct Pred {
    pub t: usize,
    pub start: usize,
    pub end: usize,
    pub score: i128,
}
#[derive(Clone, Copy, Debug)]
pub struct ProposalLimits {
    pub rank: Limits,
    /// Bound total per-type rank operations, not just one type.
    pub total_work: u64,
    /// Total returned candidate count under exact baseline ordering.
    pub results: usize,
}
#[derive(Debug, Serialize)]
pub struct Proposed {
    pub source_sha256: String,
    pub baseline: Vec<Pred>,
    pub reranked: Vec<Pred>,
    pub total_typed_intervals: u128,
    pub rank_work: u64,
    pub omitted: bool,
    pub supported_types: [bool; T],
    pub declared_training_rows: usize,
    pub declared_training_points: usize,
    pub declared_typed_mentions: usize,
    pub declared_training_fold: usize,
    pub admissible: bool,
}
pub struct Checkpoint {
    base: Model,
    reranker: Vec<RF>,
}
impl Checkpoint {
    pub fn load(
        base: &[u8],
        base_sha: &str,
        reranker: &[u8],
        reranker_sha: &str,
        max_model_bytes: usize,
    ) -> Result<Self, ReferentError> {
        if base
            .len()
            .checked_add(reranker.len())
            .ok_or(ReferentError::Arithmetic)?
            > max_model_bytes
        {
            return Err(ReferentError::ModelBytes);
        }
        if Digest::of(base).to_hex() != base_sha || Digest::of(reranker).to_hex() != reranker_sha {
            return Err(ReferentError::ModelPin);
        }
        let base: Model = serde_json::from_slice(base).map_err(|_| ReferentError::ModelSchema)?;
        let reranker: Vec<RF> =
            serde_json::from_slice(reranker).map_err(|_| ReferentError::ModelSchema)?;
        if base.train_rows == 0
            || base.train_points == 0
            || base.typed_mentions == 0
            || base.length.is_empty()
            || reranker.len() != T
            || reranker
                .iter()
                .any(|m| m.training_positive > m.training_total)
        {
            return Err(ReferentError::ModelSchema);
        }
        Ok(Self { base, reranker })
    }
    pub fn propose(&self, source: &str, limits: ProposalLimits) -> Result<Proposed, ReferentError> {
        if source.len() > limits.rank.source_bytes {
            return Err(ReferentError::SourceBytes);
        }
        // Count raw endpoint universe before allocating token/feature structures.
        let n = source.chars().filter(|c| !c.is_whitespace()).count();
        if n > limits.rank.endpoint_count {
            return Err(ReferentError::Rank(lattice::Refusal::Endpoints));
        }
        if limits.results > limits.rank.results {
            return Err(ReferentError::Rank(lattice::Refusal::Results));
        }
        let ps = points(source);
        if ps.len() != n
            || !ps
                .iter()
                .zip(source.char_indices().filter(|(_, c)| !c.is_whitespace()))
                .all(|(p, (i, c))| p.start == i && p.end == i + c.len_utf8())
        {
            return Err(ReferentError::Geometry);
        }
        let starts: Vec<_> = ps
            .iter()
            .map(|p| self.base.start.score(p))
            .collect::<Result<_, _>>()?;
        let ends: Vec<_> = ps
            .iter()
            .map(|p| self.base.end.score(p))
            .collect::<Result<_, _>>()?;
        let mut baseline: Vec<Pred> = vec![];
        let mut rank_work = 0u64;
        let mut total_typed_intervals = 0u128;
        let mut omitted = false;
        for t in 0..T {
            let a: Vec<_> = starts
                .iter()
                .map(|x| {
                    x[t].checked_add(self.base.type_prior[t])
                        .ok_or(ReferentError::Arithmetic)
                })
                .collect::<Result<_, _>>()?;
            let b: Vec<_> = ends.iter().map(|x| x[t]).collect();
            let bias: Vec<_> = self.base.length.iter().map(|x| x[t]).collect();
            let mut lim = limits.rank;
            lim.results = limits.results;
            lim.work = lim.work.min(
                limits
                    .total_work
                    .checked_sub(rank_work)
                    .ok_or(ReferentError::Arithmetic)?,
            );
            let got = rank_joint(source, &a, &b, &bias, lim).map_err(ReferentError::Rank)?;
            rank_work = rank_work
                .checked_add(got.work)
                .ok_or(ReferentError::Arithmetic)?;
            total_typed_intervals = total_typed_intervals
                .checked_add(got.universe)
                .ok_or(ReferentError::Arithmetic)?;
            omitted |= got.next.is_some();
            baseline.extend(got.spans.into_iter().map(|p| Pred {
                t,
                start: p.start,
                end: p.end,
                score: p.score,
            }));
            baseline.sort_unstable_by(order);
            omitted |= baseline.len() > limits.results;
            baseline.truncate(limits.results);
        }
        let fe = Features::new(source);
        let mut reranked = baseline.clone();
        for q in &mut reranked {
            let model = &self.reranker[q.t];
            if model.training_positive == 0 {
                q.score = i128::from(i64::MIN / 4)
                    .checked_add(q.score)
                    .ok_or(ReferentError::Arithmetic)?;
                continue;
            }
            let mut score = i128::from(model.prior);
            for k in fe.get(q)? {
                score = score
                    .checked_add(i128::from(*model.weights.get(&k).unwrap_or(&0)))
                    .ok_or(ReferentError::Arithmetic)?;
            }
            q.score = score;
        }
        reranked.sort_unstable_by(|a, b| {
            let sa = self.reranker[a.t].training_positive > 0;
            let sb = self.reranker[b.t].training_positive > 0;
            sb.cmp(&sa).then_with(|| order(a, b))
        });
        Ok(Proposed {
            source_sha256: Digest::of(source.as_bytes()).to_hex(),
            baseline,
            reranked,
            total_typed_intervals,
            rank_work,
            omitted,
            supported_types: std::array::from_fn(|t| self.reranker[t].training_positive > 0),
            declared_training_rows: self.base.train_rows,
            declared_training_points: self.base.train_points,
            declared_typed_mentions: self.base.typed_mentions,
            declared_training_fold: self.base.fold,
            admissible: false,
        })
    }
}
fn order(a: &Pred, b: &Pred) -> std::cmp::Ordering {
    b.score
        .cmp(&a.score)
        .then(a.t.cmp(&b.t))
        .then(a.start.cmp(&b.start))
        .then(a.end.cmp(&b.end))
}
pub const REFERENT_TYPES: [&str; T] = [
    "NOM_PER", "NOM_LOC", "NOM_GPE", "NOM_FAC", "NOM_ORG", "NOM_VEH", "PROP_PER", "PROP_LOC",
    "PROP_GPE", "PROP_FAC", "PROP_ORG", "PROP_VEH", "PRON_PER", "PRON_LOC", "PRON_GPE", "PRON_FAC",
    "PRON_ORG", "PRON_VEH",
];

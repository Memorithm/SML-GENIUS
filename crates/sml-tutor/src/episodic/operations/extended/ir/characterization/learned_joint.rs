//! Research-only joint relation proposal ordering. Partial TRAIN annotations
//! supervise exact ordered source tuples, never numeric answers or Witness.
use super::super::super::number::N;
use super::learned_relation::{compose, RelationProposal, ScalarCue};
use super::learned_span::{SpanLearner, SpanProposal};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const EPOCHS: usize = 12;
const NEG: usize = 64;
const CAP: usize = 12;
const MAX_PARTS: usize = 256;
const MAX_ROWS: usize = 65_536;
const MAX_LABELS: usize = 1024;
const MAX_FEATURES: usize = 65_536;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelationLabel {
    pub lhs: [usize; 2],
    pub rhs: Vec<[usize; 2]>,
    pub factor: Option<ScalarCue>,
    pub offset: Option<ScalarCue>,
}
#[derive(Clone, Debug)]
pub struct RelationLesson<'a> {
    pub document: usize,
    pub question: bool,
    pub text: &'a str,
    pub labels: &'a [RelationLabel],
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum JointError {
    Budget,
    Source,
    DuplicatePart,
    EmptyFit,
    SplitCollision,
    Proposal,
}
#[derive(Debug, Serialize)]
pub struct RankedRelation {
    pub candidate: RelationProposal,
    pub score: i64,
    pub prior: i32,
}
#[derive(Debug, Serialize)]
pub struct RankedRelations {
    pub baseline: Vec<RankedRelation>,
    pub learned: Vec<RankedRelation>,
    pub scored: usize,
    pub score_terms: usize,
    pub composition_budget_exhausted: bool,
    pub admissible: bool,
}
#[derive(Debug)]
pub struct JointLearner {
    vocab: BTreeMap<String, usize>,
    weights: Vec<i32>,
    fit_docs: BTreeSet<usize>,
    pub fit_pairs: usize,
    pub updates: usize,
    pub positive_rows: usize,
    pub fit_rows: usize,
    pub exhausted_fit_parts: usize,
}
#[derive(Debug)]
struct Row {
    id: usize,
    gold: bool,
    f: Vec<usize>,
}
type Groups = BTreeMap<(usize, bool), Vec<Row>>;
fn tokens(s: &str) -> Vec<&str> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let start = i;
        if b[i].is_ascii_alphabetic() {
            i += 1;
            while i < b.len() && b[i].is_ascii_alphabetic() {
                i += 1;
            }
        } else if b[i].is_ascii_digit() {
            i += 1;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            if i + 1 < b.len() && matches!(b[i], b'.' | b'/') && b[i + 1].is_ascii_digit() {
                i += 1;
                while i < b.len() && b[i].is_ascii_digit() {
                    i += 1;
                }
            }
        } else if b[i] == b'%' {
            i += 1;
        } else {
            i += 1;
            continue;
        }
        out.push(&s[start..i]);
    }
    out
}
fn shape(s: &str) -> &'static str {
    if s.bytes().any(|b| b.is_ascii_digit()) {
        "number"
    } else if s.chars().next().is_some_and(char::is_uppercase) {
        "capital"
    } else {
        "word"
    }
}
fn py(x: bool) -> &'static str {
    if x {
        "True"
    } else {
        "False"
    }
}
fn buck(n: usize) -> usize {
    n.min(16) / 2
}
fn is_cue(x: &str) -> bool {
    matches!(
        x,
        "more"
            | "less"
            | "fewer"
            | "younger"
            | "older"
            | "twice"
            | "half"
            | "third"
            | "quarter"
            | "times"
            | "percent"
            | "plus"
            | "add"
            | "each"
            | "than"
            | "as"
            | "of"
            | "remaining"
            | "total"
            | "combined"
            | "together"
            | "double"
            | "triple"
            | "between"
            | "same"
            | "difference"
            | "%"
    )
}
type RankMap = BTreeMap<(usize, [usize; 2]), usize>;
fn ranks(pp: &[SpanProposal]) -> RankMap {
    let mut n = [0usize; 4];
    let mut r = BTreeMap::new();
    for p in pp {
        n[p.field] += 1;
        r.insert((p.field, [p.span.start, p.span.end]), n[p.field]);
    }
    r
}
fn term(s: &str, a: [usize; 2]) -> Option<&str> {
    s.get(a[0]..a[1]).filter(|x| !x.is_empty())
}
fn feature_rows(
    text: &str,
    question: bool,
    r: &RelationProposal,
    ranks: &RankMap,
) -> Option<(BTreeSet<String>, i32)> {
    let [lo, hi] = r.region;
    let l = r.lhs;
    let rr = *r.rhs.first()?;
    if r.rhs.len() != 1 || r.admissible {
        return None;
    }
    let sp = [
        Some(l),
        Some(rr),
        r.factor.as_ref().map(|x| x.evidence),
        r.offset.as_ref().map(|x| x.evidence),
    ];
    let mut f = BTreeSet::from([
        "bias".to_owned(),
        format!("question:{}", py(question)),
        format!("factor:{}", py(r.factor.is_some())),
        format!("offset:{}", py(r.offset.is_some())),
        format!("both:{}", py(r.factor.is_some() && r.offset.is_some())),
    ]);
    let width = sp
        .iter()
        .flatten()
        .map(|x| x[1])
        .max()?
        .checked_sub(sp.iter().flatten().map(|x| x[0]).min()?)?;
    f.insert(format!("width:{}", buck(width / 4)));
    f.insert(format!("lhs_before_rhs:{}", py(l[0] < rr[0])));
    f.insert(format!(
        "same_role_text:{}",
        py(term(text, l)?.to_lowercase() == term(text, rr)?.to_lowercase())
    ));
    let mut rank_sum = 0;
    for (k, s) in sp.iter().enumerate() {
        let Some([a, b]) = *s else {
            continue;
        };
        let rank = *ranks.get(&(k, [a, b]))?;
        rank_sum += rank;
        let ts = tokens(text.get(a..b)?);
        let first = *ts.first()?;
        let last = *ts.last()?;
        let low: Vec<_> = ts.iter().map(|s| s.to_ascii_lowercase()).collect();
        let prefix = format!("{k}:");
        f.extend([
            format!("{prefix}rank:{}", buck(rank)),
            format!("{prefix}length:{}", ts.len()),
            format!("{prefix}shape_first:{}", shape(first)),
            format!("{prefix}shape_last:{}", shape(last)),
            format!(
                "{prefix}numeric:{}",
                py(ts.iter().any(|x| shape(x) == "number"))
            ),
            format!("{prefix}first:{}", low.first()?),
            format!("{prefix}last:{}", low.last()?),
            format!("{prefix}before:{}", py(a.checked_sub(lo)? < 5)),
            format!("{prefix}after:{}", py(hi.checked_sub(b)? < 5)),
        ]);
        for x in low.iter().filter(|x| is_cue(x)) {
            f.insert(format!("{prefix}cue:{x}"));
        }
        for (j, x) in tokens(text.get(lo..a)?).iter().rev().take(2).enumerate() {
            f.insert(format!("{prefix}left{j}:{}", x.to_ascii_lowercase()));
        }
        for (j, x) in tokens(text.get(b..hi)?).iter().take(2).enumerate() {
            f.insert(format!("{prefix}right{j}:{}", x.to_ascii_lowercase()));
        }
        if k >= 2 {
            let v = N::parse(
                if k == 2 {
                    &r.factor.as_ref()?.value
                } else {
                    &r.offset.as_ref()?.value
                },
                false,
            )?;
            f.extend([
                format!("{prefix}negative:{}", py(v < N::ZERO)),
                format!("{prefix}fraction:{}", py(!v.whole())),
                format!("{prefix}smaller_one:{}", py(v.abs() < N::ONE)),
            ]);
        }
        for (j, t) in sp[..k].iter().enumerate() {
            if let Some(t) = t {
                f.insert(format!(
                    "rel:{j}:{k}:{}:{}",
                    u8::from(t[1] <= a),
                    u8::from(b <= t[0])
                ));
                f.insert(format!(
                    "dist:{j}:{k}:{}",
                    buck(t[1].abs_diff(a).min(b.abs_diff(t[0])) / 4)
                ));
            }
        }
    }
    let mut order: Vec<_> = sp
        .iter()
        .enumerate()
        .filter_map(|(k, s)| s.map(|s| (k, s)))
        .collect();
    order.sort_by_key(|(_, s)| s[0]);
    f.insert(format!(
        "order:{}",
        order
            .iter()
            .map(|(k, _)| k.to_string())
            .collect::<Vec<_>>()
            .join(":")
    ));
    let region = text.get(lo..hi)?.to_ascii_lowercase();
    let w = tokens(&region);
    let has_mul = w.iter().any(|x| {
        matches!(
            *x,
            "twice" | "half" | "times" | "double" | "triple" | "third" | "quarter" | "%"
        )
    });
    let has_delta = w
        .iter()
        .any(|x| matches!(*x, "more" | "less" | "fewer" | "younger" | "older"));
    f.insert(format!(
        "mul_present:{}:factor:{}",
        py(has_mul),
        py(r.factor.is_some())
    ));
    f.insert(format!(
        "delta_present:{}:offset:{}",
        py(has_delta),
        py(r.offset.is_some())
    ));
    let base = -((rank_sum * 16 + width / 4) as i32);
    Some((f, base))
}
fn valid_label(text: &str, l: &RelationLabel) -> bool {
    let valid = |a| term(text, a).is_some();
    if !valid(l.lhs) || l.rhs.iter().any(|&a| !valid(a)) {
        return false;
    }
    [l.factor.as_ref(), l.offset.as_ref()]
        .into_iter()
        .flatten()
        .all(|c| valid(c.evidence) && N::parse(&c.value, false).is_some())
}
fn same_cue(a: Option<&ScalarCue>, b: Option<&ScalarCue>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => {
            a.evidence == b.evidence && N::parse(&a.value, false) == N::parse(&b.value, false)
        }
        _ => false,
    }
}
fn matches_label(r: &RelationProposal, l: &RelationLabel) -> bool {
    r.lhs == l.lhs
        && r.rhs == l.rhs
        && same_cue(r.factor.as_ref(), l.factor.as_ref())
        && same_cue(r.offset.as_ref(), l.offset.as_ref())
}
fn ids(f: &BTreeSet<String>, v: &BTreeMap<String, usize>) -> Vec<usize> {
    let mut ids: Vec<_> = f.iter().filter_map(|x| v.get(x).copied()).collect();
    ids.sort_unstable();
    ids
}
fn score(w: &[i32], f: &[usize]) -> i64 {
    f.iter().map(|&i| i64::from(w[i])).sum()
}
fn mix(mut x: u64) -> u64 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58476d1ce4e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}
impl JointLearner {
    pub fn fit(span: &SpanLearner, lessons: &[RelationLesson<'_>]) -> Result<Self, JointError> {
        if lessons.is_empty() {
            return Err(JointError::EmptyFit);
        }
        if lessons.len() > MAX_PARTS {
            return Err(JointError::Budget);
        }
        let mut m = Self {
            vocab: BTreeMap::new(),
            weights: vec![],
            fit_docs: BTreeSet::new(),
            fit_pairs: 0,
            updates: 0,
            positive_rows: 0,
            fit_rows: 0,
            exhausted_fit_parts: 0,
        };
        let mut g: Groups = BTreeMap::new();
        let mut labels = 0usize;
        for l in lessons {
            let key = (l.document, l.question);
            if g.contains_key(&key) {
                return Err(JointError::DuplicatePart);
            }
            m.fit_docs.insert(l.document);
            labels = labels
                .checked_add(l.labels.len())
                .ok_or(JointError::Budget)?;
            if labels > MAX_LABELS {
                return Err(JointError::Budget);
            }
            if l.labels.iter().any(|x| !valid_label(l.text, x)) {
                return Err(JointError::Source);
            }
            let pp = span
                .propose(l.text, true)
                .map_err(|_| JointError::Proposal)?;
            let ranks = ranks(&pp);
            let c = compose(l.text, &pp).map_err(|_| JointError::Proposal)?;
            m.exhausted_fit_parts += usize::from(c.budget_exhausted);
            let mut rows = Vec::new();
            for r in c.relations {
                let Some((f, _base)) = feature_rows(l.text, l.question, &r, &ranks) else {
                    continue;
                };
                if m.fit_rows >= MAX_ROWS {
                    return Err(JointError::Budget);
                }
                for x in &f {
                    let n = m.vocab.len();
                    m.vocab.entry(x.clone()).or_insert(n);
                }
                if m.vocab.len() > MAX_FEATURES {
                    return Err(JointError::Budget);
                }
                let gold = l.labels.iter().any(|x| matches_label(&r, x));
                m.positive_rows += usize::from(gold);
                rows.push(Row {
                    id: m.fit_rows,
                    gold,
                    f: ids(&f, &m.vocab),
                });
                m.fit_rows += 1;
            }
            g.insert(key, rows);
        }
        if m.positive_rows == 0 {
            return Err(JointError::EmptyFit);
        }
        m.weights = vec![0; m.vocab.len()];
        for e in 0..EPOCHS {
            for (&(doc, q), rows) in &g {
                for p in rows.iter().filter(|r| r.gold) {
                    let mut n: Vec<_> = rows.iter().filter(|r| !r.gold).collect();
                    n.sort_by_key(|r| {
                        (
                            std::cmp::Reverse(
                                r.f.iter().filter(|x| p.f.binary_search(x).is_ok()).count(),
                            ),
                            r.id,
                        )
                    });
                    let hard: Vec<_> = n.iter().take(NEG / 2).copied().collect();
                    n.sort_by_key(|r| {
                        mix(r.id as u64 ^ (doc as u64) << 32 ^ (e as u64) << 48 ^ u64::from(q))
                    });
                    let mut seen = BTreeSet::new();
                    for x in hard
                        .into_iter()
                        .chain(n)
                        .filter(|r| seen.insert(r.id))
                        .take(NEG)
                    {
                        m.fit_pairs += 1;
                        if score(&m.weights, &p.f) <= score(&m.weights, &x.f) {
                            m.updates += 1;
                            for &i in &p.f {
                                m.weights[i] += 1;
                            }
                            for &i in &x.f {
                                m.weights[i] -= 1;
                            }
                        }
                    }
                }
            }
        }
        if m.fit_pairs == 0 || m.updates == 0 {
            return Err(JointError::EmptyFit);
        }
        Ok(m)
    }
    pub fn rank(
        &self,
        span: &SpanLearner,
        document: usize,
        question: bool,
        text: &str,
    ) -> Result<RankedRelations, JointError> {
        if self.fit_docs.contains(&document) {
            return Err(JointError::SplitCollision);
        }
        let pp = span.propose(text, true).map_err(|_| JointError::Proposal)?;
        let ranks = ranks(&pp);
        let c = compose(text, &pp).map_err(|_| JointError::Proposal)?;
        let mut scored = vec![];
        let mut terms = 0;
        for (id, r) in c.relations.into_iter().enumerate() {
            let Some((f, base)) = feature_rows(text, question, &r, &ranks) else {
                continue;
            };
            let f = ids(&f, &self.vocab);
            terms += f.len();
            scored.push((
                id,
                RankedRelation {
                    score: score(&self.weights, &f),
                    prior: base,
                    candidate: r,
                },
            ));
        }
        let n = scored.len();
        scored.sort_by_key(|(id, r)| (std::cmp::Reverse(r.prior), *id));
        let baseline = scored
            .iter()
            .take(CAP)
            .map(|(_, r)| RankedRelation {
                candidate: r.candidate.clone(),
                score: r.score,
                prior: r.prior,
            })
            .collect();
        scored.sort_by_key(|(id, r)| (std::cmp::Reverse(r.score), std::cmp::Reverse(r.prior), *id));
        let learned = scored.into_iter().take(CAP).map(|(_, r)| r).collect();
        Ok(RankedRelations {
            baseline,
            learned,
            scored: n,
            score_terms: terms,
            composition_budget_exhausted: c.budget_exhausted,
            admissible: false,
        })
    }
    pub fn feature_count(&self) -> usize {
        self.vocab.len()
    }
}

#[cfg(test)]
mod tests {
    use super::super::learned_span::{ByteSpan, SpanLesson};
    use super::*;
    fn span(t: &str, x: &str) -> ByteSpan {
        let start = t.find(x).unwrap();
        ByteSpan {
            start,
            end: start + x.len(),
        }
    }
    fn arr(t: &str, x: &str) -> [usize; 2] {
        let s = span(t, x);
        [s.start, s.end]
    }
    #[test]
    fn native_fit_from_source_and_rank_never_admits() {
        let a = "Ada has twice as many apples as Bea.";
        let b = "Kim has twice as many apples as Lee.";
        let c = "Sam has twice as many apples as Pat.";
        let fit = [SpanLesson {
            document: 1,
            question: false,
            text: a,
            anchors: [
                vec![span(a, "Ada")],
                vec![span(a, "Bea")],
                vec![span(a, "twice")],
                vec![],
            ],
        }];
        let s = SpanLearner::fit(&fit).unwrap();
        let labels = [RelationLabel {
            lhs: arr(b, "Kim"),
            rhs: vec![arr(b, "Lee")],
            factor: Some(ScalarCue {
                evidence: arr(b, "twice"),
                value: "2".to_owned(),
            }),
            offset: None,
        }];
        let j = JointLearner::fit(
            &s,
            &[RelationLesson {
                document: 2,
                question: false,
                text: b,
                labels: &labels,
            }],
        )
        .unwrap();
        let r = j.rank(&s, 3, false, c).unwrap();
        assert!(j.positive_rows > 0 && j.fit_pairs > 0 && !r.admissible && r.scored > 0);
        assert!(r.learned.iter().all(|r| !r.candidate.admissible));
        assert_eq!(
            j.rank(&s, 2, false, b).unwrap_err(),
            JointError::SplitCollision
        );
    }
    #[test]
    fn labels_are_not_an_oracle_for_absent_candidates() {
        let a = "Ada has twice as many apples as Bea.";
        let fit = [SpanLesson {
            document: 1,
            question: false,
            text: a,
            anchors: [
                vec![span(a, "Ada")],
                vec![span(a, "Bea")],
                vec![span(a, "twice")],
                vec![],
            ],
        }];
        let s = SpanLearner::fit(&fit).unwrap();
        let labels = [RelationLabel {
            lhs: [0, 3],
            rhs: vec![],
            factor: None,
            offset: None,
        }];
        assert_eq!(
            JointLearner::fit(
                &s,
                &[RelationLesson {
                    document: 2,
                    question: false,
                    text: a,
                    labels: &labels
                }]
            )
            .unwrap_err(),
            JointError::EmptyFit
        );
    }
}

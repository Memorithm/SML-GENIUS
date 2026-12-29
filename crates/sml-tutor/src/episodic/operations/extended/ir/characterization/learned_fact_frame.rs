//! Research-only ordered fact-frame hypotheses. Source slots are never
//! admitted as facts without an independent semantic/contextual witness.
use super::learned_span::{SpanLearner, SpanProposal};
use serde::{Deserialize, Serialize};
use sml_core::tutor::hash::Digest;
use std::collections::{BTreeMap, BTreeSet};

type Span = [usize; 2];
const RANK_CAPS: [usize; 4] = [6, 8, 8, 8];
const CAP: usize = 12;
const MAX_CANDIDATES: usize = 4096;
const MAX_FIT: usize = 128;
const MAX_NEG: usize = 32;
const MAX_FEATURES: usize = 16384;
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FactFrame {
    pub actor: Option<Span>,
    pub predicate: Span,
    pub quantity: Span,
    pub item: Option<Span>,
}
pub struct FactLesson<'a> {
    pub document: usize,
    pub text: &'a str,
    pub frames: &'a [FactFrame],
}
#[derive(Clone, Debug)]
struct Candidate {
    frame: FactFrame,
    base: i64,
    features: BTreeSet<String>,
}
#[derive(Debug, Serialize)]
pub struct RankedFrame {
    pub frame: FactFrame,
    pub score: i64,
    pub admissible: bool,
}
#[derive(Debug, Serialize)]
pub struct Report {
    pub source_sha256: String,
    pub role_candidates: [Vec<Span>; 4],
    pub candidate_count: usize,
    pub score_terms: usize,
    pub baseline: Vec<RankedFrame>,
    pub learned: Vec<RankedFrame>,
    pub admissible: bool,
}
#[derive(Debug)]
pub struct FactFrameLearner {
    vocab: BTreeMap<String, usize>,
    weights: Vec<i32>,
    pub fit_docs: usize,
    pub fit_labels: usize,
    pub representable: usize,
    pub pairs: usize,
    pub updates: usize,
}
fn span_ok(text: &str, s: Span) -> bool {
    s[0] < s[1] && text.get(s[0]..s[1]).is_some()
}
fn overlap(a: Span, b: Span) -> bool {
    a[0] < b[1] && b[0] < a[1]
}
fn disjoint(f: &FactFrame) -> bool {
    let slots = [f.actor, Some(f.predicate), Some(f.quantity), f.item];
    for i in 0..4 {
        for j in i + 1..4 {
            if let (Some(a), Some(b)) = (slots[i], slots[j]) {
                if overlap(a, b) {
                    return false;
                }
            }
        }
    }
    true
}
fn gap(a: Span, b: Span) -> usize {
    if a[1] <= b[0] {
        b[0] - a[1]
    } else {
        a[0].saturating_sub(b[1])
    }
}
fn order(a: Span, b: Span) -> &'static str {
    if a[1] <= b[0] {
        "before"
    } else if b[1] <= a[0] {
        "after"
    } else {
        "overlap"
    }
}
fn shape(s: &str) -> &'static str {
    if s.chars().any(|c| c.is_ascii_digit()) {
        "number"
    } else if s.chars().next().is_some_and(char::is_uppercase) {
        "capital"
    } else {
        "word"
    }
}
fn role_candidates(text: &str, proposals: &[SpanProposal]) -> [Vec<Span>; 4] {
    std::array::from_fn(|f| {
        let mut seen = BTreeSet::new();
        proposals
            .iter()
            .filter(|x| x.field == f && !x.admissible)
            .map(|x| [x.span.start, x.span.end])
            .filter(|&x| span_ok(text, x) && seen.insert(x))
            .take(RANK_CAPS[f])
            .collect()
    })
}
fn candidate(text: &str, f: FactFrame, ranks: [usize; 4]) -> Candidate {
    let p = &text[f.predicate[0]..f.predicate[1]];
    let q = &text[f.quantity[0]..f.quantity[1]];
    let mut features = BTreeSet::from([
        format!("predicate:{}", p.to_lowercase()),
        format!("quantity_shape:{}", shape(q)),
        format!("quantity_pct:{}", q.contains('%')),
        format!("quantity_money:{}", q.contains('$') || q.contains('€')),
        format!("actor_present:{}", f.actor.is_some()),
        format!("item_present:{}", f.item.is_some()),
        format!("pred_qty_order:{}", order(f.predicate, f.quantity)),
        format!("pred_qty_gap:{}", gap(f.predicate, f.quantity).min(16)),
    ]);
    for (i, &r) in ranks.iter().enumerate() {
        features.insert(format!("rank{i}:{}", r.min(8)));
    }
    if let Some(a) = f.actor {
        let text_a = &text[a[0]..a[1]];
        features.insert(format!("actor_shape:{}", shape(text_a)));
        features.insert(format!("actor_pred_order:{}", order(a, f.predicate)));
        features.insert(format!("actor_pred_gap:{}", gap(a, f.predicate).min(16)));
        features.insert(format!("actor_qty_order:{}", order(a, f.quantity)));
    }
    if let Some(i) = f.item {
        features.insert(format!("qty_item_order:{}", order(f.quantity, i)));
        features.insert(format!("qty_item_gap:{}", gap(f.quantity, i).min(16)));
        features.insert(format!("pred_item_order:{}", order(f.predicate, i)));
        features.insert(format!("item_shape:{}", shape(&text[i[0]..i[1]])));
    }
    let lo = f.predicate[1].min(f.quantity[1]);
    let hi = f.predicate[0].max(f.quantity[0]);
    if lo <= hi {
        let mid = &text[lo..hi];
        features.insert(format!("intervening_comma:{}", mid.contains(',')));
        features.insert(format!(
            "intervening_stop:{}",
            mid.contains('.') || mid.contains(';')
        ));
    }
    let prefix = &text[..f.predicate[0]];
    features.insert(format!(
        "existential:{}",
        prefix
            .split_whitespace()
            .last()
            .is_some_and(|x| x.eq_ignore_ascii_case("there"))
    ));
    let rank_sum = ranks.iter().sum::<usize>();
    let base = -(rank_sum as i64) * 8
        - gap(f.predicate, f.quantity).min(32) as i64
        - f.item.map_or(0, |i| gap(f.quantity, i).min(32)) as i64
        - f.actor.map_or(0, |a| gap(a, f.predicate).min(32)) as i64;
    Candidate {
        frame: f,
        base,
        features,
    }
}
fn candidates(
    m: &SpanLearner,
    text: &str,
) -> Result<([Vec<Span>; 4], Vec<Candidate>), &'static str> {
    if text.len() > 16384 {
        return Err("source budget");
    }
    let proposals = m.propose(text, true).map_err(|_| "span refused")?;
    let roles = role_candidates(text, &proposals);
    let mut out = vec![];
    let actors: Vec<_> = std::iter::once(None)
        .chain(roles[0].iter().copied().map(Some))
        .collect();
    let items: Vec<_> = std::iter::once(None)
        .chain(roles[3].iter().copied().map(Some))
        .collect();
    for (q, &quantity) in roles[2].iter().enumerate() {
        for (p, &predicate) in roles[1].iter().enumerate() {
            for (a, &actor) in actors.iter().enumerate() {
                for (i, &item) in items.iter().enumerate() {
                    let f = FactFrame {
                        actor,
                        predicate,
                        quantity,
                        item,
                    };
                    if !disjoint(&f) {
                        continue;
                    }
                    // Unknown is an option, not a negative semantic fact.
                    let ranks = [
                        if a == 0 { 4 } else { a },
                        p + 1,
                        q + 1,
                        if i == 0 { 4 } else { i },
                    ];
                    if out.len() >= MAX_CANDIDATES {
                        return Err("composition budget");
                    }
                    out.push(candidate(text, f, ranks));
                }
            }
        }
    }
    Ok((roles, out))
}
fn encode(vocab: &BTreeMap<String, usize>, c: &Candidate) -> Vec<usize> {
    c.features
        .iter()
        .filter_map(|x| vocab.get(x).copied())
        .collect()
}
fn score(w: &[i32], ids: &[usize]) -> i64 {
    ids.iter().map(|&i| i64::from(w[i])).sum()
}
impl FactFrameLearner {
    /// Fit only annotated role tuples. An unlabeled quantity never becomes a
    /// negative truth claim; alternatives are ranking contrasts for labeled
    /// quantities only.
    pub fn fit(m: &SpanLearner, lessons: &[FactLesson<'_>]) -> Result<Self, &'static str> {
        if lessons.is_empty() || lessons.len() > MAX_FIT {
            return Err("fit budget");
        }
        let mut vocab = BTreeMap::new();
        let mut pairs = vec![];
        let mut labels = 0;
        let mut representable = 0;
        let mut seen = BTreeSet::new();
        for l in lessons {
            if !seen.insert(l.document) {
                return Err("duplicate fit document");
            }
            let gold: BTreeSet<_> = l.frames.iter().cloned().collect();
            for f in &gold {
                if !disjoint(f)
                    || [f.actor, Some(f.predicate), Some(f.quantity), f.item]
                        .into_iter()
                        .flatten()
                        .any(|s| !span_ok(l.text, s))
                {
                    return Err("invalid source frame");
                }
            }
            labels += gold.len();
            let (_, cs) = candidates(m, l.text)?;
            for f in &gold {
                let Some(pos) = cs.iter().find(|x| &x.frame == f) else {
                    continue;
                };
                representable += 1;
                let mut neg: Vec<_> = cs
                    .iter()
                    .filter(|x| x.frame.quantity == f.quantity && !gold.contains(&x.frame))
                    .collect();
                neg.sort_by(|a, b| b.base.cmp(&a.base).then_with(|| a.frame.cmp(&b.frame)));
                for n in neg.into_iter().take(MAX_NEG) {
                    for x in pos.features.iter().chain(&n.features) {
                        let k = vocab.len();
                        vocab.entry(x.clone()).or_insert(k);
                        if vocab.len() > MAX_FEATURES {
                            return Err("feature budget");
                        }
                    }
                    pairs.push((encode(&vocab, pos), encode(&vocab, n)));
                }
            }
        }
        if pairs.is_empty() {
            return Err("no representable fit pairs");
        }
        let mut weights = vec![0i32; vocab.len()];
        let mut updates = 0;
        for _ in 0..8 {
            for (p, n) in &pairs {
                if score(&weights, p) <= score(&weights, n) {
                    for &i in p {
                        weights[i] += 1;
                    }
                    for &i in n {
                        weights[i] -= 1;
                    }
                    updates += 1;
                }
            }
        }
        Ok(Self {
            vocab,
            weights,
            fit_docs: lessons.len(),
            fit_labels: labels,
            representable,
            pairs: pairs.len(),
            updates,
        })
    }
    pub fn rank(&self, m: &SpanLearner, text: &str) -> Result<Report, &'static str> {
        let (role_candidates, cs) = candidates(m, text)?;
        let mut groups: BTreeMap<Span, Vec<(&Candidate, i64)>> = BTreeMap::new();
        let mut terms = 0;
        for c in &cs {
            let ids = encode(&self.vocab, c);
            terms += ids.len();
            groups
                .entry(c.frame.quantity)
                .or_default()
                .push((c, score(&self.weights, &ids)));
        }
        let mut baseline = vec![];
        let mut learned = vec![];
        for (_, mut rows) in groups {
            rows.sort_by(|(a, _), (b, _)| b.base.cmp(&a.base).then_with(|| a.frame.cmp(&b.frame)));
            baseline.extend(rows.iter().take(CAP).map(|(c, _)| RankedFrame {
                frame: c.frame.clone(),
                score: c.base,
                admissible: false,
            }));
            rows.sort_by(|(a, x), (b, y)| {
                y.cmp(x)
                    .then_with(|| b.base.cmp(&a.base))
                    .then_with(|| a.frame.cmp(&b.frame))
            });
            learned.extend(rows.iter().take(CAP).map(|(c, s)| RankedFrame {
                frame: c.frame.clone(),
                score: *s,
                admissible: false,
            }));
        }
        Ok(Report {
            source_sha256: Digest::of(text.as_bytes()).to_hex(),
            role_candidates,
            candidate_count: cs.len(),
            score_terms: terms,
            baseline,
            learned,
            admissible: false,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::super::learned_span::{ByteSpan, SpanLesson};
    use super::*;
    #[test]
    fn ordered_quantity_binding_and_budget() {
        let text = "Ada has 6 washers and 3 bolts.";
        let s = |a, b| ByteSpan { start: a, end: b };
        let anchors = [
            vec![s(0, 3)],
            vec![s(4, 7)],
            vec![s(8, 9), s(22, 23)],
            vec![s(10, 17), s(24, 29)],
        ];
        let span = SpanLearner::fit(&[SpanLesson {
            document: 1,
            question: false,
            text,
            anchors,
        }])
        .unwrap();
        let gold = [FactFrame {
            actor: Some([0, 3]),
            predicate: [4, 7],
            quantity: [8, 9],
            item: Some([10, 17]),
        }];
        let j = FactFrameLearner::fit(
            &span,
            &[FactLesson {
                document: 1,
                text,
                frames: &gold,
            }],
        )
        .unwrap();
        let r = j.rank(&span, text).unwrap();
        assert!(r.candidate_count <= MAX_CANDIDATES && !r.admissible);
        assert!(r
            .learned
            .iter()
            .any(|x| x.frame == gold[0] && !x.admissible));
    }
}

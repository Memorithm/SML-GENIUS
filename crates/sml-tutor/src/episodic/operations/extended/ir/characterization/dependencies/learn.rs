//! Two independent learned projections. The local relation never gets the
//! question, answer, numeric value or an absolute token index as a feature.
use super::{observe, Edge, Kind, Observation, Refusal, Source, Span};
use crate::episodic::text::{self, Token};
use serde::Deserialize;
use sml_core::tutor::hash::Digest;
use std::collections::{BTreeMap, BTreeSet};

type Weights = [i64; 4];
const PASSES: usize = 12;
const MAX_ROWS: usize = 4096;

#[derive(Debug)]
pub struct Model {
    pub(super) training: String,
    pub(super) id: String,
    weights: BTreeMap<String, Weights>,
    effects: BTreeMap<String, BTreeSet<Edge>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Lesson {
    passage: String,
    // Observed start and exclusive end, structural link, optional movement.
    labels: Vec<(usize, usize, Kind, Option<Edge>)>,
}

pub(super) struct Local {
    pub number: Span,
    pub head: Option<Span>,
    pub predicate: Option<Span>,
    pub sentence: usize,
    pub repeated: Option<Span>,
    features: Vec<String>,
}

fn word(t: &Token) -> Option<&str> {
    (t.lower.len() <= 64 && !t.capital && t.lower.chars().all(char::is_alphabetic))
        .then_some(t.lower.as_str())
}
fn at(t: &Token) -> Span {
    Span {
        source: Source::Passage,
        start: t.lo,
        end: t.hi,
    }
}
fn local(
    p: &str,
    observed: &[Observation],
    sentences: &[(usize, usize)],
) -> Result<Vec<Local>, Refusal> {
    let toks = text::tokenize(p);
    let mut out = vec![];
    let mut previous_head: Option<&Token> = None;
    for (i, o) in observed.iter().enumerate() {
        let sid = o.sentence.ok_or(Refusal::Unsupported)?;
        let (lo, hi) = sentences[sid];
        let n = o.number;
        let prev = i.checked_sub(1).map(|j| &observed[j].number);
        let next = observed.get(i + 1).map(|x| &x.number);
        let left = prev.map_or(lo, |s| s.end.max(lo));
        let right = next.map_or(hi, |s| s.start.min(hi));
        if left > n.start || n.end > right || n.source != Source::Passage {
            return Err(Refusal::Source);
        }
        let window = |a, b| {
            let from = toks.partition_point(|t| t.lo < a);
            let to = toks.partition_point(|t| t.hi <= b);
            toks.get(from..to).ok_or(Refusal::Source)
        };
        let before = window(left, n.start)?;
        let after = window(n.end, right)?;
        // Crossing a sentence boundary requires a second, explicit mention
        // of the group. Record the bridging word, not its vocabulary.
        let repeated = previous_head
            .filter(|_| left == lo)
            .and_then(|h| before.iter().find(|t| t.lemma == h.lemma).map(at));
        previous_head = after.first();
        let mut f = vec!["bias".to_owned()];
        for (flag, key) in [
            (left > lo, "prior-here"),
            (repeated.is_some(), "repeated-group"),
            (before.is_empty(), "bare-left"),
            (after.is_empty(), "bare-right"),
            (right < hi, "next-here"),
            (before.len() == 2, "gap-two"),
            (before.len() == 1, "gap-one"),
            (before.iter().any(|t| t.capital), "named"),
        ] {
            if flag {
                f.push(key.to_owned());
            }
        }
        for (side, words) in [
            ('l', [before.last(), before.iter().rev().nth(1)]),
            ('r', [after.first(), after.get(1)]),
        ] {
            for (j, w) in words.into_iter().enumerate() {
                if let Some(w) = w.and_then(word) {
                    f.push(format!("{side}{j}:{w}"));
                }
            }
        }
        out.push(Local {
            number: n,
            head: after.first().map(at),
            predicate: before.last().filter(|t| word(t).is_some()).map(at),
            sentence: sid,
            repeated,
            features: f,
        });
    }
    Ok(out)
}

pub(super) fn observe_links(q: &str, p: &str) -> Result<Vec<Local>, Refusal> {
    super::super::super::source_bounds(q, p).map_err(|_| Refusal::Source)?;
    let sentences = text::prose_sentences(p);
    let (_, obs, unknown) = observe::extract_in(q, p, Some(&sentences))?;
    if !unknown.is_empty() {
        return Err(Refusal::Source);
    }
    if obs.is_empty() {
        return Err(Refusal::Missing);
    }
    // Validate the source partition before comparing neighboring offsets.
    if obs.iter().any(|o| o.number.source != Source::Passage) {
        return Err(Refusal::Unsupported);
    }
    local(p, &obs, &sentences)
}

fn votes(coeff: &BTreeMap<String, Weights>, x: &Local) -> Weights {
    let mut sums = [0; 4];
    for w in x.features.iter().filter_map(|k| coeff.get(k)) {
        for (a, b) in sums.iter_mut().zip(w) {
            *a += b;
        }
    }
    sums
}

impl Model {
    pub fn fit(training: &str) -> Result<Self, Refusal> {
        if training.len() > 1 << 20 {
            return Err(Refusal::Budget);
        }
        let mut rows = vec![];
        let mut effects: BTreeMap<String, BTreeSet<Edge>> = BTreeMap::new();
        let mut seen = BTreeSet::new();
        let mut classes = BTreeSet::new();
        for line in training.lines() {
            let Lesson { passage, labels } =
                serde_json::from_str(line).map_err(|_| Refusal::Source)?;
            let spans = observe_links("Stock?", &passage)?;
            if spans.len() != labels.len() {
                return Err(Refusal::Source);
            }
            if rows.len() + labels.len() > MAX_ROWS {
                return Err(Refusal::Budget);
            }
            for (x, (a, b, kind, effect)) in spans.into_iter().zip(labels) {
                if (a, b) != (x.number.start, x.number.end) {
                    return Err(Refusal::Source);
                }
                if let Some(e) = effect {
                    if !matches!(e, Edge::Opening | Edge::Inflow | Edge::Outflow) {
                        return Err(Refusal::Unsupported);
                    }
                    let t = x.predicate.ok_or(Refusal::Source)?;
                    effects
                        .entry(passage[t.start..t.end].to_lowercase())
                        .or_default()
                        .insert(e);
                }
                classes.insert(kind as usize);
                rows.push((x, kind as usize));
            }
            if !seen.insert(passage) {
                return Err(Refusal::Conflict);
            }
        }
        if classes.len() != Kind::ALL.len() {
            return Err(Refusal::Untrained);
        }
        let mut current = BTreeMap::<String, Weights>::new();
        let mut weights = BTreeMap::<String, Weights>::new();
        // Sparse exact averaging: an update at t participates in all states
        // from t to the last example. <=49152 updates and <=13 keys per row.
        let mut remaining = (PASSES * rows.len()) as i64;
        for _ in 0..PASSES {
            for (x, label) in &rows {
                let s = votes(&current, x);
                let rival = (0..4).filter(|k| k != label).max_by_key(|i| s[*i]).unwrap();
                if s[*label] <= s[rival] {
                    for key in &x.features {
                        for (k, v) in [(*label, 1), (rival, -1)] {
                            current.entry(key.clone()).or_default()[k] += v;
                            weights.entry(key.clone()).or_default()[k] += v * remaining;
                        }
                    }
                }
                remaining -= 1;
            }
        }
        let image =
            serde_json::to_vec(&("sml.astra.dependencies.v1", Kind::ALL, &weights, &effects))
                .map_err(|_| Refusal::Source)?;
        Ok(Self {
            training: Digest::of(training.as_bytes()).to_hex(),
            id: Digest::of(&image).to_hex(),
            weights,
            effects,
        })
    }
    pub(super) fn predict(&self, x: &Local, p: &str) -> (Weights, Option<Kind>, Option<Edge>) {
        let s = votes(&self.weights, x);
        let max = s.iter().max().unwrap();
        let mut top = Kind::ALL.into_iter().filter(|a| s[*a as usize] == *max);
        let best = top.next().filter(|_| top.next().is_none());
        let edge = x
            .predicate
            .and_then(|t| self.effects.get(&p[t.start..t.end].to_lowercase()))
            .filter(|set| set.len() == 1)
            .and_then(|set| set.first().copied());
        (s, best, edge)
    }
}

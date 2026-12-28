//! Sovereign analogical program memory. Preserves expression shape, not the
//! source values or a stored answer. All new operands are exact source spans.
use super::super::Source;
use super::{
    grounded_problem::{inventory, GroundedScalar, ScalarInventory},
    grounded_program::{GroundedProgram, Op, ProgramCertificate, ProgramNode},
    synthesis::WeakDocument,
};
use crate::episodic::text::{tokenize, Token};
use serde::Serialize;
use sml_core::tutor::hash::Digest;
use std::collections::{BTreeMap, BTreeSet};
const MAX_TEMPLATES: usize = 4096;
const MAX_SLOTS: usize = 32;
const RETRIEVE: usize = 40;
const ALIGN: usize = 4;
const MAX_PROPOSALS: usize = 20;
#[derive(Clone, Debug)]
enum TNode {
    Slot(usize),
    Binary { op: Op, left: usize, right: usize },
    Neg(usize),
}
#[derive(Clone, Debug)]
struct Context {
    words: BTreeSet<String>,
    directional: BTreeSet<String>,
    dimension: Option<String>,
}
#[derive(Debug)]
struct SourceView {
    scalars: Vec<GroundedScalar>,
    contexts: Vec<Context>,
    fingerprint: BTreeSet<String>,
}
#[derive(Debug)]
struct Template {
    identity: String,
    nodes: Vec<TNode>,
    root: usize,
    contexts: Vec<Context>,
    used: Vec<usize>,
    fingerprint: BTreeSet<String>,
    vector: BTreeMap<String, f64>,
}
#[derive(Debug, Serialize)]
pub struct MemoryReceipt {
    pub offered: usize,
    pub retained: usize,
    pub unique_fingerprints: usize,
    pub unsupported: usize,
}
#[derive(Debug)]
pub struct AnalogyMemory {
    templates: Vec<Template>,
    idf: BTreeMap<String, f64>,
    pub receipt: MemoryReceipt,
    role_aware: bool,
}
#[derive(Debug, Serialize)]
pub struct AnalogicalProposal {
    pub program: GroundedProgram,
    pub certificate: ProgramCertificate,
    pub template_sha256: String,
    pub score: f64,
}
#[derive(Debug, Serialize)]
pub struct AnalogyBatch {
    pub proposals: Vec<AnalogicalProposal>,
    pub templates_compared: usize,
    pub alignments_examined: usize,
    pub refused: usize,
    pub admissible: bool,
}
fn mask(t: &Token, role_aware: bool) -> String {
    if t.lower.chars().any(char::is_numeric) || crate::episodic::quantity::small(&t.lower).is_some()
    {
        "NUM".to_owned()
    } else if t.capital
        && !(role_aware
            && matches!(
                t.lower.as_str(),
                "each"
                    | "after"
                    | "before"
                    | "then"
                    | "initially"
                    | "finally"
                    | "now"
                    | "first"
                    | "more"
                    | "fewer"
                    | "less"
                    | "per"
                    | "remaining"
                    | "chaque"
                    | "avant"
                    | "après"
                    | "puis"
                    | "ensuite"
                    | "maintenant"
            ))
    {
        "NAME".to_owned()
    } else {
        t.lower.clone()
    }
}
fn view(q: &str, p: &str, s: &ScalarInventory, role_aware: bool) -> Option<SourceView> {
    let qt = tokenize(q);
    let pt = tokenize(p);
    let mut tokens: Vec<_> = pt.iter().chain(&qt).map(|t| mask(t, role_aware)).collect();
    if tokens.len() > 2048 {
        return None;
    }
    let mut fp = BTreeSet::new();
    for n in 1..=3 {
        for win in tokens.windows(n) {
            fp.insert(format!("{n}:{}", win.join(" ")));
        }
    }
    tokens.clear();
    for t in &qt {
        let w = mask(t, role_aware);
        if w.len() > 2 && w != "NUM" && w != "NAME" {
            fp.insert(format!("q:{w}"));
        }
    }
    let mut scalars = vec![];
    let mut contexts = vec![];
    for c in &s.candidates {
        let Some(scalar) = c.candidate else { continue };
        if scalars.len() >= MAX_SLOTS {
            return None;
        }
        let span = c.observation.number;
        let ts = if span.source == Source::Question {
            &qt
        } else {
            &pt
        };
        let mut words = BTreeSet::new();
        let mut directional = BTreeSet::new();
        if let Some(first) = ts.iter().position(|t| t.lo < span.end && t.hi > span.start) {
            let last = ts
                .iter()
                .rposition(|t| t.lo < span.end && t.hi > span.start)
                .unwrap_or(first);
            for skip in 1..=4 {
                if let Some(j) = first.checked_sub(skip) {
                    let w = mask(&ts[j], role_aware);
                    if w != "NUM" && w != "NAME" {
                        words.insert(w.clone());
                        directional.insert(format!("l{skip}:{w}"));
                    }
                }
                if let Some(t) = ts.get(last + skip) {
                    let w = mask(t, role_aware);
                    if w != "NUM" && w != "NAME" {
                        words.insert(w.clone());
                        directional.insert(format!("r{skip}:{w}"));
                    }
                }
            }
        }
        scalars.push(scalar);
        contexts.push(Context {
            words,
            directional,
            dimension: c.dimension.clone(),
        });
    }
    Some(SourceView {
        scalars,
        contexts,
        fingerprint: fp,
    })
}
fn vector(fp: &BTreeSet<String>, idf: &BTreeMap<String, f64>) -> BTreeMap<String, f64> {
    let mut out: BTreeMap<_, _> = fp
        .iter()
        .filter_map(|f| idf.get(f).map(|w| (f.clone(), *w)))
        .collect();
    let norm = out.values().map(|w| w * w).sum::<f64>().sqrt();
    if norm > 0.0 {
        for x in out.values_mut() {
            *x /= norm;
        }
    }
    out
}
pub fn train(documents: &[WeakDocument]) -> AnalogyMemory {
    train_internal(documents, false)
}
/// Experimental comparison: preserve discourse markers and retain an independent
/// nonmonotone alignment lane. Neither lane certifies source roles.
pub fn train_role_aware(documents: &[WeakDocument]) -> AnalogyMemory {
    train_internal(documents, true)
}
fn train_internal(documents: &[WeakDocument], role_aware: bool) -> AnalogyMemory {
    let mut templates = vec![];
    let mut df = BTreeMap::<String, usize>::new();
    let mut unique = BTreeSet::new();
    let mut refused = 0;
    for d in documents.iter().take(MAX_TEMPLATES) {
        let Ok(cert) = d.program.solve(&d.question, &d.passage) else {
            refused += 1;
            continue;
        };
        if d.program.verify(&d.question, &d.passage, &cert).is_err() {
            refused += 1;
            continue;
        }
        let Some(v) = inventory(&d.question, &d.passage)
            .ok()
            .and_then(|s| view(&d.question, &d.passage, &s, role_aware))
        else {
            refused += 1;
            continue;
        };
        let mut nodes = vec![];
        let mut used = BTreeSet::new();
        let mut valid = true;
        for n in &d.program.nodes {
            match *n {
                ProgramNode::Source { scalar } => {
                    let mut choices = v.scalars.iter().enumerate().filter(|(_, x)| **x == scalar);
                    let first = choices.next().map(|(i, _)| i);
                    if let Some(i) = first.filter(|_| choices.next().is_none()) {
                        used.insert(i);
                        nodes.push(TNode::Slot(i));
                    } else {
                        valid = false;
                        break;
                    }
                }
                ProgramNode::Binary { op, left, right } => {
                    nodes.push(TNode::Binary { op, left, right })
                }
                ProgramNode::Neg { input } => nodes.push(TNode::Neg(input)),
            }
        }
        if !valid || used.is_empty() {
            refused += 1;
            continue;
        }
        for f in &v.fingerprint {
            *df.entry(f.clone()).or_default() += 1
        }
        unique.insert(v.fingerprint.clone());
        let id = Digest::of(
            format!(
                "{}\n{}",
                Digest::of(d.question.as_bytes()).to_hex(),
                Digest::of(d.passage.as_bytes()).to_hex()
            )
            .as_bytes(),
        )
        .to_hex();
        templates.push(Template {
            identity: id,
            nodes,
            root: d.program.root,
            contexts: v.contexts,
            used: used.into_iter().collect(),
            fingerprint: v.fingerprint,
            vector: BTreeMap::new(),
        });
    }
    let n = templates.len();
    let idf: BTreeMap<_, _> = df
        .into_iter()
        .map(|(f, c)| (f, ((n + 1) as f64 / (c + 1) as f64).ln() + 1.0))
        .collect();
    for t in &mut templates {
        t.vector = vector(&t.fingerprint, &idf);
    }
    let receipt = MemoryReceipt {
        offered: documents.len(),
        retained: n,
        unique_fingerprints: unique.len(),
        unsupported: refused + documents.len().saturating_sub(MAX_TEMPLATES),
    };
    AnalogyMemory {
        templates,
        idf,
        receipt,
        role_aware,
    }
}
fn jac(a: &BTreeSet<String>, b: &BTreeSet<String>) -> f64 {
    a.intersection(b).count() as f64 / a.union(b).count().max(1) as f64
}
fn affinity(a: &Context, b: &Context, i: usize, j: usize, n: usize, m: usize) -> f64 {
    jac(&a.words, &b.words)
        + 0.5 * jac(&a.directional, &b.directional)
        + (if a.dimension == b.dimension { 0.2 } else { 0.0 })
        - 0.3
            * (i as f64 / n.saturating_sub(1).max(1) as f64
                - j as f64 / m.saturating_sub(1).max(1) as f64)
                .abs()
}
fn align(t: &Template, v: &SourceView) -> Vec<(f64, Vec<usize>)> {
    let n = t.contexts.len();
    let m = v.contexts.len();
    if t.used.len() > m {
        return vec![];
    }
    let mut states = vec![(0.0, Vec::<usize>::new())];
    for (k, &i) in t.used.iter().enumerate() {
        let mut next = vec![];
        for (score, path) in states {
            let lo = path.last().map_or(0, |j| j + 1);
            let hi = m - (t.used.len() - k - 1);
            for (j, context) in v.contexts.iter().enumerate().take(hi).skip(lo) {
                let mut p = path.clone();
                p.push(j);
                next.push((score + affinity(&t.contexts[i], context, i, j, n, m), p));
            }
        }
        next.sort_by(|(a, x), (b, y)| b.total_cmp(a).then_with(|| x.cmp(y)));
        next.truncate(8);
        states = next;
    }
    states.truncate(ALIGN);
    states
        .into_iter()
        .map(|(s, p)| (s / t.used.len() as f64, p))
        .collect()
}
/// Beam over injective but not necessarily increasing bindings. Both the
/// identity of each occurrence and the template's operator order survive.
fn align_reordered(t: &Template, v: &SourceView) -> Vec<(f64, Vec<usize>)> {
    let n = t.contexts.len();
    let m = v.contexts.len();
    if t.used.len() > m {
        return vec![];
    }
    let mut states = vec![(0.0, Vec::<usize>::new())];
    for &i in &t.used {
        let mut next = vec![];
        for (score, path) in states {
            for (j, context) in v.contexts.iter().enumerate() {
                if path.contains(&j) {
                    continue;
                }
                let mut candidate = path.clone();
                candidate.push(j);
                next.push((
                    score + affinity(&t.contexts[i], context, i, j, n, m),
                    candidate,
                ));
            }
        }
        next.sort_by(|(a, x), (b, y)| b.total_cmp(a).then_with(|| x.cmp(y)));
        next.truncate(8);
        states = next;
    }
    states
        .into_iter()
        .filter(|(_, path)| path.windows(2).any(|w| w[0] > w[1]))
        .take(ALIGN)
        .map(|(score, path)| (score / t.used.len() as f64, path))
        .collect()
}
fn align_lanes(t: &Template, v: &SourceView, role_aware: bool) -> Vec<(f64, Vec<usize>)> {
    let old = align(t, v);
    if !role_aware {
        return old;
    }
    let reorder = align_reordered(t, v);
    if reorder.is_empty() {
        return old;
    }
    let mut mixed = vec![];
    for i in 0..ALIGN {
        if let Some(x) = old.get(i) {
            mixed.push(x.clone());
        }
        if mixed.len() == ALIGN {
            break;
        }
        if let Some(x) = reorder.get(i) {
            mixed.push(x.clone());
        }
        if mixed.len() == ALIGN {
            break;
        }
    }
    mixed
}
impl AnalogyMemory {
    pub fn propose(&self, q: &str, p: &str) -> AnalogyBatch {
        let mut out = AnalogyBatch {
            proposals: vec![],
            templates_compared: 0,
            alignments_examined: 0,
            refused: 0,
            admissible: false,
        };
        let Some((source, v)) = inventory(q, p)
            .ok()
            .and_then(|s| view(q, p, &s, self.role_aware).map(|v| (s, v)))
        else {
            return out;
        };
        let qv = vector(&v.fingerprint, &self.idf);
        let mut sc = vec![];
        for t in &self.templates {
            if t.used.len() > v.scalars.len() {
                continue;
            }
            out.templates_compared += 1;
            let sim = qv
                .iter()
                .map(|(f, w)| t.vector.get(f).copied().unwrap_or(0.0) * w)
                .sum::<f64>();
            sc.push((sim, t));
        }
        sc.sort_by(|(a, x), (b, y)| b.total_cmp(a).then_with(|| x.identity.cmp(&y.identity)));
        let mut proposals = BTreeMap::<String, AnalogicalProposal>::new();
        for (sim, t) in sc.into_iter().take(RETRIEVE) {
            for (score, path) in align_lanes(t, &v, self.role_aware) {
                out.alignments_examined += 1;
                let mapping: BTreeMap<_, _> = t.used.iter().copied().zip(path).collect();
                let nodes = t
                    .nodes
                    .iter()
                    .map(|n| match n {
                        TNode::Slot(i) => ProgramNode::Source {
                            scalar: v.scalars[mapping[i]],
                        },
                        TNode::Binary { op, left, right } => ProgramNode::Binary {
                            op: *op,
                            left: *left,
                            right: *right,
                        },
                        TNode::Neg(i) => ProgramNode::Neg { input: *i },
                    })
                    .collect();
                let program = GroundedProgram {
                    french: source.french,
                    nodes,
                    root: t.root,
                };
                let Ok(certificate) = program.solve(q, p).and_then(|c| {
                    program.verify(q, p, &c)?;
                    Ok(c)
                }) else {
                    out.refused += 1;
                    continue;
                };
                let score = sim + 0.14 * score;
                let id = certificate.program_sha256.clone();
                let result = AnalogicalProposal {
                    program,
                    certificate,
                    template_sha256: t.identity.clone(),
                    score,
                };
                if proposals.get(&id).is_none_or(|old| score > old.score) {
                    proposals.insert(id, result);
                }
            }
        }
        let mut values: Vec<_> = proposals.into_values().collect();
        values.sort_by(|a, b| {
            b.score.total_cmp(&a.score).then_with(|| {
                a.certificate
                    .program_sha256
                    .cmp(&b.certificate.program_sha256)
            })
        });
        values.truncate(MAX_PROPOSALS);
        out.proposals = values;
        out
    }
}

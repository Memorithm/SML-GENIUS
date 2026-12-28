//! Learns to order grounded expression proposals from weak TRAIN paths.
//! Features are source positions, candidate dimensions, lexical roles and
//! expression structure. The answer value never enters a feature.
use super::super::super::Span;
use super::super::{
    grounded_problem::{inventory, GroundedScalar, ScalarInventory},
    grounded_program::{GroundedProgram, Op, ProgramNode},
};
use super::{numeric_source, Expr, MAX_DEPTH, MAX_INPUTS};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap};
const MAX_TRAIN_CANDIDATES: usize = 750_000;
#[derive(Debug, Default, Serialize)]
pub struct TrainingReceipt {
    pub offered: usize,
    pub accepted_documents: usize,
    pub states: usize,
    pub candidates: usize,
    pub features: usize,
    pub updates: usize,
    pub budget_exhausted: bool,
}
#[derive(Debug)]
pub struct ActionModel {
    weights: BTreeMap<String, i64>,
    lexical: bool,
    pub receipt: TrainingReceipt,
}
fn op_name(op: Op) -> &'static str {
    match op {
        Op::Add => "add",
        Op::Sub => "sub",
        Op::Mul => "mul",
        Op::Div => "div",
    }
}
fn root(x: &Expr) -> &'static str {
    x.children().map_or("source", |(op, _, _)| op_name(op))
}
fn term(q: &str, p: &str, s: Option<Span>) -> Option<String> {
    s.and_then(|x| x.text(q, p).ok())
        .map(str::to_lowercase)
        .map(|w| {
            if w.chars().any(char::is_numeric) {
                "NUM".to_owned()
            } else {
                w
            }
        })
        .filter(|x| x.len() <= 64)
}
fn masked(w: &str) -> String {
    if w.chars().any(char::is_numeric) {
        "NUM".to_owned()
    } else {
        w.to_lowercase()
    }
}
pub(super) struct LexicalContext {
    windows: Vec<Vec<(i32, String)>>,
    goal: BTreeSet<String>,
}
impl LexicalContext {
    fn build(q: &str, p: &str, source: &ScalarInventory) -> Self {
        let qt = crate::episodic::text::tokenize(q);
        let pt = crate::episodic::text::tokenize(p);
        let goal = qt
            .iter()
            .map(|t| masked(&t.lower))
            .filter(|w| w.len() > 2 && w != "NUM")
            .collect();
        let windows = source
            .candidates
            .iter()
            .map(|c| {
                let s = c.observation.number;
                let tokens = if s.source == super::super::super::Source::Question {
                    &qt
                } else {
                    &pt
                };
                let mut w = vec![];
                if let Some(first) = tokens.iter().position(|t| t.lo < s.end && t.hi > s.start) {
                    let last = tokens
                        .iter()
                        .rposition(|t| t.lo < s.end && t.hi > s.start)
                        .unwrap_or(first);
                    for skip in 1..=4 {
                        if let Some(i) = first.checked_sub(skip) {
                            w.push((-(skip as i32), masked(&tokens[i].lower)));
                        }
                        if let Some(t) = tokens.get(last + skip) {
                            w.push((skip as i32, masked(&t.lower)));
                        }
                    }
                }
                w
            })
            .collect();
        Self { windows, goal }
    }
}
fn features(
    q: &str,
    p: &str,
    x: &Expr,
    ids: &[usize],
    source: &ScalarInventory,
    context: Option<&LexicalContext>,
) -> Vec<String> {
    let mut f = BTreeSet::new();
    let Some((op, a, b)) = x.children() else {
        return vec![];
    };
    let op = op_name(op);
    let mut al = BTreeSet::new();
    let mut bl = BTreeSet::new();
    a.collect(&mut al);
    b.collect(&mut bl);
    f.insert(format!("op:{op}"));
    f.insert(format!(
        "shape:{op}:{}:{}:{}:{}",
        root(a),
        root(b),
        al.len(),
        bl.len()
    ));
    f.insert(format!("size:{op}:{}", x.size()));
    f.insert(format!("overlap:{op}:{}", al.intersection(&bl).count()));
    if let (Some(&i), Some(&j)) = (al.first(), bl.first()) {
        f.insert(format!("dist:{op}:{}", i.abs_diff(j).min(8)));
        f.insert(format!("order:{op}:{}", i.cmp(&j) as i8));
    }
    let goal_item = term(q, p, source.target.item);
    let goal_owner = term(q, p, source.target.owner);
    let mut subjects = [BTreeSet::new(), BTreeSet::new()];
    let mut items = [BTreeSet::new(), BTreeSet::new()];
    let mut sentences = [BTreeSet::new(), BTreeSet::new()];
    for (side, ls) in [&al, &bl].into_iter().enumerate() {
        for &i in ls {
            let c = &source.candidates[ids[i]];
            let o = &c.observation;
            let label = if side == 0 { "l" } else { "r" };
            if let Some(ctx) = context {
                let win = &ctx.windows[ids[i]];
                for (offset, word) in win {
                    f.insert(format!("{op}:{label}:context:{offset}:{word}"));
                }
                f.insert(format!(
                    "{op}:{label}:query_overlap:{}",
                    win.iter()
                        .filter(|(_, w)| ctx.goal.contains(w))
                        .count()
                        .min(5)
                ));
            }
            f.insert(format!("{op}:{label}:position:{}", i.min(12)));
            f.insert(format!(
                "{op}:{label}:dim:{}",
                c.dimension.as_deref().unwrap_or("unknown")
            ));
            f.insert(format!(
                "{op}:{label}:flags:{}:{}:{}",
                o.ratio, o.percent, o.spelled
            ));
            if let Some(t) = term(q, p, o.predicate) {
                f.insert(format!("{op}:{label}:predicate:{t}"));
            }
            if let Some(t) = term(q, p, o.connector) {
                f.insert(format!("{op}:{label}:connector:{t}"));
            }
            if let Some(t) = term(q, p, o.item) {
                f.insert(format!("{op}:{label}:item:{t}"));
                f.insert(format!(
                    "{op}:{label}:goal_item:{}",
                    goal_item.as_ref() == Some(&t)
                ));
                items[side].insert(t);
            }
            if let Some(t) = term(q, p, o.subject) {
                f.insert(format!(
                    "{op}:{label}:goal_owner:{}",
                    goal_owner.as_ref() == Some(&t)
                ));
                subjects[side].insert(t);
            }
            if let Some(s) = o.sentence {
                sentences[side].insert(s);
            }
        }
    }
    f.insert(format!(
        "{op}:shared_item:{}",
        !items[0].is_disjoint(&items[1])
    ));
    f.insert(format!(
        "{op}:shared_subject:{}",
        !subjects[0].is_disjoint(&subjects[1])
    ));
    f.insert(format!(
        "{op}:shared_sentence:{}",
        !sentences[0].is_disjoint(&sentences[1])
    ));
    if let Some(ctx) = context {
        for word in &ctx.goal {
            f.insert(format!("{op}:query:{word}"));
        }
    }
    f.into_iter().collect()
}
impl ActionModel {
    pub(super) fn context(
        &self,
        q: &str,
        p: &str,
        source: &ScalarInventory,
    ) -> Option<LexicalContext> {
        self.lexical.then(|| LexicalContext::build(q, p, source))
    }
    pub(super) fn score(
        &self,
        q: &str,
        p: &str,
        x: &Expr,
        ids: &[usize],
        source: &ScalarInventory,
        context: Option<&LexicalContext>,
    ) -> i64 {
        features(q, p, x, ids, source, context)
            .iter()
            .map(|f| self.weights.get(f).copied().unwrap_or(0))
            .sum()
    }
}
pub struct WeakDocument {
    pub question: String,
    pub passage: String,
    pub program: GroundedProgram,
}
struct Candidate {
    features: Vec<usize>,
    positive: bool,
}
fn ref_expr(program: &GroundedProgram, inputs: &[GroundedScalar]) -> Option<Vec<Expr>> {
    let mut nodes = Vec::<Expr>::new();
    for n in &program.nodes {
        let x = match *n {
            ProgramNode::Source { scalar } => Expr::Leaf(inputs.iter().position(|&s| s == scalar)?),
            ProgramNode::Binary { op, left, right } => {
                Expr::binary(op, nodes.get(left)?.clone(), nodes.get(right)?.clone())
            }
            ProgramNode::Neg { .. } => return None,
        };
        nodes.push(x);
    }
    Some(nodes)
}
/// TRAIN-only weak supervision. Source scope and arithmetic are validated before
/// any training labels are used; weak demonstration identity isn't a truth claim.
pub fn train(documents: &[WeakDocument]) -> ActionModel {
    train_profile(documents, false)
}
pub fn train_lexical(documents: &[WeakDocument]) -> ActionModel {
    train_profile(documents, true)
}
fn train_profile(documents: &[WeakDocument], lexical: bool) -> ActionModel {
    let mut receipt = TrainingReceipt {
        offered: documents.len(),
        ..Default::default()
    };
    let mut dict = HashMap::<String, usize>::new();
    let mut groups = Vec::<Vec<Candidate>>::new();
    'docs: for d in documents {
        let Ok(cert) = d.program.solve(&d.question, &d.passage) else {
            continue;
        };
        if d.program.verify(&d.question, &d.passage, &cert).is_err() {
            continue;
        }
        let Ok(source) = inventory(&d.question, &d.passage) else {
            continue;
        };
        let context = lexical.then(|| LexicalContext::build(&d.question, &d.passage, &source));
        let mut inputs = vec![];
        let mut ids = vec![];
        for (i, c) in source.candidates.iter().enumerate() {
            if let Some(s) = c.candidate.filter(|&s| numeric_source(s)) {
                inputs.push(s);
                ids.push(i);
            }
        }
        if inputs.len() > MAX_INPUTS {
            continue;
        }
        let Some(expr) = ref_expr(&d.program, &inputs) else {
            continue;
        };
        let goal = expr[d.program.root].clone();
        let mut available: BTreeSet<_> = (0..inputs.len()).map(Expr::Leaf).collect();
        let mut positive_states = 0;
        for _ in 0..MAX_DEPTH * 4 {
            if available.contains(&goal) {
                break;
            }
            let ready: BTreeSet<_> = expr
                .iter()
                .filter(|x| {
                    !available.contains(*x)
                        && x.size() <= MAX_DEPTH
                        && x.children()
                            .is_some_and(|(_, a, b)| available.contains(a) && available.contains(b))
                })
                .cloned()
                .collect();
            if ready.is_empty() {
                break;
            }
            let mut candidates = BTreeSet::new();
            for a in &available {
                for b in &available {
                    for op in [Op::Add, Op::Sub, Op::Mul, Op::Div] {
                        let e = Expr::binary(op, a.clone(), b.clone());
                        if e.size() <= MAX_DEPTH && !available.contains(&e) {
                            candidates.insert(e);
                        }
                    }
                }
            }
            if receipt.candidates + candidates.len() > MAX_TRAIN_CANDIDATES {
                receipt.budget_exhausted = true;
                break 'docs;
            }
            let mut group = vec![];
            for x in candidates {
                let positive = ready.contains(&x);
                let fs = features(&d.question, &d.passage, &x, &ids, &source, context.as_ref());
                let mut features = vec![];
                for f in fs {
                    let i = dict.len();
                    features.push(*dict.entry(f).or_insert(i));
                }
                group.push(Candidate { features, positive });
            }
            if !group.iter().any(|c| c.positive) {
                break;
            }
            receipt.candidates += group.len();
            receipt.states += 1;
            positive_states += 1;
            groups.push(group);
            available.insert(ready.into_iter().next().expect("nonempty"));
        }
        receipt.accepted_documents += usize::from(positive_states > 0);
    }
    let mut w = vec![0i32; dict.len()];
    let mut avg = vec![0i64; w.len()];
    let mut stamp = vec![0i64; w.len()];
    let mut tick = 0i64;
    for _ in 0..6 {
        for rows in &groups {
            tick += 1;
            let score = |c: &Candidate| c.features.iter().map(|&f| i64::from(w[f])).sum::<i64>();
            let max = |positive: bool| {
                rows.iter()
                    .enumerate()
                    .filter(|(_, c)| !positive || c.positive)
                    .max_by_key(|(i, c)| (score(c), std::cmp::Reverse(*i)))
                    .map(|(i, _)| i)
                    .expect("nonempty")
            };
            let pred = max(false);
            if rows[pred].positive {
                continue;
            }
            let pos = max(true);
            for (f, delta) in rows[pos]
                .features
                .iter()
                .map(|&f| (f, 1))
                .chain(rows[pred].features.iter().map(|&f| (f, -1)))
            {
                avg[f] += i64::from(w[f]) * (tick - stamp[f]);
                stamp[f] = tick;
                w[f] += delta;
            }
            receipt.updates += 1;
        }
    }
    for i in 0..w.len() {
        avg[i] += i64::from(w[i]) * (tick + 1 - stamp[i]);
    }
    receipt.features = dict.len();
    let weights = dict.into_iter().map(|(f, i)| (f, avg[i])).collect();
    ActionModel {
        weights,
        lexical,
        receipt,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn context_features_are_invariant_to_raw_magnitude_changes() {
        let q = "How many tokens in total?";
        let p = "Mara had 12 tokens and found 34 tokens.";
        let other = "Mara had 56 tokens and found 78 tokens.";
        let a = inventory(q, p).unwrap();
        let b = inventory(q, other).unwrap();
        assert_eq!(a.candidates.len(), 2);
        assert_eq!(b.candidates.len(), 2);
        let e = Expr::binary(Op::Add, Expr::Leaf(0), Expr::Leaf(1));
        let ids = [0, 1];
        let ac = LexicalContext::build(q, p, &a);
        let bc = LexicalContext::build(q, other, &b);
        assert_eq!(
            features(q, p, &e, &ids, &a, None),
            features(q, other, &e, &ids, &b, None)
        );
        assert_eq!(
            features(q, p, &e, &ids, &a, Some(&ac)),
            features(q, other, &e, &ids, &b, Some(&bc))
        );
    }
}

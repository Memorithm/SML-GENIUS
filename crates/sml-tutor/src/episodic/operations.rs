//! A separate, experimental lesson for unsigned integer questions.
//! Question features select a program. Context around each mention selects
//! arguments. Supervision is weak: use only a unique executable derivation
//! of the training number. An accidental match is still possible.
//! V2 leaves operation learning untouched and jointly ranks operand pairs.
//! Use Selector::predict to select the matching input layout automatically.
use super::{
    reason::{Answer, BUDGET},
    text::{self, Token},
};
use sml_core::tutor::hash::Digest;
use std::collections::BTreeSet;

#[path = "operations/extended.rs"]
pub mod extended;
#[cfg(test)]
#[path = "operations/linked_tests.rs"]
mod linked_tests;
#[path = "operations/links.rs"]
mod links;
#[path = "operations/mentions.rs"]
mod mentions;
#[path = "operations/native_anf.rs"]
mod native_anf;
use extended::ir::{
    Node as IrNode, NumericIrGraph, Operator as IrOperator, Profile as IrProfile,
    Source as IrSource, Span as IrSpan,
};
pub use native_anf::{
    NumericAnfExecutor, NumericIrAudit, NumericIrExecutionError, WideNumericAnfExecutor,
    WideNumericIrAudit,
};
use sml_core::anf_native_program::{NativeProgramError, NativeProgramReceipt};
const LINKED: &[u8; 8] = b"SMLOPS02";
const MAGIC: &[u8; 8] = b"SMLOPS01";
const WIDTH: usize = 1 << 18;
const LIMIT: usize = 48;
const EPOCHS: usize = 5;
const BYTES: usize = 40 + WIDTH * 2;
const READ: usize = 0;
const ADD: usize = 1;
const GAP: usize = 2;
const OPS: [&str; 3] = ["integer", "sum", "absolute_gap"];

/// All indices are occurrence indices, never values, IDs or labels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Program {
    op: usize,
    a: usize,
    b: usize,
}
struct Arg {
    link: links::Link,
    value: u32,
    statement: usize,
    span: IrSpan,
    bytes: usize,
    features: Vec<u32>,
}
pub struct Problem {
    linked: bool,
    question: Vec<u32>,
    args: Vec<Arg>,
    selection: mentions::Selection,
    checked: bool,
}
fn word(w: &str) -> u32 {
    w.bytes()
        .fold(2166136261, |a, b| (a ^ u32::from(b)).wrapping_mul(16777619))
}
fn cross(x: u32, y: u32) -> u32 {
    x.wrapping_mul(0x9e3779b9).rotate_left(11) ^ y
}
fn mark(f: &mut Vec<u32>, k: u32, v: usize) {
    f.push(cross(k, v as u32))
}
fn unique(f: &mut Vec<u32>) {
    f.sort_unstable();
    f.dedup()
}
fn integer(w: &str) -> Option<u32> {
    (w.len() <= 6 && w.bytes().all(|b| b.is_ascii_digit())).then(|| w.parse().ok())?
}
fn context(t: &[Token], i: usize, terms: &BTreeSet<&str>, q: &[Token], n: u32) -> Vec<u32> {
    let mut f = vec![1];
    let mut nearby = 0;
    for (j, tok) in t.iter().enumerate().take(i + 10).skip(i.saturating_sub(9)) {
        if j == i {
            continue;
        }
        let d = i.abs_diff(j);
        let w = tok.lemma.as_str();
        let loc = if j < i { 2 } else { 3 };
        let common = terms.contains(w);
        if d <= 3 {
            f.push(cross(loc * 10 + d as u32, word(w)));
            mark(&mut f, loc + 5, 2 * d + usize::from(common));
        }
        if common && !text::stop(w) {
            nearby += 1;
            f.push(cross(loc, word(w)));
            mark(&mut f, loc + 40, d);
        }
    }
    mark(&mut f, 50, nearby.min(8));
    mark(&mut f, 51, i * 10 / t.len());
    mark(&mut f, 52, usize::from((1000..=2100).contains(&n)));
    mark(&mut f, 53, usize::from(terms.contains(t[i].lemma.as_str())));
    mark(&mut f, 54, n.checked_ilog10().unwrap_or(0) as usize);
    if let Some(after) = t.get(i + 1) {
        for w in q.iter().take(6) {
            f.push(cross(word(&w.lemma) ^ 0xdcc8, word(&after.lemma)));
        }
    }
    unique(&mut f);
    f
}
impl Problem {
    /// Build the original V1 input. Evidence identifiers follow the sentence order in the supplied text.
    /// No label, possible result or split identifier enters this constructor.
    pub fn new(q: &str, passage: &str) -> Option<Self> {
        Self::parse(q, passage, false)
    }
    fn parse(q: &str, passage: &str, linked: bool) -> Option<Self> {
        Self::parse_with_policy(q, passage, linked, false)
    }
    fn parse_with_policy(q: &str, passage: &str, linked: bool, checked: bool) -> Option<Self> {
        if q.len() > 2048 || passage.len() > 16384 || q.trim().is_empty() {
            return None;
        }
        let query = text::tokenize(q);
        if checked && query.is_empty() {
            return None;
        }
        let terms = query
            .iter()
            .map(|t| t.lemma.as_str())
            .collect::<BTreeSet<_>>();
        let mut question = vec![1];
        for (i, t) in query.iter().enumerate() {
            let w = word(&t.lemma);
            question.push(w);
            if i < 5 {
                question.push(cross(i as u32 + 10, w))
            }
            if i > 0 {
                question.push(cross(word(&query[i - 1].lemma), w))
            }
        }
        let keys = linked.then(|| links::Question::new(&query));
        let intent = checked.then(|| mentions::intent(&query)).flatten();
        let mut compatible = Vec::new();
        let mut args = Vec::new();
        for (id, (a, b)) in text::sentences(passage).into_iter().enumerate() {
            let s = &passage[a..b];
            let t = if checked {
                mentions::tokens(s)
            } else {
                text::tokenize(s)
            };
            for (i, v) in t.iter().enumerate() {
                let counted = intent.is_some_and(|(_, noun)| {
                    t.get(i + 1)
                        .is_some_and(|w| w.lemma == noun && s[v.hi..w.lo].trim().is_empty())
                });
                let admitted = if checked {
                    mentions::operand(s, v)
                } else {
                    integer(&v.lower).filter(|_| !s[..v.lo].ends_with(['-', '−']))
                };
                let Some(n) = admitted else {
                    // A missing operand cannot make a partial sum a READ.
                    if counted && v.lower.starts_with(|c: char| c.is_ascii_digit()) {
                        return None;
                    }
                    continue;
                };
                if counted {
                    let owner = t[..i]
                        .iter()
                        .rev()
                        .take(12)
                        .find(|token| token.capital && !text::stop(&token.lower));
                    compatible.push((args.len(), owner.map(|w| w.lower.clone())));
                }
                if args.len() == LIMIT {
                    return None;
                }
                let mut features = context(&t, i, &terms, &query, n);
                let link = keys
                    .as_ref()
                    .map(|k| k.describe(&t, i, n, &mut features))
                    .unwrap_or_default();
                args.push(Arg {
                    link,
                    value: n,
                    statement: id,
                    span: IrSpan {
                        source: IrSource::Passage,
                        start: a + v.lo,
                        end: a + v.hi,
                    },
                    bytes: s.len(),
                    features,
                });
            }
        }
        if args.is_empty() {
            return None;
        }
        let max = args.iter().map(|a| a.value).max()?;
        let min = args.iter().map(|a| a.value).min()?;
        let size = args.len();
        for (i, a) in args.iter_mut().enumerate() {
            mark(&mut a.features, 60, usize::from(a.value == max));
            mark(&mut a.features, 61, usize::from(a.value == min));
            mark(&mut a.features, 62, i.min(5));
            mark(&mut a.features, 63, (size - 1 - i).min(5));
            for t in query.iter().take(12) {
                if a.value == max {
                    a.features.push(cross(64, word(&t.lemma)))
                }
                if a.value == min {
                    a.features.push(cross(65, word(&t.lemma)))
                }
            }
            unique(&mut a.features);
        }
        mark(&mut question, 100, size.min(8));
        unique(&mut question);
        Some(Self {
            linked,
            question,
            checked,
            selection: mentions::select(intent, &compatible, args.len(), &query),
            args,
        })
    }
    fn value(&self, p: Program) -> u32 {
        let (a, b) = (self.args[p.a].value, self.args[p.b].value);
        match p.op {
            READ => a,
            ADD => a + b,
            _ => a.abs_diff(b),
        }
    }
    fn unique_target(&self, target: u32) -> Option<Program> {
        let mut found = None;
        for a in 0..self.args.len() {
            for b in a..self.args.len() {
                let ops: &[usize] = if a == b { &[READ] } else { &[ADD, GAP] };
                for &op in ops {
                    let p = Program { op, a, b };
                    if self.value(p) == target && found.replace(p).is_some() {
                        return None;
                    }
                }
            }
        }
        found
    }
    fn evidence(&self, p: Program) -> Option<Vec<usize>> {
        let (a, b) = (&self.args[p.a], &self.args[p.b]);
        let mut evidence = vec![a.statement];
        let mut bytes = a.bytes;
        if a.statement != b.statement {
            evidence.push(b.statement);
            bytes += b.bytes;
        }
        (bytes <= BUDGET).then_some(evidence)
    }
    fn answer(&self, p: Program) -> Option<Answer> {
        let evidence = self.evidence(p)?;
        Some(Answer {
            text: self.value(p).to_string(),
            operator: OPS[p.op],
            evidence,
        })
    }
}
/// Two disjoint feature spaces for the operation and its operands.
fn indices(features: &[u32], slot: usize) -> impl Iterator<Item = usize> + '_ {
    let base = if slot < 3 { 0 } else { WIDTH / 2 };
    features.iter().map(move |&x| {
        base + (cross(slot as u32 + 0x534d, x)
            .wrapping_mul(2654435761)
            .rotate_left(13) as usize
            % (WIDTH / 2))
    })
}
/// Parallel opt-in IR trace; ordinary readers and lesson bytes are unchanged.
pub struct NumericIrPrediction {
    pub answer: Option<Answer>,
    pub native: Option<NativeProgramReceipt>,
    pub audit: Option<NumericIrAudit>,
}

pub struct Selector {
    checked: bool,
    training: Digest,
    weights: Vec<i16>,
}
impl Selector {
    /// Opt in after decoding a frozen lesson. This inference-only policy
    /// is never serialized into the training image or used for fitting.
    pub fn with_checked_numbers(mut self) -> Self {
        self.checked = true;
        self
    }
    fn linked(&self) -> bool {
        self.weights.len() > WIDTH
    }
    /// Select the feature layout encoded in the frozen lesson.
    pub fn predict(&self, q: &str, passage: &str) -> Option<Answer> {
        self.answer(&Problem::parse_with_policy(
            q,
            passage,
            self.linked(),
            self.checked,
        )?)
    }
    /// Experimental matched execution arm, using the very same frozen selector
    /// and evidence. `None` receipt means READ or abstention, never a hidden
    /// fallback for an admitted ADD/GAP. ANF failures are propagated.
    pub fn predict_anf(
        &self,
        q: &str,
        passage: &str,
        executor: &mut NumericAnfExecutor,
    ) -> Result<(Option<Answer>, Option<NativeProgramReceipt>), NativeProgramError> {
        let Some(x) = Problem::parse_with_policy(q, passage, self.linked(), self.checked) else {
            return Ok((None, None));
        };
        let Some(p) = self.prediction(&x) else {
            return Ok((None, None));
        };
        let Some(evidence) = x.evidence(p) else {
            return Ok((None, None));
        };
        let a = x.args[p.a].value;
        let b = x.args[p.b].value;
        let (value, receipt) = match p.op {
            READ => (a, None),
            ADD | GAP => {
                let (value, receipt) = executor.execute(p.op == GAP, a, b)?;
                (value, Some(receipt))
            }
            _ => return Err(NativeProgramError::Shape),
        };
        Ok((
            Some(Answer {
                text: value.to_string(),
                operator: OPS[p.op],
                evidence,
            }),
            receipt,
        ))
    }
    /// Emit the exact already selected integer occurrences into a bounded IR,
    /// execute through the native backend and compare the reference. This
    /// compatibility path does not certify unresolved dimensions or roles.
    pub fn predict_anf_ir(
        &self,
        q: &str,
        passage: &str,
        executor: &mut NumericAnfExecutor,
    ) -> Result<NumericIrPrediction, NumericIrExecutionError> {
        let empty = || NumericIrPrediction {
            answer: None,
            native: None,
            audit: None,
        };
        let Some(x) = Problem::parse_with_policy(q, passage, self.linked(), self.checked) else {
            return Ok(empty());
        };
        let Some(p) = self.prediction(&x) else {
            return Ok(empty());
        };
        let Some(evidence) = x.evidence(p) else {
            return Ok(empty());
        };
        let literal = |i: usize| IrNode::Legacy {
            number: x.args[i].span,
            value: x.args[i].value,
        };
        let nodes = match p.op {
            READ => vec![literal(p.a)],
            ADD | GAP => vec![
                literal(p.a),
                literal(p.b),
                IrNode::Binary {
                    op: if p.op == ADD {
                        IrOperator::Add
                    } else {
                        IrOperator::AbsGap
                    },
                    left: 0,
                    right: 1,
                },
            ],
            _ => return Err(NativeProgramError::Shape.into()),
        };
        let graph = NumericIrGraph {
            profile: IrProfile::LegacyUnsigned,
            french: false,
            root: nodes.len() - 1,
            nodes,
        };
        let (value, native, audit) = executor.execute_ir(graph, q, passage)?;
        Ok(NumericIrPrediction {
            answer: Some(Answer {
                text: value.to_string(),
                operator: OPS[p.op],
                evidence,
            }),
            native,
            audit: Some(audit),
        })
    }

    fn score(&self, f: &[u32], slot: usize) -> i64 {
        indices(f, slot).map(|k| i64::from(self.weights[k])).sum()
    }
    fn update(&mut self, f: &[u32], slot: usize, d: i16) {
        for k in indices(f, slot) {
            self.weights[k] = self.weights[k].saturating_add(d)
        }
    }
    fn program(&self, x: &Problem, fixed: Option<usize>) -> Program {
        let op = fixed.unwrap_or_else(|| {
            let end = if x.args.len() > 1 { 3 } else { 1 };
            (0..end)
                .max_by_key(|&i| (self.score(&x.question, i), std::cmp::Reverse(i)))
                .unwrap()
        });
        if self.linked() && op != READ {
            let scores = x
                .args
                .iter()
                .map(|a| self.score(&a.features, op + 3))
                .collect::<Vec<_>>();
            let mut best = Program { op, a: 0, b: 1 };
            // Lexicographic enumeration keeps the first pair on ties. The
            // 48-mention bound caps each binary decision at 1,128 pairs.
            let mut high = i64::MIN;
            for a in 0..scores.len() {
                for b in a + 1..scores.len() {
                    let p = Program { op, a, b };
                    let bonus: i64 = links::indices(p, &x.args)
                        .map(|k| i64::from(self.weights[k]))
                        .sum();
                    let score = scores[a] + scores[b] + bonus;
                    if score > high {
                        best = p;
                        high = score;
                    }
                }
            }
            return best;
        }
        let mut ranks = x
            .args
            .iter()
            .enumerate()
            .map(|(i, a)| (std::cmp::Reverse(self.score(&a.features, op + 3)), i))
            .collect::<Vec<_>>();
        ranks.sort_unstable();
        let a = ranks[0].1;
        let b = if op == READ { a } else { ranks[1].1 };
        Program {
            op,
            a: a.min(b),
            b: a.max(b),
        }
    }
    fn prediction(&self, x: &Problem) -> Option<Program> {
        match x.selection {
            mentions::Selection::Exact(p) => Some(p),
            mentions::Selection::Unsupported => None,
            mentions::Selection::Ranked => Some(self.program(x, None)),
        }
    }
    fn teach(&mut self, x: &Problem, p: Program) {
        let guessed = self.program(x, None);
        if guessed.op != p.op {
            self.update(&x.question, guessed.op, -1);
            self.update(&x.question, p.op, 1);
        }
        let got = self.program(x, Some(p.op));
        if got != p {
            if self.linked() && p.op != READ {
                for (pair, d) in [(p, 1i16), (got, -1)] {
                    for k in links::indices(pair, &x.args) {
                        self.weights[k] = self.weights[k].saturating_add(d);
                    }
                }
            }
            for i in [p.a, p.b] {
                self.update(&x.args[i].features, p.op + 3, 1)
            }
            for i in [got.a, got.b] {
                self.update(&x.args[i].features, p.op + 3, -1)
            }
        }
    }
    /// Compatibility with V1 callers holding a pre-tokenized problem. A
    /// linked selector cannot infer missing mention features from a V1 input.
    /// For either lesson layout use predict on the original text.
    pub fn answer(&self, x: &Problem) -> Option<Answer> {
        if self.linked() != x.linked || self.checked != x.checked {
            return None;
        }
        x.answer(self.prediction(x)?)
    }
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(40 + self.weights.len() * 2);
        out.extend(if self.linked() { LINKED } else { MAGIC });
        out.extend(self.training.0);
        out.extend(self.weights.iter().flat_map(|w| w.to_le_bytes()));
        out
    }
    pub fn decode(bytes: &[u8], pin: Digest) -> Option<Self> {
        let layout = (bytes.len() == BYTES && bytes.starts_with(MAGIC))
            || (bytes.len() == BYTES + 2 * links::EXTRA && bytes.starts_with(LINKED));
        if !layout || Digest::of(bytes) != pin {
            return None;
        }
        let training = Digest(bytes[8..40].try_into().ok()?);
        if training == Digest::ZERO {
            return None;
        }
        let weights = bytes[40..]
            .chunks_exact(2)
            .map(|v| i16::from_le_bytes([v[0], v[1]]))
            .collect();
        Some(Self {
            training,
            weights,
            checked: false,
        })
    }
}
fn row(line: &str) -> Result<(&str, &str, u32), &'static str> {
    let (q, rest) = line.split_once('\t').ok_or("question")?;
    let (p, label) = rest.split_once('\t').ok_or("passage")?;
    Ok((q, p, label.parse::<u32>().map_err(|_| "unsigned gold")?))
}
/// Return numbers of unambiguous training examples in READ, ADD, GAP order.
pub fn fit(data: &str) -> Result<(Selector, [usize; 3]), &'static str> {
    fit_layout(data, false)
}
/// Learn V2 on the same unique targets. Only the argument ranking changes.
pub fn fit_linked(data: &str) -> Result<(Selector, [usize; 3]), &'static str> {
    fit_layout(data, true)
}
fn fit_layout(data: &str, linked: bool) -> Result<(Selector, [usize; 3]), &'static str> {
    let mut set = Vec::new();
    let mut counts = [0; 3];
    for line in data.lines() {
        let (q, p, y) = row(line)?;
        if let Some(x) = Problem::parse(q, p, linked) {
            if let Some(target) = x.unique_target(y) {
                counts[target.op] += 1;
                if set.len() >= 50000 {
                    return Err("training cap");
                }
                set.push((x, target));
            }
        }
    }
    if counts.contains(&0) {
        return Err("missing operation");
    }
    let mut model = Selector {
        checked: false,
        training: Digest::of(data.as_bytes()),
        weights: vec![0; WIDTH + if linked { links::EXTRA } else { 0 }],
    };
    let mut total = vec![0i32; model.weights.len()];
    for _ in 0..EPOCHS {
        for (x, y) in &set {
            model.teach(x, *y)
        }
        for (t, w) in total.iter_mut().zip(&model.weights) {
            *t += i32::from(*w)
        }
    }
    for (w, t) in model.weights.iter_mut().zip(total) {
        *w = t.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16
    }
    Ok((model, counts))
}
#[derive(Default, Debug)]
pub struct Score {
    pub rows: usize,
    pub emitted: usize,
    pub exact: usize,
    /// Fixed read, sum and absolute difference on the first mentions.
    pub first: [usize; 3],
    pub wins: [usize; 3],
    pub losses: [usize; 3],
    pub unique: [usize; 3],
    pub operation: [usize; 3],
    pub operands_given_operation: [usize; 3],
    pub joint: [usize; 3],
}
impl Selector {
    /// Every supplied row remains in the denominator, even on unsupported
    /// passages. Only the diagnostic decomposition needs a unique derivation.
    pub fn evaluate(&self, data: &str) -> Result<Score, &'static str> {
        if self.training == Digest::of(data.as_bytes()) {
            return Err("same split");
        }
        let mut report = Score::default();
        for line in data.lines() {
            let (q, p, y) = row(line)?;
            report.rows += 1;
            let Some(x) = Problem::parse_with_policy(q, p, self.linked(), self.checked) else {
                continue;
            };
            let prediction = self.prediction(&x);
            let emitted = prediction.and_then(|p| x.answer(p)).is_some();
            let correct = emitted && prediction.is_some_and(|p| x.value(p) == y);
            report.emitted += usize::from(emitted);
            report.exact += usize::from(correct);
            for op in [READ, ADD, GAP] {
                let initial = Program {
                    op,
                    a: 0,
                    b: usize::from(op != READ),
                };
                let baseline = initial.b < x.args.len()
                    && x.value(initial) == y
                    && x.answer(initial).is_some();
                report.first[op] += usize::from(baseline);
                report.wins[op] += usize::from(correct && !baseline);
                report.losses[op] += usize::from(baseline && !correct);
            }
            if let Some(target) = x.unique_target(y) {
                let op = target.op;
                report.unique[op] += 1;
                report.operation[op] += usize::from(prediction.is_some_and(|p| p.op == op));
                let forced = match x.selection {
                    mentions::Selection::Exact(p) if p.op == op => Some(p),
                    mentions::Selection::Unsupported => None,
                    _ => Some(self.program(&x, Some(op))),
                };
                report.operands_given_operation[op] += usize::from(forced == Some(target));
                report.joint[op] += usize::from(prediction == Some(target));
            }
        }
        Ok(report)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ambiguous_derivations_and_repeated_occurrences_are_not_labels() {
        let x = Problem::new("total?", "I own 3 cats, 4 hens and 7 sheep.").unwrap();
        assert_eq!(x.unique_target(7), None);
        let x = Problem::new("count?", "9 cats. 9 dogs.").unwrap();
        assert_eq!(x.unique_target(9), None);
        assert!(Problem::new("count?", &"42 ".repeat(LIMIT + 1)).is_none());
    }
    #[test]
    fn learns_and_reloads_both_arguments() {
        let data="How many cats?\tI own 8 cats.\t8\nHow many altogether?\tI own 9 cats. She owns 4 dogs.\t13\nHow many more?\tI own 9 cats. She owns 4 dogs.\t5\n";
        let (s, c) = fit(data).unwrap();
        assert_eq!(c, [1, 1, 1]);
        assert!(s.evaluate(data).is_err());
        let bytes = s.encode();
        let pin = Digest::of(&bytes);
        let model = Selector::decode(&bytes, pin).unwrap();
        assert!(Selector::decode(&bytes[1..], pin).is_none());
        assert!(Selector::decode(&bytes, Digest::ZERO).is_none());
        assert_eq!(fit(data).unwrap().0.encode(), bytes);
        let x = Problem::new("How many altogether?", "I own 12 cats. She owns 5 dogs.").unwrap();
        let a = model.answer(&x).unwrap();
        assert_eq!((a.text.as_str(), a.operator), ("17", "sum"));
        assert_eq!(a.evidence, [0, 1]);
        let x = Problem::new("How many more?", "I own 12 cats. She owns 5 dogs.").unwrap();
        assert_eq!(model.answer(&x).unwrap().text, "7");
    }
}

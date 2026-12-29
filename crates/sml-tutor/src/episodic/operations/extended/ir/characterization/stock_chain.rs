//! Closed stock-flow programs. A broad token-based proposer and a separate
//! raw-clause semantic witness must agree on every event and source anchor.
//! Only then is a typed source-grounded program compiled and verified.
use super::grounded_problem::{GroundedScalar, ScalarSource};
use super::grounded_program::{GroundedProgram, Op, ProgramCertificate, ProgramNode};
use super::problem::Evidence;
use crate::episodic::operations::extended::number::N;
use crate::episodic::text::tokenize;
use serde::Serialize;

type Span = [usize; 2];
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Open,
    OpenProduct,
    Gain,
    Loss,
    FractionLoss,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct Event {
    pub clause: Span,
    pub subject: Span,
    pub predicate: Span,
    pub peer: Option<Span>,
    pub item: Span,
    pub quantity: Span,
    pub factor: Option<Span>,
    pub kind: Kind,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct Goal {
    pub owner: Span,
    pub item: Span,
}
#[derive(Debug, Serialize)]
pub struct Report {
    pub status: &'static str,
    pub failed_clause: Option<Span>,
    pub goal: Option<Goal>,
    pub proposed: Vec<Event>,
    pub witnessed: Vec<Event>,
    pub program: Option<GroundedProgram>,
    pub certificate: Option<ProgramCertificate>,
    pub answer: Option<String>,
    pub admissible: bool,
}
impl Report {
    fn new() -> Self {
        Self {
            status: "unsupported_goal",
            failed_clause: None,
            goal: None,
            proposed: vec![],
            witnessed: vec![],
            program: None,
            certificate: None,
            answer: None,
            admissible: false,
        }
    }
}
#[derive(Clone, Copy)]
struct W<'a> {
    s: &'a str,
    span: Span,
}
fn raw(s: &str, span: Span) -> Option<&str> {
    s.get(span[0]..span[1])
}
fn ev(span: Span) -> Evidence {
    Evidence {
        question: false,
        start: span[0],
        end: span[1],
    }
}
fn name(s: &str) -> bool {
    super::witness::name(s).is_ok()
}
fn noun(s: &str) -> bool {
    super::witness::count_noun(s).is_ok()
}
fn nword(s: &str) -> bool {
    matches!(
        s,
        "zero"
            | "one"
            | "two"
            | "three"
            | "four"
            | "five"
            | "six"
            | "seven"
            | "eight"
            | "nine"
            | "ten"
            | "eleven"
            | "twelve"
            | "thirteen"
            | "fourteen"
            | "fifteen"
            | "sixteen"
            | "seventeen"
            | "eighteen"
            | "nineteen"
            | "twenty"
    ) || (!s.is_empty()
        && s.bytes().all(|b| b.is_ascii_digit())
        && s.len() <= 18
        && (s.len() == 1 || !s.starts_with('0')))
}
fn fraction(s: &str) -> bool {
    matches!(s, "half" | "quarter" | "third")
}
fn poss(s: &str) -> bool {
    matches!(s, "his" | "her" | "His" | "Her")
}
fn subj(s: &str) -> bool {
    matches!(s, "he" | "she" | "He" | "She")
}
fn relative(s: &str) -> bool {
    matches!(
        s,
        "mother"
            | "father"
            | "sister"
            | "brother"
            | "friend"
            | "uncle"
            | "aunt"
            | "grandmother"
            | "grandfather"
    )
}
fn span(t: &[W<'_>]) -> Option<Span> {
    Some([t.first()?.span[0], t.last()?.span[1]])
}
fn chunks(p: &str) -> Option<Vec<Span>> {
    if p.len() > 16384 || !p.trim_end().ends_with('.') {
        return None;
    }
    let mut out = vec![];
    let mut pos = 0;
    for s in p.split_inclusive('.') {
        if out.len() >= 32 {
            return None;
        }
        let lo = pos + s.len() - s.trim_start().len();
        pos += s.len();
        if s.trim().is_empty() {
            continue;
        }
        if !s.ends_with('.') || lo >= pos - 1 {
            return None;
        }
        out.push([lo, pos]);
    }
    (!out.is_empty()).then_some(out)
}
// Proposal tokenization is the actual reader tokenizer, not the witness.
fn proposal_words(s: &str, base: usize) -> Vec<W<'_>> {
    tokenize(s)
        .iter()
        .map(|t| W {
            s: &s[t.lo..t.hi],
            span: [base + t.lo, base + t.hi],
        })
        .collect()
}
// Independent exact whitespace lexer; every token and punctuation must be
// accounted for. The accepted fragment contains no hidden ignored suffix.
fn witness_words(s: &str, base: usize) -> Option<Vec<W<'_>>> {
    let mut at = 0;
    let mut out = vec![];
    for w in s.split_ascii_whitespace() {
        let start = at + s.get(at..)?.find(w)?;
        at = start + w.len();
        if !w.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return None;
        }
        out.push(W {
            s: w,
            span: [base + start, base + at],
        });
    }
    Some(out)
}
fn proposal_goal(q: &str) -> Option<Goal> {
    let t = proposal_words(q, 0);
    if t.len() < 6 || !t[0].s.eq_ignore_ascii_case("how") || t[1].s != "many" || !noun(t[2].s) {
        return None;
    }
    if !matches!(t[3].s, "does" | "did" | "are") || !name(t[4].s) {
        return None;
    }
    Some(Goal {
        owner: t[4].span,
        item: t[2].span,
    })
}
fn witness_goal(q: &str) -> Option<Goal> {
    let body = q.strip_suffix('?')?;
    let t = witness_words(body, 0)?;
    let [how, many, item, aux, owner, tail @ ..] = t.as_slice() else {
        return None;
    };
    if !how.s.eq_ignore_ascii_case("how") || many.s != "many" || !noun(item.s) || !name(owner.s) {
        return None;
    }
    let words: Vec<_> = tail.iter().map(|w| w.s).collect();
    let ok = match aux.s {
        "does" | "did" => matches!(
            words.as_slice(),
            ["have"]
                | ["have", "now"]
                | ["have", "left"]
                | ["have", "remaining"]
                | ["have", "in", "the", "end"]
                | ["have", "at", "the", "end"]
        ),
        "are" => matches!(words.as_slice(), ["left", "with"]),
        _ => false,
    };
    ok.then_some(Goal {
        owner: owner.span,
        item: item.span,
    })
}
fn propose_clause(p: &str, c: Span, owner: &str, item: &str, opening: bool) -> Option<Event> {
    let t = proposal_words(raw(p, c)?, c[0]);
    let pred = t.iter().position(|w| {
        matches!(
            w.s,
            "had"
                | "has"
                | "owned"
                | "bought"
                | "got"
                | "received"
                | "found"
                | "gave"
                | "gives"
                | "lost"
                | "ate"
                | "sold"
                | "used"
        )
    })?;
    let subject_end = if pred > 0 && t[pred - 1].s == "then" {
        pred - 1
    } else {
        pred
    };
    let subject = span(t.get(..subject_end)?)?;
    let qty = t
        .iter()
        .enumerate()
        .skip(pred + 1)
        .find(|(_, w)| nword(w.s) || fraction(w.s))?
        .0;
    let item_at = t
        .iter()
        .enumerate()
        .skip(qty + 1)
        .find(|(_, w)| w.s == item)?
        .0;
    let mut event = Event {
        clause: c,
        subject,
        predicate: t[pred].span,
        peer: None,
        item: t[item_at].span,
        quantity: t[qty].span,
        factor: None,
        kind: Kind::Open,
    };
    if opening {
        if !matches!(t[pred].s, "had" | "has" | "owned") || raw(p, subject)? != owner {
            return None;
        }
        if let Some((n, w)) = t.iter().enumerate().skip(qty + 1).find(|(_, w)| nword(w.s)) {
            let second_item = t.get(n + 1)?;
            if second_item.s != item || !t.iter().any(|w| w.s == "each") {
                return None;
            }
            event.kind = Kind::OpenProduct;
            event.factor = Some(t[qty].span);
            event.quantity = w.span;
            event.item = second_item.span;
        }
        return Some(event);
    }
    let surface = raw(p, subject)?;
    let target_subject = surface == owner || subj(surface);
    if matches!(t[pred].s, "gave" | "gives") {
        if let Some(to) = t.iter().position(|w| w.s == "to") {
            event.peer = span(t.get(to + 1..)?);
        } else if !target_subject {
            event.peer = span(t.get(pred + 1..qty).filter(|x| !x.is_empty()).map(|x| {
                if x.last().is_some_and(|w| w.s == "another") {
                    &x[..x.len() - 1]
                } else {
                    x
                }
            })?);
        }
        event.kind = if target_subject {
            if fraction(t[qty].s) {
                Kind::FractionLoss
            } else {
                Kind::Loss
            }
        } else {
            Kind::Gain
        };
    } else {
        if !target_subject {
            return None;
        }
        event.kind = if matches!(t[pred].s, "bought" | "got" | "received" | "found") {
            Kind::Gain
        } else if fraction(t[qty].s) {
            Kind::FractionLoss
        } else {
            Kind::Loss
        };
    }
    if event.kind == Kind::FractionLoss {
        event.factor = Some(t[qty].span);
    }
    Some(event)
}
fn witness_clause(p: &str, c: Span, owner: &str, item: &str, opening: bool) -> Option<Event> {
    let body = raw(p, c)?.strip_suffix('.')?;
    let t = witness_words(body, c[0])?;
    if opening {
        return match t.as_slice() {
            [a, v, n, x]
                if a.s == owner
                    && matches!(v.s, "had" | "has" | "owned")
                    && nword(n.s)
                    && x.s == item =>
            {
                Some(Event {
                    clause: c,
                    subject: a.span,
                    predicate: v.span,
                    peer: None,
                    item: x.span,
                    quantity: n.span,
                    factor: None,
                    kind: Kind::Open,
                })
            }
            [a, v, n, boxes, of, x, with, m, y, in_, each, box_]
                if a.s == owner
                    && matches!(v.s, "had" | "has" | "owned")
                    && nword(n.s)
                    && nword(m.s)
                    && boxes.s == "boxes"
                    && of.s == "of"
                    && x.s == item
                    && with.s == "with"
                    && y.s == item
                    && in_.s == "in"
                    && each.s == "each"
                    && box_.s == "box" =>
            {
                Some(Event {
                    clause: c,
                    subject: a.span,
                    predicate: v.span,
                    peer: None,
                    item: y.span,
                    quantity: m.span,
                    factor: Some(n.span),
                    kind: Kind::OpenProduct,
                })
            }
            _ => None,
        };
    }
    // A named opening owner is the only named account; the only supported
    // external participants are separately spelled possessive relatives.
    // No implicit entity equality, cross-person stock, or omitted item.
    let first = t.first()?;
    if poss(first.s) {
        let [a, rel, v, receiver, tail @ ..] = t.as_slice() else {
            return None;
        };
        if !relative(rel.s)
            || !matches!(v.s, "gave" | "gives")
            || !matches!(
                (a.s, receiver.s),
                ("His" | "his", "him") | ("Her" | "her", "her")
            )
        {
            return None;
        }
        let rest = if tail.first().is_some_and(|w| w.s == "another") {
            &tail[1..]
        } else {
            tail
        };
        let [n, x, adj @ ..] = rest else {
            return None;
        };
        if !nword(n.s)
            || x.s != item
            || (!adj.is_empty() && !matches!(adj,[a,b,c] if a.s=="as"&&b.s=="a"&&c.s=="gift"))
        {
            return None;
        }
        return Some(Event {
            clause: c,
            subject: [a.span[0], rel.span[1]],
            predicate: v.span,
            peer: Some(receiver.span),
            item: x.span,
            quantity: n.span,
            factor: None,
            kind: Kind::Gain,
        });
    }
    if first.s != owner && !subj(first.s) {
        return None;
    }
    let pos = if t.get(1)?.s == "then" { 2 } else { 1 };
    let v = t.get(pos)?;
    let tail = t.get(pos + 1..)?;
    let (n, x, rest, kind, factor) = if fraction(tail.first()?.s) {
        let q = &tail[0];
        let k = if tail.get(1)?.s == "of" { 2 } else { 1 };
        if !poss(tail.get(k)?.s) || !matches!(v.s, "gave" | "gives" | "ate" | "used") {
            return None;
        }
        if subj(first.s)
            && !matches!(
                (first.s, tail[k].s),
                ("He" | "he", "his") | ("She" | "she", "her")
            )
        {
            return None;
        }
        let x = tail.get(k + 1)?;
        (q, x, tail.get(k + 2..)?, Kind::FractionLoss, Some(q.span))
    } else {
        let [n, x, rest @ ..] = tail else {
            return None;
        };
        if !nword(n.s) {
            return None;
        }
        let kind = match v.s {
            "bought" | "got" | "received" | "found" => Kind::Gain,
            "gave" | "gives" | "lost" | "ate" | "sold" | "used" => Kind::Loss,
            _ => return None,
        };
        (n, x, rest, kind, None)
    };
    if x.s != item {
        return None;
    }
    let peer = if matches!(v.s, "gave" | "gives") {
        let [to, ps, rel] = rest else {
            return None;
        };
        let matches_pronoun = !subj(first.s)
            || matches!(
                (first.s, ps.s),
                ("He" | "he", "his") | ("She" | "she", "her")
            );
        if to.s != "to" || !poss(ps.s) || !relative(rel.s) || !matches_pronoun {
            return None;
        }
        Some([ps.span[0], rel.span[1]])
    } else {
        if !rest.is_empty() {
            return None;
        }
        None
    };
    Some(Event {
        clause: c,
        subject: first.span,
        predicate: v.span,
        peer,
        item: x.span,
        quantity: n.span,
        factor,
        kind,
    })
}
fn push(nodes: &mut Vec<ProgramNode>, node: ProgramNode) -> Option<usize> {
    if nodes.len() >= 64 {
        return None;
    }
    let i = nodes.len();
    nodes.push(node);
    Some(i)
}
fn leaf(nodes: &mut Vec<ProgramNode>, s: ScalarSource) -> Option<usize> {
    push(
        nodes,
        ProgramNode::Source {
            scalar: GroundedScalar {
                source: s,
                negate: false,
            },
        },
    )
}
fn bin(nodes: &mut Vec<ProgramNode>, op: Op, left: usize, right: usize) -> Option<usize> {
    push(nodes, ProgramNode::Binary { op, left, right })
}
type CompiledStock = (GroundedProgram, Vec<usize>, Vec<usize>);
fn compile(p: &str, events: &[Event]) -> Option<CompiledStock> {
    let mut nodes = vec![];
    let mut states = vec![];
    let mut amounts = vec![];
    for e in events {
        if e.kind == Kind::FractionLoss {
            let old = *states.last()?;
            let f = leaf(
                &mut nodes,
                ScalarSource::RatioWord {
                    word: ev(e.factor?),
                },
            )?;
            let delta = bin(&mut nodes, Op::Mul, old, f)?;
            amounts.push(delta);
            states.push(bin(&mut nodes, Op::Sub, old, delta)?);
        } else {
            let a = leaf(
                &mut nodes,
                ScalarSource::Count {
                    number: ev(e.quantity),
                    object: ev(e.item),
                },
            )?;
            let state = match e.kind {
                Kind::Open => a,
                Kind::OpenProduct => {
                    let f = e.factor?;
                    let source = if raw(p, f)?.bytes().all(|b| b.is_ascii_digit()) {
                        ScalarSource::Number { number: ev(f) }
                    } else {
                        ScalarSource::NumberWord { word: ev(f) }
                    };
                    let m = leaf(&mut nodes, source)?;
                    bin(&mut nodes, Op::Mul, m, a)?
                }
                Kind::Gain | Kind::Loss => {
                    amounts.push(a);
                    bin(
                        &mut nodes,
                        if e.kind == Kind::Gain {
                            Op::Add
                        } else {
                            Op::Sub
                        },
                        *states.last()?,
                        a,
                    )?
                }
                Kind::FractionLoss => return None,
            };
            states.push(state);
        }
    }
    Some((
        GroundedProgram {
            french: false,
            root: *states.last()?,
            nodes,
        },
        states,
        amounts,
    ))
}
pub fn inspect(q: &str, p: &str) -> Report {
    let mut r = Report::new();
    let Some(goal) = proposal_goal(q) else {
        return r;
    };
    if witness_goal(q) != Some(goal) {
        return r;
    }
    r.goal = Some(goal);
    let Some(owner) = raw(q, goal.owner) else {
        return r;
    };
    let Some(item) = raw(q, goal.item) else {
        return r;
    };
    let Some(cs) = chunks(p) else {
        r.status = "source_boundary";
        return r;
    };
    // A unique named opening account and all source clauses are required.
    // The witness checks grammatical roles independently, not only arithmetic.
    let mut external_participant_seen = false;
    for (i, c) in cs.into_iter().enumerate() {
        let a = propose_clause(p, c, owner, item, i == 0);
        let b = witness_clause(p, c, owner, item, i == 0).filter(|e| {
            let surface = raw(p, e.subject).unwrap_or("");
            // Subsequent bare pronouns after another participant is
            // introduced cannot be assigned to the opening owner.
            !external_participant_seen || surface == owner
        });
        match (a, b) {
            (Some(a), Some(b)) if a == b => {
                r.proposed.push(a);
                external_participant_seen |= b.peer.is_some();
                r.witnessed.push(b);
            }
            (a, b) => {
                if let Some(a) = a {
                    r.proposed.push(a);
                }
                if let Some(b) = b {
                    r.witnessed.push(b);
                }
                r.status = "semantic_unresolved";
                r.failed_clause = Some(c);
                return r;
            }
        }
    }
    if r.witnessed.len() < 2 {
        r.status = "no_change";
        return r;
    }
    let Some((program, states, amounts)) = compile(p, &r.proposed) else {
        r.status = "program_budget";
        return r;
    };
    let Ok(c) = program.solve(q, p) else {
        r.status = "arithmetic_refusal";
        return r;
    };
    if program.verify(q, p, &c).is_err() {
        r.status = "proof_refusal";
        return r;
    }
    if states.into_iter().chain(amounts).any(|i| {
        N::parse(&c.values[i].value, false).is_none_or(|n| n < N::ZERO || n.rational_pair().1 != 1)
    }) {
        r.status = "infeasible_stock";
        return r;
    }
    r.status = "verified_closed_stock_chain";
    r.answer = Some(c.values[program.root].value.clone());
    r.program = Some(program);
    r.certificate = Some(c);
    r
}
/// Diagnostic connection of learned mention retrieval to a complete,
/// independently checked stock-flow program.
#[derive(Debug, Serialize)]
pub struct ReferenceLink {
    pub reference: Span,
    pub baseline_rank: Option<usize>,
    pub learned_rank: Option<usize>,
}
#[derive(Debug, Serialize)]
pub struct ConnectedReport {
    pub chain: Report,
    pub links: Vec<ReferenceLink>,
    pub baseline_value: Option<String>,
    pub learned_value: Option<String>,
    pub admissible: bool,
}
/// Frozen top-four reference gate. This is a research path only. The learned
/// ranker cannot certify a program; the independent full-clause reader does.
pub fn inspect_connected(
    q: &str,
    p: &str,
    learner: &super::learned_antecedent::Learner,
) -> ConnectedReport {
    let chain = inspect(q, p);
    let mut links = vec![];
    let mut baseline_value = None;
    let mut learned_value = None;
    if let (Some(value), Some(goal)) = (&chain.answer, chain.goal) {
        let owner = raw(q, goal.owner).unwrap_or("");
        let ts = tokenize(p);
        let mut baseline_ok = true;
        let mut learned_ok = true;
        for event in chain.witnessed.iter().skip(1) {
            for t in ts.iter().filter(|t| {
                t.lo >= event.clause[0]
                    && t.hi <= event.clause[1]
                    && matches!(t.lower.as_str(), "he" | "she" | "him" | "her" | "his")
            }) {
                let reference = [t.lo, t.hi];
                // The exact independent fragment has only one named stock
                // owner. Its prior explicit occurrences are source anchors,
                // not a string-based identity merge in an open document.
                let valid = |s: Span| s[1] <= reference[0] && raw(p, s) == Some(owner);
                let mut b = None;
                let mut l = None;
                if let Ok(r) = learner.rank(p, reference) {
                    b = r.baseline.iter().position(|x| valid(x.span)).map(|k| k + 1);
                    l = r.learned.iter().position(|x| valid(x.span)).map(|k| k + 1);
                }
                baseline_ok &= b.is_some_and(|k| k <= 4);
                learned_ok &= l.is_some_and(|k| k <= 4);
                links.push(ReferenceLink {
                    reference,
                    baseline_rank: b,
                    learned_rank: l,
                });
            }
        }
        if baseline_ok {
            baseline_value = Some(value.clone());
        }
        if learned_ok {
            learned_value = Some(value.clone());
        }
    }
    ConnectedReport {
        chain,
        links,
        baseline_value,
        learned_value,
        admissible: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_product_and_fraction_programs() {
        let r=inspect("How many pencils did Ada have left?","Ada had two boxes of pencils with fourteen pencils in each box. She gave six pencils to her brother.");
        assert_eq!(r.answer.as_deref(), Some("22"));
        let r=inspect("How many rings does Ada have left?","Ada has 5 rings. Her sister gave her another 9 rings. Ada then gave half her rings to her mother.");
        assert_eq!(r.answer.as_deref(), Some("7"));
        assert!(!r.admissible);
    }
    #[test]
    fn wrong_direction_or_scope_never_admitted() {
        for p in [
            "Ada had 5 rings. Her sister gave him 2 rings.",
            "Ada had 5 rings. Bea gave 2 rings to her sister.",
            "Ada had 5 rings. She gave 6 rings to her brother.",
            "Ada had 5 rings. She gave half her rings to her brother.",
            "Ada had 5 rings. She gave 1 ring to her brother.",
            "Ada had 5 rings. She gave 2 rings to her brother and bought more.",
            "Ada had 5 rings. Her sister gave her 3 rings. She gave 2 rings to her brother.",
            "Ada had 5 rings. She gave 2 rings to his brother.",
        ] {
            assert!(
                inspect("How many rings does Ada have left?", p)
                    .answer
                    .is_none(),
                "{p}"
            );
        }
    }
    #[test]
    fn same_number_wrong_item_and_unread_tail_refused() {
        assert!(inspect(
            "How many rings does Ada have left?",
            "Ada had 5 rings. She gave 2 balls to her brother."
        )
        .answer
        .is_none());
        assert!(inspect(
            "How many rings does Ada have left?",
            "Ada had 5 rings. She gave 2 rings to her brother. Unknown."
        )
        .answer
        .is_none());
    }
}

//! Bounded native typed program proposal engine. No learned semantic authority
//! yet: ranking is a transparent structural baseline, not an admission gate.
use super::{
    grounded_problem::{GroundedScalar, ScalarInventory, ScalarSource},
    grounded_program::{GroundedProgram, Op, ProgramCertificate, ProgramNode},
    problem::ProblemError,
};
use serde::Serialize;
#[path = "synthesis_rank.rs"]
mod rank;
pub use rank::{train, train_lexical, ActionModel, WeakDocument};
use std::collections::{BTreeSet, HashSet};
const MAX_INPUTS: usize = 16;
const MAX_EXAMINED: usize = 2048;
const MAX_DEPTH: usize = 3;
const MAX_BEAM: usize = 12;
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
enum Expr {
    Leaf(usize),
    Add(Box<Self>, Box<Self>),
    Sub(Box<Self>, Box<Self>),
    Mul(Box<Self>, Box<Self>),
    Div(Box<Self>, Box<Self>),
}
impl Expr {
    fn binary(op: Op, mut a: Self, mut b: Self) -> Self {
        if matches!(op, Op::Add | Op::Mul) && a > b {
            std::mem::swap(&mut a, &mut b)
        };
        let (a, b) = (Box::new(a), Box::new(b));
        match op {
            Op::Add => Self::Add(a, b),
            Op::Sub => Self::Sub(a, b),
            Op::Mul => Self::Mul(a, b),
            Op::Div => Self::Div(a, b),
        }
    }
    fn children(&self) -> Option<(Op, &Self, &Self)> {
        match self {
            Self::Leaf(_) => None,
            Self::Add(a, b) => Some((Op::Add, a, b)),
            Self::Sub(a, b) => Some((Op::Sub, a, b)),
            Self::Mul(a, b) => Some((Op::Mul, a, b)),
            Self::Div(a, b) => Some((Op::Div, a, b)),
        }
    }
    fn collect(&self, set: &mut BTreeSet<usize>) {
        if let Self::Leaf(i) = self {
            set.insert(*i);
        } else if let Some((_, a, b)) = self.children() {
            a.collect(set);
            b.collect(set);
        }
    }
    fn size(&self) -> usize {
        self.children()
            .map_or(0, |(_, a, b)| 1 + a.size() + b.size())
    }
    fn build(
        &self,
        input: &[GroundedScalar],
        nodes: &mut Vec<ProgramNode>,
        seen: &mut std::collections::BTreeMap<Expr, usize>,
    ) -> usize {
        if let Some(&j) = seen.get(self) {
            return j;
        }
        let node = match self {
            Self::Leaf(i) => ProgramNode::Source { scalar: input[*i] },
            _ => {
                let (op, a, b) = self.children().expect("binary");
                let left = a.build(input, nodes, seen);
                let right = b.build(input, nodes, seen);
                ProgramNode::Binary { op, left, right }
            }
        };
        let i = nodes.len();
        nodes.push(node);
        seen.insert(self.clone(), i);
        i
    }
    fn program(&self, input: &[GroundedScalar], french: bool) -> GroundedProgram {
        let mut nodes = vec![];
        let root = self.build(input, &mut nodes, &mut Default::default());
        GroundedProgram {
            french,
            nodes,
            root,
        }
    }
}
#[derive(Debug, Serialize)]
pub struct ProgramProposal {
    pub program: GroundedProgram,
    pub certificate: ProgramCertificate,
    pub source_indices: Vec<usize>,
    pub structural_rank: i64,
    pub learned_rank: Option<i64>,
}
#[derive(Debug, Serialize)]
pub struct ProposalBatch {
    pub proposals: Vec<ProgramProposal>,
    pub observed_inputs: usize,
    pub examined: usize,
    pub rejected_arithmetic: usize,
    pub truncated: bool,
    pub search_limited: bool,
    pub admissible: bool,
}
fn numeric_source(s: GroundedScalar) -> bool {
    !matches!(
        s.source,
        ScalarSource::Zero {}
            | ScalarSource::One {}
            | ScalarSource::MinusOne {}
            | ScalarSource::UnitRatio { .. }
    )
}
/// The exact source identity of each leaf survives all compositions. The
/// structural control prefers programs using more distinct source facts, subject
/// to a complexity cost; no semantic meaning or target claim is asserted.
fn structural_rank(
    expr: &Expr,
    observation_ids: &[usize],
    source: &ScalarInventory,
) -> (i64, Vec<usize>) {
    let mut leaves = BTreeSet::new();
    expr.collect(&mut leaves);
    let ids: Vec<_> = leaves.into_iter().map(|i| observation_ids[i]).collect();
    let source_count = ids.len() as i64;
    let size = expr.size() as i64;
    let question_hits = ids
        .iter()
        .filter(|&&i| {
            source.candidates[i].observation.number.source == super::super::Source::Question
        })
        .count() as i64;
    (10 * source_count - 3 * size + question_hits, ids)
}
pub fn propose(q: &str, p: &str, source: &ScalarInventory) -> ProposalBatch {
    propose_ranked(q, p, source, None)
}
/// Research comparator: preserve short programs and operator families before
/// pruning. Goal-linked role cues are soft priorities, never proofs or filters.
pub fn propose_diverse(q: &str, p: &str, source: &ScalarInventory) -> ProposalBatch {
    propose_internal(q, p, source, None, true, false)
}
/// Separate experimental arm: preserve structural families first, then
/// distinct source sets within those families. It does not certify roles.
pub fn propose_source_diverse(q: &str, p: &str, source: &ScalarInventory) -> ProposalBatch {
    propose_internal(q, p, source, None, true, true)
}
fn root_family(e: &Expr) -> u8 {
    match e {
        Expr::Leaf(_) => 0,
        Expr::Add(..) => 1,
        Expr::Sub(..) => 2,
        Expr::Mul(..) => 3,
        Expr::Div(..) => 4,
    }
}
fn select_diverse<T>(rows: Vec<((i64, i64), Expr, T)>, cap: usize) -> Vec<((i64, i64), Expr, T)> {
    let mut picked = vec![];
    let mut held = vec![];
    let mut families = BTreeSet::new();
    for row in rows {
        let mut leaves = BTreeSet::new();
        row.1.collect(&mut leaves);
        let family = (row.1.size(), root_family(&row.1), leaves.len());
        if picked.len() < cap && families.insert(family) {
            picked.push(row)
        } else {
            held.push(row)
        }
    }
    let remaining = cap.saturating_sub(picked.len());
    picked.extend(held.into_iter().take(remaining));
    picked
}
fn select_source_diverse<T>(
    rows: Vec<((i64, i64), Expr, T)>,
    cap: usize,
) -> Vec<((i64, i64), Expr, T)> {
    let mut picked = vec![];
    let mut deferred = vec![];
    let mut families = BTreeSet::new();
    let mut signatures = BTreeSet::new();
    let signature = |e: &Expr| {
        let mut leaves = BTreeSet::new();
        e.collect(&mut leaves);
        (e.size(), root_family(e), leaves)
    };
    for row in rows {
        let key = signature(&row.1);
        if picked.len() < cap && families.insert((key.0, key.1, key.2.len())) {
            signatures.insert(key);
            picked.push(row);
        } else {
            deferred.push(row);
        }
    }
    let mut held = vec![];
    for row in deferred {
        if picked.len() < cap && signatures.insert(signature(&row.1)) {
            picked.push(row);
        } else {
            held.push(row);
        }
    }
    picked.extend(held.into_iter().take(cap.saturating_sub(picked.len())));
    picked
}

fn goal_owner_cues(q: &str, p: &str, source: &ScalarInventory) -> Vec<i64> {
    use super::goal_inventory::GoalRole;
    let goal = super::goal_inventory::suggest(q, p, source);
    let owners: BTreeSet<_> = goal
        .mentions
        .iter()
        .filter(|x| x.role == GoalRole::Owner)
        .filter_map(|x| q.get(x.question.start..x.question.end))
        .map(str::to_lowercase)
        .collect();
    if owners.len() != 1 || goal.truncated {
        return vec![0; source.candidates.len()];
    }
    source
        .candidates
        .iter()
        .map(|x| {
            let o = &x.observation;
            let named = |s: super::super::Span| {
                if s.source == super::super::Source::Passage {
                    p.get(s.start..s.end)
                } else {
                    None
                }
            };
            if [o.subject, o.counterparty]
                .into_iter()
                .flatten()
                .filter_map(named)
                .any(|s| owners.contains(&s.to_lowercase()))
            {
                14
            } else if o.subject.and_then(named).is_some_and(|s| {
                s.chars().next().is_some_and(char::is_uppercase)
                    && !matches!(
                        s,
                        "He" | "She" | "They" | "It" | "On" | "Then" | "If" | "The" | "A" | "An"
                    )
            }) {
                -18
            } else {
                0
            }
        })
        .collect()
}
pub fn propose_ranked(
    q: &str,
    p: &str,
    source: &ScalarInventory,
    model: Option<&ActionModel>,
) -> ProposalBatch {
    propose_internal(q, p, source, model, false, false)
}
fn propose_internal(
    q: &str,
    p: &str,
    source: &ScalarInventory,
    model: Option<&ActionModel>,
    diverse: bool,
    source_diverse: bool,
) -> ProposalBatch {
    let cues = if diverse {
        goal_owner_cues(q, p, source)
    } else {
        vec![0; source.candidates.len()]
    };
    let mut retained = vec![];
    let mut scalars = vec![];
    let mut observation_ids = vec![];
    let mut total = 0;
    for (i, c) in source.candidates.iter().enumerate() {
        if let Some(s) = c.candidate.filter(|&s| numeric_source(s)) {
            total += 1;
            if scalars.len() < MAX_INPUTS {
                scalars.push(s);
                observation_ids.push(i);
            }
        }
    }
    let mut batch = ProposalBatch {
        proposals: vec![],
        observed_inputs: total,
        examined: 0,
        rejected_arithmetic: 0,
        truncated: total > MAX_INPUTS,
        search_limited: true,
        admissible: false,
    };
    if total > MAX_INPUTS {
        return batch;
    } // no silent pruning of source facts
    let context = model.and_then(|m| m.context(q, p, source));
    let leaves: Vec<_> = (0..scalars.len()).map(Expr::Leaf).collect();
    let mut frontier = leaves.clone();
    let mut seen = HashSet::new();
    for _ in 0..MAX_DEPTH {
        let mut next = Vec::<((i64, i64), Expr, ProgramProposal)>::new();
        let operands: Vec<_> = leaves
            .iter()
            .chain(&frontier)
            .cloned()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        'enumerate: for a in &frontier {
            for b in &operands {
                for (op, x, y) in [
                    (Op::Add, a, b),
                    (Op::Mul, a, b),
                    (Op::Sub, a, b),
                    (Op::Sub, b, a),
                    (Op::Div, a, b),
                    (Op::Div, b, a),
                ] {
                    let expr = Expr::binary(op, x.clone(), y.clone());
                    if expr.size() > MAX_DEPTH || !seen.insert(expr.clone()) {
                        continue;
                    }
                    if batch.examined >= MAX_EXAMINED {
                        batch.truncated = true;
                        break 'enumerate;
                    }
                    batch.examined += 1;
                    let program = expr.program(&scalars, source.french);
                    let checked = program.solve(q, p).and_then(|c| {
                        program.verify(q, p, &c)?;
                        Ok(c)
                    });
                    match checked {
                        Ok(certificate) => {
                            let (base_rank, source_indices) =
                                structural_rank(&expr, &observation_ids, source);
                            let rank =
                                base_rank + source_indices.iter().map(|&i| cues[i]).sum::<i64>();
                            let learned_rank = model.map(|m| {
                                m.score(q, p, &expr, &observation_ids, source, context.as_ref())
                            });
                            let item = ProgramProposal {
                                program,
                                certificate,
                                source_indices,
                                structural_rank: rank,
                                learned_rank,
                            };
                            next.push(((learned_rank.unwrap_or(0), rank), expr, item));
                        }
                        Err(
                            ProblemError::Arithmetic
                            | ProblemError::Dimension
                            | ProblemError::Source
                            | ProblemError::Shape
                            | ProblemError::Certificate
                            | ProblemError::Domain
                            | ProblemError::Inconsistent
                            | ProblemError::Underdetermined,
                        ) => batch.rejected_arithmetic += 1,
                    }
                }
            }
        }
        next.sort_by(|(a, x, _), (b, y, _)| b.cmp(a).then_with(|| x.cmp(y)));
        if diverse {
            next = if source_diverse {
                select_source_diverse(next, MAX_BEAM)
            } else {
                select_diverse(next, MAX_BEAM)
            };
        } else {
            next.truncate(MAX_BEAM);
        }
        frontier = next.iter().map(|(_, x, _)| x.clone()).collect();
        if diverse {
            retained.extend(next);
        } else {
            batch.proposals.extend(next.into_iter().map(|(_, _, p)| p));
        }
        if frontier.is_empty() || batch.truncated {
            break;
        }
    }
    if diverse {
        retained.sort_by(|(a, x, _), (b, y, _)| b.cmp(a).then_with(|| x.cmp(y)));
        batch.proposals = if source_diverse {
            select_source_diverse(retained, MAX_BEAM)
        } else {
            select_diverse(retained, MAX_BEAM)
        }
        .into_iter()
        .map(|(_, _, p)| p)
        .collect();
        return batch;
    }
    batch.proposals.sort_by(|a, b| {
        b.learned_rank
            .cmp(&a.learned_rank)
            .then_with(|| b.structural_rank.cmp(&a.structural_rank))
            .then_with(|| {
                a.certificate
                    .program_sha256
                    .cmp(&b.certificate.program_sha256)
            })
    });
    batch.proposals.truncate(MAX_BEAM);
    batch
}

#[cfg(test)]
mod source_diversity_tests {
    use super::*;
    #[test]
    fn preserves_distinct_occurrences_after_structural_family_coverage() {
        let make = |a, b| Expr::binary(Op::Sub, Expr::Leaf(a), Expr::Leaf(b));
        let rows = vec![
            ((3, 0), make(0, 1), 0),
            ((2, 0), make(1, 0), 1),
            ((1, 0), make(0, 2), 2),
        ];
        assert_eq!(
            select_diverse(rows.clone(), 2)
                .into_iter()
                .map(|r| r.2)
                .collect::<Vec<_>>(),
            vec![0, 1]
        );
        assert_eq!(
            select_source_diverse(rows, 2)
                .into_iter()
                .map(|r| r.2)
                .collect::<Vec<_>>(),
            vec![0, 2]
        );
    }
}

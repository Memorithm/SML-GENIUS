//! Lossless source-observation handoff: original IDs, exact source spans,
//! local rate evidence plus typed quantity dependencies. Alternative
//! interpretations remain candidates; no semantic admission.
use super::{local_rate_witness as rates, obligation_reader};
use crate::episodic::operations::extended::ir::{
    characterization::{
        goal_contract, goal_inventory,
        grounded_problem::{inventory, GroundedScalar, ScalarSource},
        grounded_program::{GroundedProgram, Op, ProgramCertificate, ProgramNode},
        problem::Evidence,
        rate_inventory, relation_algebra, relation_graph,
    },
    Source, Span,
};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
#[derive(Clone, Debug, Serialize)]
pub struct Slot {
    id: usize,
    number: Span,
    scalar: Option<GroundedScalar>,
    dimension: Option<String>,
    item: Option<Span>,
    actor: Option<Span>,
    peer: Option<Span>,
    predicate: Option<Span>,
    kind: &'static str,
    role_status: &'static str,
    rate_ids: Vec<usize>,
    goal_candidate: bool,
    admissible: bool,
}
#[derive(Debug, Serialize)]
pub struct Edge {
    rate: usize,
    observation: Option<usize>,
    from: String,
    to: String,
    source: rates::Frame,
    context_review: bool,
    witness_index: usize,
}
fn raw<'a>(s: Span, q: &'a str, p: &'a str) -> Option<&'a str> {
    let t = if s.source == Source::Question { q } else { p };
    t.get(s.start..s.end)
}
fn s(part: bool, r: [usize; 2]) -> Span {
    Span {
        source: if part {
            Source::Question
        } else {
            Source::Passage
        },
        start: r[0],
        end: r[1],
    }
}
fn norm(v: &str) -> Option<String> {
    let ts: Vec<_> = v.split_whitespace().map(|w| w.to_lowercase()).collect();
    if ts.is_empty()
        || ts.len() > 6
        || ts.iter().any(|w| {
            matches!(
                w.as_str(),
                "more"
                    | "less"
                    | "fewer"
                    | "times"
                    | "about"
                    | "almost"
                    | "not"
                    | "the"
                    | "a"
                    | "an"
                    | "it"
                    | "they"
                    | "them"
                    | "he"
                    | "she"
                    | "that"
                    | "which"
            )
        })
    {
        return None;
    }
    let text = ts.join(" ");
    if matches!(text.as_str(), "$" | "dollar" | "dollars" | "money" | "usd") {
        return Some("currency:usd".into());
    }
    if text
        .chars()
        .any(|c| !c.is_alphabetic() && !matches!(c, ' ' | '-'))
    {
        return None;
    }
    let mut ts = ts;
    let i = ts.iter().position(|x| x == "of").unwrap_or(ts.len());
    if i == 0 {
        return None;
    }
    let h = &ts[i - 1];
    let h = if let Some(x) = h.strip_suffix("ies") {
        format!("{x}y")
    } else if let Some(x) = h.strip_suffix("es") {
        if x.ends_with("ch") || x.ends_with("sh") || x.ends_with("ss") || x.ends_with('x') {
            x.to_owned()
        } else {
            h.strip_suffix('s').unwrap_or(h).to_owned()
        }
    } else if h.ends_with('s') && !h.ends_with("ss") && !h.ends_with("us") {
        h.strip_suffix('s').unwrap_or(h).to_owned()
    } else {
        h.clone()
    };
    ts[i - 1] = h;
    Some(ts.join(" "))
}
fn category(w: Option<&str>) -> &'static str {
    match w.map(str::to_lowercase).as_deref() {
        Some("has" | "have" | "had" | "owns" | "owned" | "contains" | "holds" | "possède") => {
            "snapshot"
        }
        Some(
            "buys" | "buy" | "bought" | "earns" | "earned" | "found" | "finds" | "gets" | "got"
            | "added" | "produces" | "made" | "makes" | "collected",
        ) => "gain",
        Some(
            "lost" | "loses" | "spent" | "spends" | "ate" | "eats" | "sold" | "sells" | "used"
            | "uses" | "removed",
        ) => "loss",
        Some(
            "gave" | "gives" | "give" | "sent" | "sends" | "donated" | "received" | "receives"
            | "receive" | "donne" | "reçoit",
        ) => "transfer",
        Some("needs" | "need" | "requires" | "require" | "took" | "takes") => "requirement",
        Some("cost" | "costs" | "paid" | "pay" | "pays") => "cost",
        _ => "unknown",
    }
}
fn local_role_status(slot: &Slot, q: &str, p: &str) -> &'static str {
    if slot.scalar.is_none() {
        return "unreconstructed";
    }
    let Some(item) = slot.item else {
        return "unresolved_item";
    };
    if item.source != slot.number.source || raw(item, q, p).and_then(norm).is_none() {
        return "unresolved_item";
    }
    let Some(pred) = slot.predicate else {
        return "unresolved_predicate";
    };
    if pred.source != slot.number.source || slot.kind == "unknown" || pred.end > slot.number.start {
        return "unresolved_predicate";
    }
    let Some(actor) = slot.actor else {
        return "unresolved_actor";
    };
    if actor.source != pred.source || actor.end > pred.start {
        return "unresolved_actor";
    }
    let text = if actor.source == Source::Question {
        q
    } else {
        p
    };
    let Some(gap) = text.get(actor.end..pred.start) else {
        return "unresolved_actor";
    };
    if !gap.chars().all(char::is_whitespace) {
        return "unresolved_actor";
    }
    if slot.kind == "transfer" && slot.peer.is_none() {
        return "unresolved_peer";
    }
    "locally_anchored_candidate"
}
#[derive(Debug, Serialize)]
pub struct Direct {
    start_observation: usize,
    rate_path: Vec<(usize, bool)>,
    program: GroundedProgram,
    certificate: ProgramCertificate,
    value: String,
    admissible: bool,
}
fn scalar_from(s: Span, q: &str, p: &str) -> Option<GroundedScalar> {
    let t = raw(s, q, p)?;
    let e = Evidence {
        question: s.source == Source::Question,
        start: s.start,
        end: s.end,
    };
    if t.is_empty() || t.contains('%') || t.contains('$') {
        return None;
    }
    let source = if t.bytes().any(|b| b.is_ascii_digit()) {
        ScalarSource::Number { number: e }
    } else {
        ScalarSource::NumberWord { word: e }
    };
    Some(GroundedScalar {
        source,
        negate: false,
    })
}
fn append_leaf(nodes: &mut Vec<ProgramNode>, s: GroundedScalar) -> usize {
    let i = nodes.len();
    nodes.push(ProgramNode::Source { scalar: s });
    i
}
fn append_op(nodes: &mut Vec<ProgramNode>, op: Op, a: usize, b: usize) -> usize {
    let i = nodes.len();
    nodes.push(ProgramNode::Binary {
        op,
        left: a,
        right: b,
    });
    i
}
/// Candidate closure is over the complete connected component, retaining
/// direction on the original edges. Reverse rate use is division, not a
/// semantic reversal. Each type is visited at most once.
fn closure_types(edges: &[Edge], goal: Option<&str>) -> (BTreeSet<String>, BTreeSet<usize>) {
    let mut adjacency: BTreeMap<&str, Vec<(usize, &str)>> = BTreeMap::new();
    for e in edges {
        adjacency.entry(&e.from).or_default().push((e.rate, &e.to));
        adjacency.entry(&e.to).or_default().push((e.rate, &e.from));
    }
    let mut types = BTreeSet::new();
    let mut rates = BTreeSet::new();
    let Some(g) = goal else { return (types, rates) };
    let mut pending = VecDeque::from([g]);
    types.insert(g.to_owned());
    while let Some(at) = pending.pop_front() {
        for &(id, next) in adjacency.get(at).into_iter().flatten() {
            rates.insert(id);
            if types.insert(next.to_owned()) {
                pending.push_back(next);
            }
        }
    }
    (types, rates)
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SearchStatus {
    GoalUnresolved,
    NotReconstructed,
    RateSource,
    UnresolvedItem,
    AlreadyTarget,
    EdgeBudget,
    WorkBudget,
    DepthBudget,
    NoPath,
    Ambiguous,
    Candidate,
}
#[derive(Debug, Serialize)]
pub struct SearchReceipt {
    pub observation: usize,
    pub status: SearchStatus,
    pub checks: usize,
    pub transported: usize,
    pub arithmetic_refused: usize,
    pub candidate_budget_exhausted: bool,
}
struct Paths {
    candidates: Vec<Vec<(usize, bool)>>,
    status: SearchStatus,
    checks: usize,
}
fn paths(edges: &[Edge], from: &str, to: &str) -> Paths {
    let mut found = vec![];
    let mut queue = vec![(from.to_owned(), vec![], BTreeSet::from([from.to_owned()]))];
    let mut checks = 0;
    let mut depth_truncated = false;
    while let Some((at, path, seen)) = queue.pop() {
        if at == to && !path.is_empty() {
            found.push(path);
            if found.len() > 4 {
                return Paths {
                    candidates: found,
                    status: SearchStatus::Ambiguous,
                    checks,
                };
            }
            continue;
        }
        for e in edges {
            if path.len() == 4 {
                // A deeper continuation may exist: report it, never claim exhaustive uniqueness.
                let next = if e.from == at {
                    Some(&e.to)
                } else if e.to == at {
                    Some(&e.from)
                } else {
                    None
                };
                if e.observation.is_some() && next.is_some_and(|x| !seen.contains(x)) {
                    depth_truncated = true
                }
                continue;
            }
            checks += 1;
            if checks > 512 {
                return Paths {
                    candidates: found,
                    status: SearchStatus::WorkBudget,
                    checks,
                };
            }
            let (next, forward) = if e.from == at {
                (&e.to, true)
            } else if e.to == at {
                (&e.from, false)
            } else {
                continue;
            };
            if seen.contains(next) || e.observation.is_none() {
                continue;
            }
            let mut p = path.clone();
            p.push((e.rate, forward));
            let mut x = seen.clone();
            x.insert(next.clone());
            queue.push((next.clone(), p, x));
        }
    }
    let status = if found.len() > 1 {
        SearchStatus::Ambiguous
    } else if depth_truncated {
        SearchStatus::DepthBudget
    } else if found.is_empty() {
        SearchStatus::NoPath
    } else {
        SearchStatus::Candidate
    };
    Paths {
        candidates: found,
        status,
        checks,
    }
}
fn compile_path(
    q: &str,
    p: &str,
    slot: &Slot,
    edges: &[Edge],
    path: Vec<(usize, bool)>,
) -> Option<Direct> {
    let s0 = scalar_from(slot.number, q, p)?;
    let mut nodes = vec![];
    let mut root = append_leaf(&mut nodes, s0);
    let mut valid = true;
    let mut sources = BTreeSet::from([slot.id]);
    for &(j, forward) in &path {
        let e = &edges[j];
        let f = &e.source;
        let Some(source) = e.observation else {
            valid = false;
            break;
        };
        if !sources.insert(source) {
            valid = false;
            break;
        }
        let Some(s1) = scalar_from(s(f.question, f.amount), q, p) else {
            valid = false;
            break;
        };
        let mut rate = append_leaf(&mut nodes, s1);
        if let Some(d) = f.denominator_amount {
            let Some(s2) = scalar_from(s(f.question, d), q, p) else {
                valid = false;
                break;
            };
            let den = append_leaf(&mut nodes, s2);
            rate = append_op(&mut nodes, Op::Div, rate, den);
        }
        root = append_op(
            &mut nodes,
            if forward { Op::Mul } else { Op::Div },
            root,
            rate,
        );
    }
    if !valid {
        return None;
    }
    let program = GroundedProgram {
        french: false,
        nodes,
        root,
    };
    let c = program.solve(q, p).ok()?;
    program.verify(q, p, &c).ok()?;
    Some(Direct {
        start_observation: slot.id,
        rate_path: path,
        value: c.values[root].value.clone(),
        program,
        certificate: c,
        admissible: false,
    })
}
fn compile(
    q: &str,
    p: &str,
    slots: &[Slot],
    edges: &[Edge],
    goal: &str,
) -> (Vec<Direct>, Vec<SearchReceipt>) {
    let mut out = vec![];
    let mut search = vec![];
    let mut deferred = vec![];
    for slot in slots {
        let early = if slot.scalar.is_none() {
            Some(SearchStatus::NotReconstructed)
        } else if !slot.rate_ids.is_empty() {
            Some(SearchStatus::RateSource)
        } else if edges.len() > 16 {
            Some(SearchStatus::EdgeBudget)
        } else {
            None
        };
        let from = slot.item.and_then(|x| raw(x, q, p)).and_then(norm);
        let early = early.or_else(|| match from.as_deref() {
            None => Some(SearchStatus::UnresolvedItem),
            Some(x) if x == goal => Some(SearchStatus::AlreadyTarget),
            _ => None,
        });
        if let Some(status) = early {
            search.push(SearchReceipt {
                observation: slot.id,
                status,
                checks: 0,
                transported: 0,
                arithmetic_refused: 0,
                candidate_budget_exhausted: false,
            });
            continue;
        }
        let result = paths(edges, from.as_deref().expect("checked above"), goal);
        let ri = search.len();
        search.push(SearchReceipt {
            observation: slot.id,
            status: result.status,
            checks: result.checks,
            transported: 0,
            arithmetic_refused: 0,
            candidate_budget_exhausted: false,
        });
        let mut paths = result.candidates;
        // Preserve the original single-path lane first; defer other alternatives
        // until every source occurrence has had the same opportunity.
        if paths.len() == 1 && result.status != SearchStatus::WorkBudget {
            if out.len() >= 8 {
                search[ri].candidate_budget_exhausted = true;
                continue;
            }
            if let Some(d) = compile_path(q, p, slot, edges, paths.pop().expect("one path")) {
                out.push(d);
                search[ri].transported += 1;
            } else {
                search[ri].arithmetic_refused += 1;
            }
        } else if !paths.is_empty() {
            deferred.push((slot, ri, VecDeque::from(paths)))
        }
    }
    // Same eight-program global cap, round-robin across source occurrences.
    // Contradictory alternatives remain explicitly ambiguous or truncated.
    let mut pending = VecDeque::from(deferred);
    while let Some((slot, ri, mut paths)) = pending.pop_front() {
        if out.len() >= 8 {
            search[ri].candidate_budget_exhausted = true;
            continue;
        }
        if let Some(path) = paths.pop_front() {
            if let Some(d) = compile_path(q, p, slot, edges, path) {
                out.push(d);
                search[ri].transported += 1;
            } else {
                search[ri].arithmetic_refused += 1;
            }
        }
        if !paths.is_empty() {
            pending.push_back((slot, ri, paths))
        }
    }
    (out, search)
}
/// Native transport report. The exact inventory is deliberately retained:
/// the geometric/type projection is not a substitute for source provenance.
#[derive(Debug, Serialize)]
pub struct FlowReport {
    pub inventory: super::grounded_problem::ScalarInventory,
    pub slots: Vec<Slot>,
    pub rates: rates::Report,
    pub edges: Vec<Edge>,
    pub prior_dependencies: BTreeSet<usize>,
    pub goal_dependencies: BTreeSet<usize>,
    pub combined_dependencies: BTreeSet<usize>,
    pub goal: Option<String>,
    pub direct: Vec<Direct>,
    pub path_search: Vec<SearchReceipt>,
    pub goal_types: BTreeSet<String>,
    pub goal_rates: BTreeSet<usize>,
    pub untyped_verified_rates: Vec<usize>,
    pub closure: obligation_reader::Audit,
    pub unmatched_rate: usize,
    pub ambiguous_rate: usize,
    pub admissible: bool,
}
pub fn audit(q: &str, p: &str) -> Option<FlowReport> {
    let inv = inventory(q, p).ok()?;
    let g = goal_inventory::suggest(q, p, &inv);
    let contract = goal_contract::suggest(q, &g);
    let prior_rates = rate_inventory::suggest(q, p, &inv);
    let prior_graph = relation_graph::build(q, p, &inv, Some(&g), &prior_rates);
    let prior_deps = relation_algebra::audit(&prior_graph);

    let mut slots: Vec<_> = inv
        .candidates
        .iter()
        .enumerate()
        .map(|(id, x)| {
            let o = &x.observation;
            let mut z = Slot {
                id,
                number: o.number,
                scalar: x.candidate,
                dimension: x.dimension.clone(),
                item: o.item,
                actor: o.subject,
                peer: o.counterparty,
                predicate: o.predicate,
                kind: category(o.predicate.and_then(|s| raw(s, q, p))),
                role_status: "unknown",
                rate_ids: vec![],
                goal_candidate: false,
                admissible: false,
            };
            z.role_status = local_role_status(&z, q, p);
            z
        })
        .collect();
    let new_rate = rates::inspect(q, p);
    let mut edges = vec![];
    let mut unmatched = 0;
    let mut ambiguous = 0;
    for (witness_index, v) in new_rate.verified.iter().enumerate() {
        let f = &v.frame;
        let n = s(f.question, f.amount);
        let matches: Vec<_> = slots
            .iter()
            .filter(|z| z.number == n)
            .map(|z| z.id)
            .collect();
        let observation = if matches.len() == 1 {
            Some(matches[0])
        } else {
            if matches.is_empty() {
                unmatched += 1
            } else {
                ambiguous += 1
            }
            None
        };
        let text = if f.question { q } else { p };
        let (Some(from), Some(to)) = (
            text.get(f.denominator[0]..f.denominator[1]).and_then(norm),
            text.get(f.numerator[0]..f.numerator[1]).and_then(norm),
        ) else {
            continue;
        };
        let id = edges.len();
        if let Some(i) = observation {
            slots[i].rate_ids.push(id);
        }
        edges.push(Edge {
            rate: id,
            observation,
            from,
            to,
            source: f.clone(),
            context_review: true,
            witness_index,
        });
    }
    // Exact text/type links only: goal reverse closure over all rate alternatives.
    // No numeric equality, role guesses or pruning of unrelated source spans.
    let goal = contract
        .as_ref()
        .and_then(|c| c.target_phrase)
        .or(inv.target.item)
        .and_then(|x| raw(x, q, p))
        .and_then(norm);
    let (types, used_rates) = closure_types(&edges, goal.as_deref());
    let mut requires = BTreeSet::new();
    for slot in &mut slots {
        let item = slot.item.and_then(|x| raw(x, q, p)).and_then(norm);
        let direct = item.is_some_and(|x| types.contains(&x));
        let rate = slot.rate_ids.iter().any(|x| used_rates.contains(x));
        if direct || rate {
            slot.goal_candidate = true;
            requires.insert(slot.id);
        }
    }
    let prior: BTreeSet<_> = prior_deps
        .contexts
        .iter()
        .flat_map(|x| x.dependencies.iter().map(|d| d.observation))
        .collect();
    // Candidate dependencies from previous role graph remain unresolved, not
    // overwritten by the exact item/type projection.
    let combined: BTreeSet<_> = prior.union(&requires).copied().collect();
    let (direct, path_search) = goal.as_ref().map_or_else(
        || {
            (
                vec![],
                slots
                    .iter()
                    .map(|s| SearchReceipt {
                        observation: s.id,
                        status: SearchStatus::GoalUnresolved,
                        checks: 0,
                        transported: 0,
                        arithmetic_refused: 0,
                        candidate_budget_exhausted: false,
                    })
                    .collect(),
            )
        },
        |g| compile(q, p, &slots, &edges, g),
    );
    let typed: BTreeSet<_> = edges.iter().map(|e| e.witness_index).collect();
    let untyped_verified_rates = (0..new_rate.verified.len())
        .filter(|i| !typed.contains(i))
        .collect();
    let proposals: Vec<_> = direct
        .iter()
        .map(|d| (d.program.clone(), d.certificate.clone()))
        .collect();
    let closure = obligation_reader::audit_with_proposals(q, p, &proposals);
    Some(FlowReport {
        inventory: inv,
        slots,
        rates: new_rate,
        edges,
        prior_dependencies: prior,
        goal_dependencies: requires,
        combined_dependencies: combined,
        goal,
        direct,
        path_search,
        goal_types: types,
        goal_rates: used_rates,
        untyped_verified_rates,
        closure,
        unmatched_rate: unmatched,
        ambiguous_rate: ambiguous,
        admissible: false,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    fn edge(rate: usize, from: &str, to: &str) -> Edge {
        let r = rates::inspect("How many pencils?", "Each horse needs 3 gallons.");
        let frame = r.verified[0].frame.clone();
        Edge {
            rate,
            observation: Some(rate),
            from: from.into(),
            to: to.into(),
            source: frame,
            context_review: true,
            witness_index: rate,
        }
    }
    #[test]
    fn inverse_and_long_dependency_paths_are_not_dropped() {
        let mut edges = Vec::new();
        for i in 0..12 {
            edges.push(edge(i, &format!("unit{i}"), &format!("unit{}", i + 1)));
        }
        let (types, rates) = closure_types(&edges, Some("unit0"));
        assert_eq!(types.len(), 13);
        assert_eq!(rates.len(), 12);
        let short = paths(&edges[..2], "unit2", "unit0");
        assert_eq!(short.candidates, vec![vec![(1, false), (0, false)]]);
        let long = paths(&edges, "unit0", "unit12");
        assert_eq!(long.status, SearchStatus::DepthBudget);
    }
    #[test]
    fn alternate_paths_are_explicitly_ambiguous() {
        let edges = vec![edge(0, "a", "b"), edge(1, "a", "c"), edge(2, "c", "b")];
        let r = paths(&edges, "a", "b");
        assert_eq!(r.status, SearchStatus::Ambiguous);
        assert_eq!(r.candidates.len(), 2);
    }
}

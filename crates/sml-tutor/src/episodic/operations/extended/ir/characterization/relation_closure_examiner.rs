//! Independent verification of reachable quantity vertices and minimality of
//! reported evidence sets, not a certificate of linguistic semantics or of
//! completeness of all alternative minimal supports.
use super::{
    relation_algebra_exact::Audit,
    relation_graph::{EdgeRole, SourceGraph, VertexRole},
};
use serde::Serialize;
use std::collections::{BTreeSet, VecDeque};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    IncompleteCandidate,
    InvalidGraph,
    InvalidEvidence,
    ResourceExhausted,
}
#[derive(Debug, Serialize)]
pub struct Receipt {
    pub reachability_and_minimality_verified: bool,
    pub verified_pairs: usize,
    pub verified_supports: usize,
    pub steps: usize,
    pub refusal: Option<Refusal>,
    pub semantic_verified: bool,
    pub admissible: bool,
}
type Result<T> = std::result::Result<T, Refusal>;
fn spend(b: &mut usize) -> Result<()> {
    *b = b.checked_sub(1).ok_or(Refusal::ResourceExhausted)?;
    Ok(())
}
fn adjacency(g: &SourceGraph, b: &mut usize) -> Result<Vec<Vec<(usize, usize)>>> {
    let mut adj = vec![vec![]; g.vertices.len()];
    let participant = |v| matches!(v, VertexRole::Actor | VertexRole::Counterparty);
    for (i, e) in g.edges.iter().enumerate() {
        spend(b)?;
        let a = g.vertices.get(e.from).ok_or(Refusal::InvalidGraph)?.role;
        let c = g.vertices.get(e.to).ok_or(Refusal::InvalidGraph)?.role;
        match e.role {
            EdgeRole::ProposedActor | EdgeRole::ProposedCounterparty => {
                if a != VertexRole::Event || !participant(c) {
                    return Err(Refusal::InvalidGraph);
                }
                adj[e.from].push((e.to, i));
                adj[e.to].push((e.from, i));
            }
            EdgeRole::SameEntityTextCandidate => {
                if !participant(a) || !participant(c) {
                    return Err(Refusal::InvalidGraph);
                }
                adj[e.from].push((e.to, i));
                adj[e.to].push((e.from, i));
            }
            EdgeRole::ObservedQuantity => {
                if a != VertexRole::Event || c != VertexRole::Quantity {
                    return Err(Refusal::InvalidGraph);
                }
                adj[e.from].push((e.to, i));
            }
            EdgeRole::GoalSourceCandidate if a == VertexRole::GoalOwner => {
                if !participant(c) {
                    return Err(Refusal::InvalidGraph);
                }
            }
            _ => {}
        }
    }
    Ok(adj)
}
fn reachable(
    g: &SourceGraph,
    adj: &[Vec<(usize, usize)>],
    anchor: usize,
    allowed: Option<&BTreeSet<usize>>,
    exclude: Option<usize>,
    budget: &mut usize,
) -> Result<BTreeSet<usize>> {
    let mut seen = BTreeSet::from([anchor]);
    let mut todo = VecDeque::from([anchor]);
    let mut quantities = BTreeSet::new();
    while let Some(v) = todo.pop_front() {
        spend(budget)?;
        if g.vertices[v].role == VertexRole::Quantity {
            quantities.insert(v);
            continue;
        }
        for &(to, id) in &adj[v] {
            spend(budget)?;
            if Some(id) == exclude || allowed.is_some_and(|s| !s.contains(&id)) {
                continue;
            }
            if seen.insert(to) {
                todo.push_back(to);
            }
        }
    }
    Ok(quantities)
}
fn examine(g: &SourceGraph, a: &Audit, b: &mut usize) -> Result<(usize, usize)> {
    if g.budget_exhausted
        || a.refusal.is_some()
        || !a.fixed_point
        || a.admissible
        || a.semantic_verified
    {
        return Err(Refusal::IncompleteCandidate);
    }
    let adj = adjacency(g, b)?;
    let mut expected = Vec::new();
    for (i, e) in g.edges.iter().enumerate() {
        spend(b)?;
        if e.role == EdgeRole::GoalSourceCandidate
            && g.vertices[e.from].role == VertexRole::GoalOwner
        {
            expected.push((i, e));
        }
    }
    if a.contexts.len() != expected.len() {
        return Err(Refusal::InvalidEvidence);
    }
    let mut supports = 0usize;
    let mut pairs = 0usize;
    for (c, (edge_id, e)) in a.contexts.iter().zip(expected) {
        spend(b)?;
        if (c.goal, c.anchor) != (e.from, e.to) {
            return Err(Refusal::InvalidEvidence);
        }
        let got: BTreeSet<_> = c.dependencies.iter().map(|d| d.quantity_vertex).collect();
        let want = reachable(g, &adj, c.anchor, None, None, b)?;
        if got != want || got.len() != c.dependencies.len() {
            return Err(Refusal::InvalidEvidence);
        }
        pairs = pairs
            .checked_add(got.len())
            .ok_or(Refusal::ResourceExhausted)?;
        for d in &c.dependencies {
            spend(b)?;
            let mut has_observation = false;
            for e in &g.edges {
                spend(b)?;
                if e.role == EdgeRole::ObservedQuantity
                    && e.to == d.quantity_vertex
                    && g.vertices[e.from].observation == Some(d.observation)
                {
                    has_observation = true;
                }
            }
            if !has_observation || d.evidence_alternatives.is_empty() {
                return Err(Refusal::InvalidEvidence);
            }
            let mut distinct = BTreeSet::new();
            for t in &d.evidence_alternatives {
                spend(b)?;
                if !t.windows(2).all(|p| p[0] < p[1])
                    || t.iter().any(|&i| i >= g.edges.len())
                    || !distinct.insert(t)
                {
                    return Err(Refusal::InvalidEvidence);
                }
                let s: BTreeSet<_> = t.iter().copied().collect();
                if !s.contains(&edge_id)
                    || !reachable(g, &adj, c.anchor, Some(&s), None, b)?
                        .contains(&d.quantity_vertex)
                {
                    return Err(Refusal::InvalidEvidence);
                }
                for &i in t {
                    spend(b)?;
                    if i != edge_id
                        && reachable(g, &adj, c.anchor, Some(&s), Some(i), b)?
                            .contains(&d.quantity_vertex)
                    {
                        return Err(Refusal::InvalidEvidence);
                    }
                }
                supports = supports.checked_add(1).ok_or(Refusal::ResourceExhausted)?;
            }
        }
    }
    Ok((pairs, supports))
}
pub fn verify(g: &SourceGraph, a: &Audit, steps: usize) -> Receipt {
    let mut b = steps;
    let (pairs, supports, refusal) = match examine(g, a, &mut b) {
        Ok((p, s)) => (p, s, None),
        Err(e) => (0, 0, Some(e)),
    };
    Receipt {
        reachability_and_minimality_verified: refusal.is_none(),
        verified_pairs: pairs,
        verified_supports: supports,
        steps: steps - b,
        refusal,
        semantic_verified: false,
        admissible: false,
    }
}

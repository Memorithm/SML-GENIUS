//! Exact typed provenance closure, proposed as an opt-in alternative to the
//! bounded u128 relation algebra. It never certifies source semantics.
use super::relation_algebra::{Context, Dependency};
use super::relation_graph::{EdgeRole, SourceGraph, VertexRole};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

/// Explicit caller-owned work and storage envelope, not representation caps.
/// Storage limits apply separately to each intermediate relation; products are
/// global across the entire attempt. All exhaustion refuses the whole result.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Limits {
    pub products: usize,
    pub terms_per_relation: usize,
    pub evidence_ids_per_relation: usize,
    pub output_contexts: usize,
    pub output_supports: usize,
    pub output_evidence_ids: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    InvalidGraph,
    IncompleteSource,
    ResourceExhausted,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Sort {
    Goal,
    Participant,
    Event,
    Quantity,
}

type Support = Vec<usize>;

fn subset(a: &[usize], b: &[usize]) -> bool {
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Less => return false,
            std::cmp::Ordering::Equal => {
                i += 1;
                j += 1;
            }
            std::cmp::Ordering::Greater => j += 1,
        }
    }
    i == a.len()
}

fn merge(a: &[usize], b: &[usize]) -> Support {
    let (mut i, mut j) = (0, 0);
    let mut out = Vec::new();
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Less => {
                out.push(a[i]);
                i += 1;
            }
            std::cmp::Ordering::Equal => {
                out.push(a[i]);
                i += 1;
                j += 1;
            }
            std::cmp::Ordering::Greater => {
                out.push(b[j]);
                j += 1;
            }
        }
    }
    out.extend_from_slice(&a[i..]);
    out.extend_from_slice(&b[j..]);
    out
}

#[derive(Clone, Debug)]
struct Relation {
    from: Sort,
    to: Sort,
    cells: BTreeMap<(usize, usize), BTreeSet<Support>>,
    terms: usize,
    evidence_ids: usize,
}

type Result<T> = std::result::Result<T, Refusal>;

impl Relation {
    fn new(from: Sort, to: Sort) -> Self {
        Self {
            from,
            to,
            cells: BTreeMap::new(),
            terms: 0,
            evidence_ids: 0,
        }
    }

    fn insert(&mut self, a: usize, b: usize, term: Support, limits: Limits) -> Result<bool> {
        let terms = self.cells.entry((a, b)).or_default();
        if terms.iter().any(|t| subset(t, &term)) {
            return Ok(false);
        }
        let mut removed = 0usize;
        let mut removed_ids = 0usize;
        for t in terms.iter().filter(|t| subset(&term, t)) {
            removed += 1;
            removed_ids = removed_ids
                .checked_add(t.len())
                .ok_or(Refusal::ResourceExhausted)?;
        }
        let count = self
            .terms
            .checked_sub(removed)
            .and_then(|n| n.checked_add(1))
            .ok_or(Refusal::ResourceExhausted)?;
        let ids = self
            .evidence_ids
            .checked_sub(removed_ids)
            .and_then(|n| n.checked_add(term.len()))
            .ok_or(Refusal::ResourceExhausted)?;
        if count > limits.terms_per_relation || ids > limits.evidence_ids_per_relation {
            return Err(Refusal::ResourceExhausted);
        }
        terms.retain(|t| !subset(&term, t));
        terms.insert(term);
        self.terms = count;
        self.evidence_ids = ids;
        Ok(true)
    }

    fn converse(&self) -> Self {
        Self {
            from: self.to,
            to: self.from,
            cells: self
                .cells
                .iter()
                .map(|(&(a, b), t)| ((b, a), t.clone()))
                .collect(),
            terms: self.terms,
            evidence_ids: self.evidence_ids,
        }
    }

    fn join(&self, rhs: &Self, limits: Limits, remaining: &mut usize) -> Result<Self> {
        if self.to != rhs.from {
            return Err(Refusal::InvalidGraph);
        }
        let mut out = Self::new(self.from, rhs.to);
        for (&(a, b), left) in &self.cells {
            for (&(c, d), right) in rhs.cells.range((b, 0)..=(b, usize::MAX)) {
                if c != b {
                    return Err(Refusal::InvalidGraph);
                }
                for l in left {
                    for r in right {
                        *remaining = remaining.checked_sub(1).ok_or(Refusal::ResourceExhausted)?;
                        out.insert(a, d, merge(l, r), limits)?;
                    }
                }
            }
        }
        Ok(out)
    }

    fn union(&mut self, rhs: &Self, limits: Limits) -> Result<bool> {
        if self.from != rhs.from || self.to != rhs.to {
            return Err(Refusal::InvalidGraph);
        }
        let mut changed = false;
        for (&(a, b), ts) in &rhs.cells {
            for t in ts {
                changed |= self.insert(a, b, t.clone(), limits)?;
            }
        }
        Ok(changed)
    }
}

#[derive(Debug, Serialize)]
pub struct Audit {
    pub contexts: Vec<Context>,
    pub products: usize,
    pub closure_rounds: usize,
    pub fixed_point: bool,
    pub refusal: Option<Refusal>,
    pub semantic_verified: bool,
    pub admissible: bool,
}

fn calculate(
    g: &SourceGraph,
    limits: Limits,
    remaining: &mut usize,
    rounds: &mut usize,
) -> Result<Vec<Context>> {
    if g.budget_exhausted {
        return Err(Refusal::IncompleteSource);
    }
    let mut role = Relation::new(Sort::Event, Sort::Participant);
    let mut quantity = Relation::new(Sort::Event, Sort::Quantity);
    let mut identity = Relation::new(Sort::Participant, Sort::Participant);
    let mut anchors = Vec::new();
    let mut observations = BTreeMap::new();
    let participant = |v| matches!(v, VertexRole::Actor | VertexRole::Counterparty);
    for (i, e) in g.edges.iter().enumerate() {
        let a = g.vertices.get(e.from).ok_or(Refusal::InvalidGraph)?.role;
        let b = g.vertices.get(e.to).ok_or(Refusal::InvalidGraph)?.role;
        match e.role {
            EdgeRole::ProposedActor | EdgeRole::ProposedCounterparty => {
                if a != VertexRole::Event || !participant(b) {
                    return Err(Refusal::InvalidGraph);
                }
                role.insert(e.from, e.to, vec![i], limits)?;
            }
            EdgeRole::ObservedQuantity => {
                if a != VertexRole::Event || b != VertexRole::Quantity {
                    return Err(Refusal::InvalidGraph);
                }
                let observation = g.vertices[e.from]
                    .observation
                    .ok_or(Refusal::InvalidGraph)?;
                if observations
                    .insert(e.to, observation)
                    .is_some_and(|o| o != observation)
                {
                    return Err(Refusal::InvalidGraph);
                }
                quantity.insert(e.from, e.to, vec![i], limits)?;
            }
            EdgeRole::SameEntityTextCandidate => {
                if !participant(a) || !participant(b) {
                    return Err(Refusal::InvalidGraph);
                }
                identity.insert(e.from, e.to, vec![i], limits)?;
                identity.insert(e.to, e.from, vec![i], limits)?;
            }
            EdgeRole::GoalSourceCandidate if a == VertexRole::GoalOwner => {
                if !participant(b) {
                    return Err(Refusal::InvalidGraph);
                }
                anchors.push((e.from, e.to, i));
            }
            _ => {}
        }
    }
    for (i, v) in g.vertices.iter().enumerate() {
        if participant(v.role) {
            identity.insert(i, i, vec![], limits)?;
        }
    }
    let event_from_participant = role.converse();
    let mut step = identity;
    step.union(
        &event_from_participant.join(&role, limits, remaining)?,
        limits,
    )?;
    let mut contexts = Vec::new();
    let (mut output_supports, mut output_evidence_ids) = (0usize, 0usize);
    if anchors.len() > limits.output_contexts {
        return Err(Refusal::ResourceExhausted);
    }
    for (goal, anchor, id) in anchors {
        let mut reach = Relation::new(Sort::Goal, Sort::Participant);
        reach.insert(goal, anchor, vec![id], limits)?;
        loop {
            let extended = reach.join(&step, limits, remaining)?;
            *rounds = rounds.checked_add(1).ok_or(Refusal::ResourceExhausted)?;
            if !reach.union(&extended, limits)? {
                break;
            }
        }
        let result = reach
            .join(&event_from_participant, limits, remaining)?
            .join(&quantity, limits, remaining)?;
        output_supports = output_supports
            .checked_add(result.terms)
            .ok_or(Refusal::ResourceExhausted)?;
        output_evidence_ids = output_evidence_ids
            .checked_add(result.evidence_ids)
            .ok_or(Refusal::ResourceExhausted)?;
        if output_supports > limits.output_supports
            || output_evidence_ids > limits.output_evidence_ids
        {
            return Err(Refusal::ResourceExhausted);
        }
        let dependencies = result
            .cells
            .into_iter()
            .map(|((_, q), terms)| {
                Ok(Dependency {
                    observation: *observations.get(&q).ok_or(Refusal::InvalidGraph)?,
                    quantity_vertex: q,
                    evidence_alternatives: terms.into_iter().collect(),
                })
            })
            .collect::<Result<Vec<_>>>()?;
        contexts.push(Context {
            goal,
            anchor,
            dependencies,
        });
    }
    Ok(contexts)
}

/// Fully converge or refuse. Partial intermediate computations are never
/// returned as completed contexts, regardless of how much work succeeded.
pub fn audit(g: &SourceGraph, limits: Limits) -> Audit {
    let mut remaining = limits.products;
    let mut rounds = 0;
    let (contexts, refusal) = match calculate(g, limits, &mut remaining, &mut rounds) {
        Ok(c) => (c, None),
        Err(e) => (Vec::new(), Some(e)),
    };
    Audit {
        contexts,
        products: limits.products - remaining,
        closure_rounds: rounds,
        fixed_point: refusal.is_none(),
        refusal,
        semantic_verified: false,
        admissible: false,
    }
}

#[cfg(test)]
mod tests {
    use super::super::relation_graph::{Edge, Vertex};
    use super::*;
    fn limits() -> Limits {
        Limits {
            products: 1_000_000,
            terms_per_relation: 20_000,
            evidence_ids_per_relation: 300_000,
            output_contexts: 100,
            output_supports: 20_000,
            output_evidence_ids: 300_000,
        }
    }
    fn vertex(g: &mut SourceGraph, role: VertexRole, observation: Option<usize>) -> usize {
        let n = g.vertices.len();
        g.vertices.push(Vertex {
            role,
            span: None,
            observation,
        });
        n
    }
    fn edge(g: &mut SourceGraph, from: usize, to: usize, role: EdgeRole) -> usize {
        let i = g.edges.len();
        g.edges.push(Edge { from, to, role });
        i
    }
    fn graph() -> SourceGraph {
        SourceGraph {
            vertices: vec![],
            edges: vec![],
            budget_exhausted: false,
            semantic_verified: false,
        }
    }
    /// Independent finite path oracle: traverse typed undirected role and
    /// identity edges, add quantity only at a terminal event, enumerate all
    /// simple paths. Any walk with a repeated vertex contains a cycle whose
    /// removal cannot add evidence, hence cannot improve minimal support.
    fn paths(
        g: &SourceGraph,
        anchor: usize,
        goal_edge: usize,
    ) -> BTreeMap<usize, BTreeSet<Support>> {
        fn walk(
            g: &SourceGraph,
            v: usize,
            seen: &mut BTreeSet<usize>,
            p: &mut Vec<usize>,
            out: &mut BTreeMap<usize, BTreeSet<Support>>,
        ) {
            for (i, e) in g.edges.iter().enumerate() {
                if e.role == EdgeRole::ObservedQuantity && e.from == v {
                    let mut term = p.clone();
                    term.push(i);
                    term.sort_unstable();
                    term.dedup();
                    out.entry(e.to).or_default().insert(term);
                }
                if !matches!(
                    e.role,
                    EdgeRole::ProposedActor
                        | EdgeRole::ProposedCounterparty
                        | EdgeRole::SameEntityTextCandidate
                ) {
                    continue;
                }
                let next = if e.from == v {
                    Some(e.to)
                } else if e.to == v {
                    Some(e.from)
                } else {
                    None
                };
                if let Some(n) = next {
                    if seen.insert(n) {
                        p.push(i);
                        walk(g, n, seen, p, out);
                        p.pop();
                        seen.remove(&n);
                    }
                }
            }
        }
        let mut out = BTreeMap::new();
        walk(
            g,
            anchor,
            &mut BTreeSet::from([anchor]),
            &mut vec![goal_edge],
            &mut out,
        );
        for ts in out.values_mut() {
            let all = ts.clone();
            ts.retain(|t| {
                !all.iter()
                    .any(|a| a != t && a.iter().all(|i| t.contains(i)))
            });
        }
        out
    }

    fn actual(a: &Audit) -> BTreeMap<usize, BTreeSet<Support>> {
        a.contexts[0]
            .dependencies
            .iter()
            .map(|d| {
                (
                    d.quantity_vertex,
                    d.evidence_alternatives.iter().cloned().collect(),
                )
            })
            .collect()
    }
    fn chain(n: usize) -> (SourceGraph, usize, usize, usize) {
        let mut g = graph();
        let ps: Vec<_> = (0..n)
            .map(|_| vertex(&mut g, VertexRole::Actor, None))
            .collect();
        for p in ps.windows(2) {
            edge(&mut g, p[0], p[1], EdgeRole::SameEntityTextCandidate);
        }
        let e = vertex(&mut g, VertexRole::Event, Some(0));
        let q = vertex(&mut g, VertexRole::Quantity, None);
        edge(&mut g, e, ps[n - 1], EdgeRole::ProposedActor);
        edge(&mut g, e, q, EdgeRole::ObservedQuantity);
        let goal = vertex(&mut g, VertexRole::GoalOwner, None);
        let i = edge(&mut g, goal, ps[0], EdgeRole::GoalSourceCandidate);
        (g, ps[0], i, q)
    }

    #[test]
    fn true_closure_reaches_beyond_four_rounds_and_refuses_exhaustion() {
        let (g, a, i, q) = chain(7);
        let old = super::super::relation_algebra::audit(&g);
        assert!(old.contexts[0].dependencies.is_empty());
        assert!(!old.budget_exhausted);
        let new = audit(&g, limits());
        assert!(new.fixed_point && new.closure_rounds > 4 && !new.admissible);
        assert_eq!(actual(&new), paths(&g, a, i));
        assert!(actual(&new).contains_key(&q));
        let stopped = audit(
            &g,
            Limits {
                products: 1,
                ..limits()
            },
        );
        assert_eq!(stopped.refusal, Some(Refusal::ResourceExhausted));
        assert!(stopped.contexts.is_empty() && !stopped.fixed_point);
    }

    #[test]
    fn dynamic_support_preserves_edge_ids_above_127() {
        let (mut g, _, _, q) = chain(2);
        // Insert real irrelevant, disjoint source-order edges before the
        // relevant anchors to force their ordinals above u128's width.
        let before = g.edges.clone();
        g.edges.clear();
        let es: Vec<_> = (0..131)
            .map(|i| vertex(&mut g, VertexRole::Event, Some(i + 1)))
            .collect();
        for w in es.windows(2) {
            edge(&mut g, w[0], w[1], EdgeRole::SourceOrder);
        }
        g.edges.extend(before);
        let old = super::super::relation_algebra::audit(&g);
        assert!(old.budget_exhausted);
        let new = audit(&g, limits());
        assert!(new.fixed_point);
        let terms = &actual(&new)[&q];
        assert_eq!(terms, &BTreeSet::from([vec![130, 131, 132, 133]]));
        let mut g2 = g;
        g2.budget_exhausted = true;
        assert_eq!(
            audit(&g2, limits()).refusal,
            Some(Refusal::IncompleteSource)
        );
    }

    #[test]
    fn independent_paths_verify_alternatives_and_old_parity_on_small_graph() {
        let (mut g, a, i, q) = chain(3);
        // A second independent route, plus the same original goal anchor.
        let peer = vertex(&mut g, VertexRole::Actor, None);
        edge(&mut g, a, peer, EdgeRole::SameEntityTextCandidate);
        edge(&mut g, peer, 2, EdgeRole::SameEntityTextCandidate);
        let new = audit(&g, limits());
        assert!(new.fixed_point);
        assert_eq!(actual(&new), paths(&g, a, i));
        assert_eq!(actual(&new)[&q].len(), 2);
        let old = super::super::relation_algebra::audit(&g);
        assert!(!old.budget_exhausted && !old.malformed);
        let expected: BTreeMap<_, BTreeSet<_>> = old.contexts[0]
            .dependencies
            .iter()
            .map(|d| {
                (
                    d.quantity_vertex,
                    d.evidence_alternatives.iter().cloned().collect(),
                )
            })
            .collect();
        assert_eq!(actual(&new), expected);
        let failed = audit(
            &g,
            Limits {
                output_supports: 1,
                ..limits()
            },
        );
        assert_eq!(failed.refusal, Some(Refusal::ResourceExhausted));
        assert!(failed.contexts.is_empty());
    }
}

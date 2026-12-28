//! Source-grounded event/role graph, not a learned semantic relation proof.
//! Each node is an exact occurrence or an observation identity. Co-reference
//! and goal connections are explicit candidate edges, never merged by value.
use super::super::{Source, Span};
use super::{
    goal_inventory::{GoalInventory, GoalRole},
    grounded_problem::ScalarInventory,
    rate_inventory::RateCandidate,
};
use serde::Serialize;
const MAX_VERTICES: usize = 512;
const MAX_EDGES: usize = 1536;
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum VertexRole {
    Event,
    Quantity,
    Actor,
    Counterparty,
    Item,
    Predicate,
    Connector,
    GoalOwner,
    GoalItem,
    GoalUnit,
    GoalTemporal,
    GoalQualifier,
    RateDenominator,
    RateMarker,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeRole {
    ObservedQuantity,
    ProposedActor,
    ProposedCounterparty,
    ProposedItem,
    ObservedPredicate,
    ObservedConnector,
    SameEntityTextCandidate,
    SameItemTextCandidate,
    GoalSourceCandidate,
    RateDenominatorCandidate,
    RateMarkerCandidate,
    SourceOrder,
}
#[derive(Clone, Debug, Serialize)]
pub struct Vertex {
    pub role: VertexRole,
    pub span: Option<Span>,
    pub observation: Option<usize>,
}
#[derive(Clone, Debug, Serialize)]
pub struct Edge {
    pub from: usize,
    pub to: usize,
    pub role: EdgeRole,
}
#[derive(Debug, Serialize)]
pub struct SourceGraph {
    pub vertices: Vec<Vertex>,
    pub edges: Vec<Edge>,
    pub budget_exhausted: bool,
    pub semantic_verified: bool,
}
fn raw<'a>(s: Span, q: &'a str, p: &'a str) -> Option<&'a str> {
    match s.source {
        Source::Question => q,
        Source::Passage => p,
    }
    .get(s.start..s.end)
}
fn goal_role(r: GoalRole) -> VertexRole {
    match r {
        GoalRole::Owner => VertexRole::GoalOwner,
        GoalRole::Item => VertexRole::GoalItem,
        GoalRole::Unit => VertexRole::GoalUnit,
        GoalRole::Temporal => VertexRole::GoalTemporal,
        GoalRole::Qualifier => VertexRole::GoalQualifier,
    }
}
impl SourceGraph {
    fn vertex(
        &mut self,
        role: VertexRole,
        span: Option<Span>,
        observation: Option<usize>,
    ) -> Option<usize> {
        if let Some(i) = self
            .vertices
            .iter()
            .position(|v| v.role == role && v.span == span && v.observation == observation)
        {
            return Some(i);
        }
        if self.vertices.len() == MAX_VERTICES {
            self.budget_exhausted = true;
            return None;
        }
        let i = self.vertices.len();
        self.vertices.push(Vertex {
            role,
            span,
            observation,
        });
        Some(i)
    }
    fn edge(&mut self, from: usize, to: usize, role: EdgeRole) {
        if self
            .edges
            .iter()
            .any(|e| e.from == from && e.to == to && e.role == role)
        {
            return;
        }
        if self.edges.len() == MAX_EDGES {
            self.budget_exhausted = true;
            return;
        }
        self.edges.push(Edge { from, to, role });
    }
}
pub fn build(
    q: &str,
    p: &str,
    s: &ScalarInventory,
    goal: Option<&GoalInventory>,
    rates: &[RateCandidate],
) -> SourceGraph {
    let mut g = SourceGraph {
        vertices: vec![],
        edges: vec![],
        budget_exhausted: false,
        semantic_verified: false,
    };
    let mut events = vec![];
    for (i, c) in s.candidates.iter().enumerate() {
        let o = &c.observation;
        let event = g.vertex(VertexRole::Event, None, Some(i));
        events.push(event);
        let Some(event) = event else { continue };
        for (role, span, edge) in [
            (
                VertexRole::Quantity,
                Some(o.number),
                EdgeRole::ObservedQuantity,
            ),
            (VertexRole::Actor, o.subject, EdgeRole::ProposedActor),
            (
                VertexRole::Counterparty,
                o.counterparty,
                EdgeRole::ProposedCounterparty,
            ),
            (VertexRole::Item, o.item, EdgeRole::ProposedItem),
            (
                VertexRole::Predicate,
                o.predicate,
                EdgeRole::ObservedPredicate,
            ),
            (
                VertexRole::Connector,
                o.connector,
                EdgeRole::ObservedConnector,
            ),
        ] {
            if let Some(sp) = span {
                if raw(sp, q, p).is_some() {
                    if let Some(j) = g.vertex(role, Some(sp), None) {
                        g.edge(event, j, edge);
                    }
                }
            }
        }
    }
    for w in events.windows(2) {
        if let [Some(a), Some(b)] = w {
            g.edge(*a, *b, EdgeRole::SourceOrder)
        }
    }
    for r in rates {
        if let Some(Some(event)) = events.get(r.observation) {
            if let super::grounded_problem::ScalarSource::Rate {
                marker,
                denominator,
                ..
            } = r.scalar.source
            {
                for (role, e, edge) in [
                    (
                        VertexRole::RateMarker,
                        marker,
                        EdgeRole::RateMarkerCandidate,
                    ),
                    (
                        VertexRole::RateDenominator,
                        denominator,
                        EdgeRole::RateDenominatorCandidate,
                    ),
                ] {
                    let sp = Span {
                        source: if e.question {
                            Source::Question
                        } else {
                            Source::Passage
                        },
                        start: e.start,
                        end: e.end,
                    };
                    if let Some(id) = g.vertex(role, Some(sp), None) {
                        g.edge(*event, id, edge);
                    }
                }
            }
        }
    }
    let lexical = g.vertices.clone();
    for (i, a) in lexical.iter().enumerate() {
        for (j, b) in lexical.iter().enumerate().skip(i + 1) {
            let role = if matches!(a.role, VertexRole::Actor | VertexRole::Counterparty)
                && matches!(b.role, VertexRole::Actor | VertexRole::Counterparty)
            {
                EdgeRole::SameEntityTextCandidate
            } else if a.role == VertexRole::Item && b.role == VertexRole::Item {
                EdgeRole::SameItemTextCandidate
            } else {
                continue;
            };
            if a.span == b.span {
                continue;
            }
            let Some((x, y)) = a
                .span
                .zip(b.span)
                .and_then(|(a, b)| raw(a, q, p).zip(raw(b, q, p)))
            else {
                continue;
            };
            if x.to_lowercase() == y.to_lowercase() {
                g.edge(i, j, role);
            }
        }
    }
    if let Some(goal) = goal {
        for m in &goal.mentions {
            let Some(id) = g.vertex(goal_role(m.role), Some(m.question), None) else {
                continue;
            };
            if let Some(sp) = m.source {
                for (j, v) in lexical.iter().enumerate() {
                    if v.span == Some(sp)
                        && matches!(
                            (m.role, v.role),
                            (
                                GoalRole::Owner,
                                VertexRole::Actor | VertexRole::Counterparty
                            ) | (GoalRole::Item, VertexRole::Item)
                        )
                    {
                        g.edge(id, j, EdgeRole::GoalSourceCandidate);
                    }
                }
            }
        }
    }
    g
}

/// One candidate dependency path for a particular interpretation of a goal
/// mention. Paths are not semantic proofs. Exact source vertices remain distinct.
#[derive(Debug, Serialize)]
pub struct GoalPath {
    pub observation: usize,
    pub vertices: Vec<usize>,
    pub event_hops: usize,
}
#[derive(Debug, Serialize)]
pub struct GoalContext {
    pub goal: usize,
    pub anchor: usize,
    pub paths: Vec<GoalPath>,
}
#[derive(Debug, Serialize)]
pub struct GoalDependencies {
    pub contexts: Vec<GoalContext>,
    pub budget_exhausted: bool,
    pub semantic_verified: bool,
}
/// Traverse only participant-role and tentative identity links. Source order
/// and same-item text must never create a dependency between unrelated people.
/// Each goal-source anchor is a separate context; no conflation of alternatives.
pub fn goal_dependencies(g: &SourceGraph) -> GoalDependencies {
    use std::collections::VecDeque;
    const MAX_ANCHORS: usize = 64;
    const MAX_VISITS: usize = 256;
    const MAX_PATH: usize = 9;
    let mut out = GoalDependencies {
        contexts: vec![],
        budget_exhausted: g.budget_exhausted,
        semantic_verified: false,
    };
    if g.vertices.len() > MAX_VERTICES
        || g.edges.len() > MAX_EDGES
        || g.edges
            .iter()
            .any(|e| e.from >= g.vertices.len() || e.to >= g.vertices.len())
    {
        out.budget_exhausted = true;
        return out;
    }
    let mut adj = vec![vec![]; g.vertices.len()];
    for e in &g.edges {
        if matches!(
            e.role,
            EdgeRole::ProposedActor
                | EdgeRole::ProposedCounterparty
                | EdgeRole::SameEntityTextCandidate
        ) {
            adj[e.from].push(e.to);
            adj[e.to].push(e.from);
        }
    }
    for link in &g.edges {
        if link.role != EdgeRole::GoalSourceCandidate
            || g.vertices[link.from].role != VertexRole::GoalOwner
        {
            continue;
        }
        if out.contexts.len() == MAX_ANCHORS {
            out.budget_exhausted = true;
            break;
        }
        let mut ctx = GoalContext {
            goal: link.from,
            anchor: link.to,
            paths: vec![],
        };
        let mut seen = vec![false; g.vertices.len()];
        seen[link.from] = true;
        seen[link.to] = true;
        let mut todo = VecDeque::from([vec![link.from, link.to]]);
        let mut visits = 0;
        while let Some(path) = todo.pop_front() {
            if visits == MAX_VISITS {
                out.budget_exhausted = true;
                break;
            }
            visits += 1;
            let last = *path.last().expect("nonempty path");
            if let Some(observation) = g.vertices[last].observation {
                let event_hops = path
                    .iter()
                    .filter(|&&id| g.vertices[id].role == VertexRole::Event)
                    .count();
                ctx.paths.push(GoalPath {
                    observation,
                    vertices: path.clone(),
                    event_hops,
                });
            }
            for &next in &adj[last] {
                if seen[next] {
                    continue;
                }
                if path.len() == MAX_PATH {
                    out.budget_exhausted = true;
                    continue;
                }
                seen[next] = true;
                let mut next_path = path.clone();
                next_path.push(next);
                todo.push_back(next_path);
            }
        }
        out.contexts.push(ctx);
    }
    out
}

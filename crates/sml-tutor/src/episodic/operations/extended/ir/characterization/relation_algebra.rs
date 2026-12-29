//! Bounded typed relation algebra over the reader's exact source graph.
//! Boolean reachability is lifted to an idempotent provenance semiring:
//! alternatives are union; composition is union of evidence in each product.
//! Only minimal sufficient supports are kept, never XOR-cancelled. This is
//! a candidate dependency analysis, not a proof of linguistic interpretation.
use super::relation_graph::{EdgeRole, SourceGraph, VertexRole};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

const MAX_EDGES: usize = 128;
const MAX_PRODUCTS: usize = 65_536;
const MAX_TERMS: usize = 64;
const MAX_ROUNDS: usize = 4;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Sort {
    Goal,
    Participant,
    Event,
    Quantity,
}
#[derive(Clone, Debug)]
struct Relation {
    from: Sort,
    to: Sort,
    cells: BTreeMap<(usize, usize), BTreeSet<u128>>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Error {
    Shape,
    Budget,
}
impl Relation {
    fn new(from: Sort, to: Sort) -> Self {
        Self {
            from,
            to,
            cells: BTreeMap::new(),
        }
    }
    fn insert(&mut self, a: usize, b: usize, term: u128) -> Result<(), Error> {
        let terms = self.cells.entry((a, b)).or_default();
        if terms.iter().any(|t| t & term == *t) {
            return Ok(());
        }
        terms.retain(|t| t & term != term);
        if terms.len() >= MAX_TERMS {
            return Err(Error::Budget);
        }
        terms.insert(term);
        Ok(())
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
        }
    }
    fn join(&self, rhs: &Self, budget: &mut usize) -> Result<Self, Error> {
        if self.to != rhs.from {
            return Err(Error::Shape);
        }
        let mut out = Self::new(self.from, rhs.to);
        for (&(a, b), left) in &self.cells {
            for (&(c, d), right) in rhs.cells.range((b, 0)..=(b, usize::MAX)) {
                if c != b {
                    return Err(Error::Shape);
                }
                for &l in left {
                    for &r in right {
                        *budget = budget.checked_sub(1).ok_or(Error::Budget)?;
                        out.insert(a, d, l | r)?;
                    }
                }
            }
        }
        Ok(out)
    }
    fn union(&mut self, rhs: &Self) -> Result<(), Error> {
        if self.from != rhs.from || self.to != rhs.to {
            return Err(Error::Shape);
        }
        for (&(a, b), terms) in &rhs.cells {
            for &t in terms {
                self.insert(a, b, t)?;
            }
        }
        Ok(())
    }
}
#[derive(Debug, Serialize)]
pub struct Dependency {
    pub observation: usize,
    pub quantity_vertex: usize,
    pub evidence_alternatives: Vec<Vec<usize>>,
}
#[derive(Debug, Serialize)]
pub struct Context {
    pub goal: usize,
    pub anchor: usize,
    pub dependencies: Vec<Dependency>,
}
#[derive(Debug, Serialize)]
pub struct Audit {
    pub contexts: Vec<Context>,
    pub products: usize,
    pub budget_exhausted: bool,
    pub malformed: bool,
    pub admissible: bool,
}
fn calculate(g: &SourceGraph, budget: &mut usize) -> Result<Vec<Context>, Error> {
    if g.budget_exhausted || g.edges.len() > MAX_EDGES {
        return Err(Error::Budget);
    }
    let mut role = Relation::new(Sort::Event, Sort::Participant);
    let mut quantity = Relation::new(Sort::Event, Sort::Quantity);
    let mut identity = Relation::new(Sort::Participant, Sort::Participant);
    let mut anchors = Vec::new();
    let participant = |v| matches!(v, VertexRole::Actor | VertexRole::Counterparty);
    for (i, e) in g.edges.iter().enumerate() {
        let a = g.vertices.get(e.from).ok_or(Error::Shape)?.role;
        let b = g.vertices.get(e.to).ok_or(Error::Shape)?.role;
        let bit = 1u128 << i;
        match e.role {
            EdgeRole::ProposedActor | EdgeRole::ProposedCounterparty => {
                if a != VertexRole::Event || !participant(b) {
                    return Err(Error::Shape);
                }
                role.insert(e.from, e.to, bit)?;
            }
            EdgeRole::ObservedQuantity => {
                if a != VertexRole::Event || b != VertexRole::Quantity {
                    return Err(Error::Shape);
                }
                quantity.insert(e.from, e.to, bit)?;
            }
            EdgeRole::SameEntityTextCandidate => {
                if !participant(a) || !participant(b) {
                    return Err(Error::Shape);
                }
                identity.insert(e.from, e.to, bit)?;
                identity.insert(e.to, e.from, bit)?;
            }
            EdgeRole::GoalSourceCandidate if a == VertexRole::GoalOwner => {
                if !participant(b) {
                    return Err(Error::Shape);
                }
                anchors.push((e.from, e.to, bit));
            }
            _ => {}
        }
    }
    // A participant can connect through another occurrence of the same
    // tentative entity or through a shared event. Keep anchors separate.
    for (i, v) in g.vertices.iter().enumerate() {
        if participant(v.role) {
            identity.insert(i, i, 0)?;
        }
    }
    let event_from_participant = role.converse();
    let mut step = identity;
    step.union(&event_from_participant.join(&role, budget)?)?;
    let mut contexts = Vec::new();
    for (goal, anchor, bit) in anchors {
        let mut reach = Relation::new(Sort::Goal, Sort::Participant);
        reach.insert(goal, anchor, bit)?;
        for _ in 0..MAX_ROUNDS {
            let extended = reach.join(&step, budget)?;
            reach.union(&extended)?;
        }
        let result = reach
            .join(&event_from_participant, budget)?
            .join(&quantity, budget)?;
        let mut dependencies = Vec::new();
        for ((_, q), terms) in result.cells {
            let observation = g
                .edges
                .iter()
                .find(|e| e.to == q && e.role == EdgeRole::ObservedQuantity)
                .and_then(|e| g.vertices[e.from].observation)
                .ok_or(Error::Shape)?;
            // Quantity vertices may be shared only if they represent the same
            // observation; otherwise splitting them is mandatory.
            if g.edges
                .iter()
                .filter(|e| e.to == q && e.role == EdgeRole::ObservedQuantity)
                .any(|e| g.vertices[e.from].observation != Some(observation))
            {
                return Err(Error::Shape);
            }
            dependencies.push(Dependency {
                observation,
                quantity_vertex: q,
                evidence_alternatives: terms
                    .into_iter()
                    .map(|t| {
                        (0..g.edges.len())
                            .filter(|&i| t & (1u128 << i) != 0)
                            .collect()
                    })
                    .collect(),
            });
        }
        contexts.push(Context {
            goal,
            anchor,
            dependencies,
        });
    }
    Ok(contexts)
}
pub fn audit(g: &SourceGraph) -> Audit {
    let mut budget = MAX_PRODUCTS;
    let r = calculate(g, &mut budget);
    let (contexts, budget_exhausted, malformed) = match r {
        Ok(c) => (c, false, false),
        Err(Error::Budget) => (vec![], true, false),
        Err(Error::Shape) => (vec![], false, true),
    };
    Audit {
        contexts,
        products: MAX_PRODUCTS - budget,
        budget_exhausted,
        malformed,
        admissible: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn union_preserves_alternative_evidence_and_composition_types() {
        let mut r = Relation::new(Sort::Goal, Sort::Participant);
        r.insert(0, 1, 1).unwrap();
        r.insert(0, 2, 2).unwrap();
        let mut s = Relation::new(Sort::Participant, Sort::Event);
        s.insert(1, 3, 4).unwrap();
        s.insert(2, 3, 8).unwrap();
        let mut budget = 100;
        let t = r.join(&s, &mut budget).unwrap();
        assert_eq!(t.cells[&(0, 3)], BTreeSet::from([5, 10]));
        assert_eq!(t.converse().cells[&(3, 0)], BTreeSet::from([5, 10]));
        assert!(matches!(s.join(&r, &mut budget), Err(Error::Shape)));
        assert!(matches!(r.join(&s, &mut 1), Err(Error::Budget)));
        let duplicate = r.join(&s, &mut budget).unwrap();
        let mut both = t;
        both.union(&duplicate).unwrap();
        assert_eq!(both.cells[&(0, 3)], BTreeSet::from([5, 10]));
    }
    #[test]
    fn transitive_path_carries_every_source_and_ignores_item_and_order() {
        use super::super::relation_graph::{Edge, Vertex};
        let roles = [
            VertexRole::GoalOwner,
            VertexRole::Actor,
            VertexRole::Event,
            VertexRole::Counterparty,
            VertexRole::Actor,
            VertexRole::Event,
            VertexRole::Quantity,
            VertexRole::Event,
            VertexRole::Quantity,
        ];
        let vertices = roles
            .into_iter()
            .enumerate()
            .map(|(i, role)| Vertex {
                role,
                span: None,
                observation: match i {
                    2 => Some(0),
                    5 => Some(1),
                    7 => Some(2),
                    _ => None,
                },
            })
            .collect();
        let edges = [
            (0, 1, EdgeRole::GoalSourceCandidate),
            (2, 1, EdgeRole::ProposedActor),
            (2, 3, EdgeRole::ProposedCounterparty),
            (3, 4, EdgeRole::SameEntityTextCandidate),
            (5, 4, EdgeRole::ProposedActor),
            (5, 6, EdgeRole::ObservedQuantity),
            (5, 7, EdgeRole::SourceOrder),
            (7, 8, EdgeRole::ObservedQuantity),
        ]
        .into_iter()
        .map(|(from, to, role)| Edge { from, to, role })
        .collect();
        let g = SourceGraph {
            vertices,
            edges,
            budget_exhausted: false,
            semantic_verified: false,
        };
        let out = audit(&g);
        assert!(!out.admissible && !out.budget_exhausted && !out.malformed);
        let [ctx] = out.contexts.as_slice() else {
            panic!("one anchor")
        };
        let [q] = ctx.dependencies.as_slice() else {
            panic!("only related quantity")
        };
        assert_eq!(q.observation, 1);
        assert_eq!(q.evidence_alternatives, vec![vec![0, 1, 2, 3, 4, 5]]);
    }
}

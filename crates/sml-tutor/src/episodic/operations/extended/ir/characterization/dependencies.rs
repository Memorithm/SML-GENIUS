//! Operand dependencies. Decisions on the original source precede all
//! arithmetic. A proposed relation is neither an equation nor a certificate.
use super::{
    execute, necessity, observe, Edge, Fact, Form, Observation, Proof, Refusal, Source, Span,
};
use crate::episodic::text;
use serde::{Deserialize, Serialize};
use sml_core::tutor::hash::Digest;
use std::collections::BTreeSet;

#[path = "dependencies/learn.rs"]
mod learn;
#[path = "dependencies/stock.rs"]
mod stock;
pub use learn::Model;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Direct,
    Reference,
    Factor,
    Context,
}
impl Kind {
    const ALL: [Self; 4] = [Self::Direct, Self::Reference, Self::Factor, Self::Context];
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Use {
    Surface,
    References,
    Factors,
    Both,
}

#[derive(Debug, Serialize)]
pub struct Node {
    pub number: Span,
    pub predicate: Option<Span>,
    pub head: Option<Span>,
    pub repeated: Option<Span>,
    pub sentence: usize,
    pub scores: [i64; 4],
    pub kind: Option<Kind>,
    pub effect: Option<Edge>,
    pub parent: Option<usize>,
    pub seed: bool,
}
#[derive(Debug, Serialize)]
pub struct Graph {
    pub schema: &'static str,
    pub training: String,
    pub weights: String,
    pub question: String,
    pub passage: String,
    pub mode: Use,
    pub nodes: Vec<Node>,
    pub needed: Vec<usize>,
    pub refusal: Option<Refusal>,
}
#[derive(Debug, Serialize)]
pub struct Checked {
    pub graph: Graph,
    pub gate_budget: usize,
    pub sources: Vec<Fact>,
    pub proof: Proof,
    pub answer: Option<String>,
    pub refusal: Option<Refusal>,
}

/// A comparison between two fresh proposals, not permission to remove
/// evidence. No external graph, answer, bank or cached decision is read.
#[derive(Debug, Serialize)]
pub struct Protection {
    pub graph: Graph,
    pub original: necessity::Selection,
    pub collisions: Vec<usize>,
    pub unresolved: bool,
    pub veto: bool,
}
impl Model {
    pub fn protect(&self, q: &str, p: &str, mode: Use, prior: &necessity::Selector) -> Protection {
        let graph = self.select(q, p, mode);
        let original = prior.select(q, p);
        let unresolved = graph.refusal.is_some()
            || original.refusal.is_some()
            || graph
                .nodes
                .iter()
                .map(|n| n.number)
                .ne(original.proposals.iter().map(|n| n.number));
        let mut collisions = vec![];
        if !unresolved {
            collisions.extend(
                graph
                    .needed
                    .iter()
                    .copied()
                    .filter(|&j| original.proposals[j].required != Some(true)),
            );
        }
        let veto = unresolved || !collisions.is_empty();
        Protection {
            graph,
            original,
            collisions,
            unresolved,
            veto,
        }
    }

    pub fn select(&self, q: &str, p: &str, mode: Use) -> Graph {
        let mut g = Graph {
            schema: "sml.astra.dependencies.v1",
            training: self.training.clone(),
            weights: self.id.clone(),
            question: Digest::of(q.as_bytes()).to_hex(),
            passage: Digest::of(p.as_bytes()).to_hex(),
            mode,
            nodes: vec![],
            needed: vec![],
            refusal: None,
        };
        let r = self.bind(q, p, &mut g);
        if let Err(e) = r {
            g.refusal = Some(e);
            g.needed.clear();
        }
        g
    }

    fn bind(&self, q: &str, p: &str, g: &mut Graph) -> Result<(), Refusal> {
        let obs = learn::observe_links(q, p)?;
        let target = text::tokenize(q)
            .into_iter()
            .map(|t| t.lemma)
            .collect::<BTreeSet<_>>();
        let mut anchors = vec![];
        for (i, o) in obs.into_iter().enumerate() {
            let (scores, kind, effect) = self.predict(&o, p);
            let head = o.head;
            let seed = head.is_some_and(|s| {
                text::tokenize(&p[s.start..s.end])
                    .first()
                    .is_some_and(|t| target.contains(&t.lemma))
            });
            // Never break competing antecedents using the question, numeric
            // values or a later noun. Only explicit item anchors qualify.
            let parent = match kind {
                Some(Kind::Reference) if anchors.len() == 1 => Some(anchors[0]),
                Some(Kind::Factor) => i.checked_sub(1).filter(|&j| {
                    matches!(g.nodes[j].kind, Some(Kind::Direct | Kind::Factor))
                        && g.nodes[j].head.is_some()
                        && (g.nodes[j].sentence == o.sentence || o.repeated.is_some())
                }),
                _ => None,
            };
            if matches!(kind, Some(Kind::Direct | Kind::Factor)) && head.is_some() {
                anchors.push(i);
            }
            g.nodes.push(Node {
                number: o.number,
                predicate: o.predicate,
                head,
                sentence: o.sentence,
                repeated: o.repeated,
                scores,
                kind,
                effect,
                parent,
                seed,
            });
        }
        close(g)
    }

    /// The caller cannot inject a saved graph. Verification consumes the
    /// entire premise and checks the learned movement before native execution.
    pub fn inventory(&self, q: &str, p: &str, mode: Use, gate_budget: usize) -> Checked {
        self.check_inventory(q, p, self.select(q, p, mode), gate_budget)
    }

    pub(super) fn check_inventory(
        &self,
        q: &str,
        p: &str,
        graph: Graph,
        gate_budget: usize,
    ) -> Checked {
        let mut d = Checked {
            graph,
            gate_budget,
            sources: vec![],
            proof: Proof::default(),
            answer: None,
            refusal: None,
        };
        let result = stock::check(q, p, &d.graph).and_then(|facts| {
            d.sources = facts;
            execute::prove(q, p, Form::Forward, &d.sources, gate_budget, &mut d.proof)
        });
        match result {
            Ok(a) => d.answer = Some(a),
            Err(e) => d.refusal = Some(e),
        }
        d
    }
}

// References share relevance in both directions. The quantity per group
// requires its multiplicity, but the reverse inference is not valid.
fn close(g: &mut Graph) -> Result<(), Refusal> {
    let mut adj = vec![vec![]; g.nodes.len()];
    let mut stack = vec![];
    for (i, t) in g.nodes.iter().enumerate() {
        let kind = t.kind.ok_or(Refusal::Ambiguous)?;
        let reference = kind == Kind::Reference && matches!(g.mode, Use::References | Use::Both);
        let factor = kind == Kind::Factor && matches!(g.mode, Use::Factors | Use::Both);
        if reference || factor {
            let j = t.parent.filter(|&j| j < i).ok_or(Refusal::Ambiguous)?;
            adj[i].push(j);
            if reference {
                adj[j].push(i);
            }
        }
        if t.seed && !reference && kind != Kind::Context {
            stack.push(i);
        }
    }
    let mut reached = vec![false; g.nodes.len()];
    while let Some(i) = stack.pop() {
        if !std::mem::replace(&mut reached[i], true) {
            stack.extend_from_slice(&adj[i]);
        }
    }
    g.needed = (0..reached.len()).filter(|&i| reached[i]).collect();
    if g.needed.is_empty() {
        return Err(Refusal::Missing);
    }
    Ok(())
}

//! Preserve query scope and possible antecedents without pronoun resolution.
//! Every candidate assumption is an explicit new edge to an exact original
//! role occurrence. Reuse typed relation algebra for dependency provenance;
//! never merge different occurrences or promote agreement to semantic truth.
use super::super::{Source, Span};
use super::{
    goal_contract::GoalContract,
    goal_inventory::{GoalInventory, ReferentKind},
    relation_algebra::{audit, Audit, Dependency},
    relation_graph::{Edge, EdgeRole, SourceGraph, Vertex, VertexRole},
};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

const MAX_MENTIONS: usize = 64;
const MAX_CONTEXTS: usize = 64;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    PossibleIndividual,
    PossibleGroup,
    NonpersonOrUnknown,
}
#[derive(Debug, Serialize)]
pub struct Assumption {
    /// Index in the extended graph evidence namespace: original edge IDs
    /// retain their values, assumptions are appended after that prefix.
    pub evidence_edge: usize,
    pub goal_vertex: usize,
    pub anchor_vertex: usize,
    pub source: Span,
}
#[derive(Debug, Serialize)]
pub struct Alternative {
    pub assumption: Assumption,
    pub dependencies: Vec<Dependency>,
}
#[derive(Debug, Serialize)]
pub struct Mention {
    pub question: Span,
    pub kind: Kind,
    /// Textual variants are a diagnostic only, never merged as identities.
    pub distinct_lexical_candidates: usize,
    pub alternatives: Vec<Alternative>,
    pub possible_observations: Vec<usize>,
    /// Common reachability is not proof of the referent or the goal.
    /// No common claim for a possibly plural/group or nonperson pronoun.
    pub common_observations: Vec<usize>,
}
#[derive(Debug, Serialize)]
pub struct BindingAudit {
    pub query_observations: Vec<usize>,
    pub premise_observations: Vec<usize>,
    pub mentions: Vec<Mention>,
    pub original_edges: usize,
    pub assumption_edges: usize,
    pub products: usize,
    pub budget_exhausted: bool,
    pub malformed: bool,
    pub semantic_verified: bool,
    pub admissible: bool,
}
fn inside(span: Span, query: Span) -> bool {
    span.source == Source::Question
        && query.source == Source::Question
        && query.start <= span.start
        && span.end <= query.end
}
fn kind(s: &str) -> Kind {
    match s.to_lowercase().as_str() {
        "he" | "she" | "him" | "her" | "his" | "il" | "elle" | "lui" | "son" | "sa" => {
            Kind::PossibleIndividual
        }
        "they" | "them" | "their" | "ils" | "elles" | "leur" => Kind::PossibleGroup,
        _ => Kind::NonpersonOrUnknown,
    }
}
fn participant(role: VertexRole) -> bool {
    matches!(role, VertexRole::Actor | VertexRole::Counterparty)
}
fn key(span: Span) -> (bool, usize, usize) {
    (span.source == Source::Question, span.start, span.end)
}
fn summarize_baseline(
    g: &SourceGraph,
    contract: &GoalContract,
    prior: &Audit,
    out: &mut BindingAudit,
) {
    let (mut q, mut p) = (BTreeSet::new(), BTreeSet::new());
    for c in &prior.contexts {
        let Some(v) = g.vertices.get(c.goal) else {
            out.malformed = true;
            return;
        };
        let Some(span) = v.span else {
            out.malformed = true;
            return;
        };
        let set = if inside(span, contract.query) {
            &mut q
        } else {
            &mut p
        };
        set.extend(c.dependencies.iter().map(|d| d.observation));
    }
    out.query_observations = q.into_iter().collect();
    out.premise_observations = p.into_iter().collect();
}
pub(super) fn inspect(
    q: &str,
    p: &str,
    g: &SourceGraph,
    inventory: &GoalInventory,
    contract: &GoalContract,
    prior: &Audit,
) -> BindingAudit {
    let mut out = BindingAudit {
        query_observations: vec![],
        premise_observations: vec![],
        mentions: vec![],
        original_edges: g.edges.len(),
        assumption_edges: 0,
        products: 0,
        budget_exhausted: g.budget_exhausted
            || prior.budget_exhausted
            || inventory.referents_truncated,
        malformed: prior.malformed,
        semantic_verified: false,
        admissible: false,
    };
    if out.budget_exhausted || out.malformed {
        return out;
    }
    summarize_baseline(g, contract, prior, &mut out);
    if out.malformed {
        return out;
    }
    let mut mentions = BTreeMap::<(bool, usize, usize), (Span, Kind, BTreeSet<usize>)>::new();
    for referent in &inventory.referents {
        if referent.kind != ReferentKind::UnresolvedPronoun
            || !inside(referent.question, contract.query)
        {
            continue;
        }
        let Ok(raw) = referent.question.text(q, p) else {
            out.malformed = true;
            return out;
        };
        mentions.entry(key(referent.question)).or_insert((
            referent.question,
            kind(raw),
            BTreeSet::new(),
        ));
    }
    if mentions.len() > MAX_MENTIONS {
        out.budget_exhausted = true;
        return out;
    }
    let mut participants = BTreeMap::<(bool, usize, usize), Vec<usize>>::new();
    for (i, v) in g.vertices.iter().enumerate() {
        if participant(v.role) {
            if let Some(span) = v.span {
                participants.entry(key(span)).or_default().push(i);
            }
        }
    }
    for referent in &inventory.referents {
        if referent.kind != ReferentKind::AntecedentCandidate {
            continue;
        }
        let Some((_, kind, anchors)) = mentions.get_mut(&key(referent.question)) else {
            continue;
        };
        if *kind == Kind::NonpersonOrUnknown {
            continue;
        }
        if let Some(source) = referent.source {
            if let Some(ids) = participants.get(&key(source)) {
                anchors.extend(ids.iter().copied());
            }
        }
    }
    let count = mentions.values().map(|(_, _, a)| a.len()).sum::<usize>();
    if count > MAX_CONTEXTS {
        out.budget_exhausted = true;
        return out;
    }
    let mut extension = SourceGraph {
        vertices: g.vertices.clone(),
        edges: g.edges.clone(),
        budget_exhausted: false,
        semantic_verified: false,
    };
    let mut new_goals = BTreeMap::<usize, usize>::new();
    let mut assumptions = BTreeMap::<(usize, usize), Assumption>::new();
    for (_, (question, kind, anchors)) in mentions {
        let mut names = BTreeSet::new();
        let mi = out.mentions.len();
        if !anchors.is_empty() {
            let goal = extension.vertices.len();
            extension.vertices.push(Vertex {
                role: VertexRole::GoalOwner,
                span: Some(question),
                observation: None,
            });
            new_goals.insert(goal, mi);
            for anchor in anchors {
                let Some(source) = g.vertices.get(anchor).and_then(|v| v.span) else {
                    out.malformed = true;
                    return out;
                };
                let Ok(raw) = source.text(q, p) else {
                    out.malformed = true;
                    return out;
                };
                names.insert(raw.to_lowercase());
                let evidence_edge = extension.edges.len();
                extension.edges.push(Edge {
                    from: goal,
                    to: anchor,
                    role: EdgeRole::GoalSourceCandidate,
                });
                assumptions.insert(
                    (goal, anchor),
                    Assumption {
                        evidence_edge,
                        goal_vertex: goal,
                        anchor_vertex: anchor,
                        source,
                    },
                );
            }
        }
        out.mentions.push(Mention {
            question,
            kind,
            distinct_lexical_candidates: names.len(),
            alternatives: vec![],
            possible_observations: vec![],
            common_observations: vec![],
        });
    }
    out.assumption_edges = assumptions.len();
    if assumptions.is_empty() {
        return out;
    }
    // Existing source graph is immutable. New proof terms point at the
    // appended assumption edges, so a candidate antecedent is visible all
    // the way to any proposed dependent quantity.
    let extended = audit(&extension);
    out.products = extended.products;
    out.budget_exhausted = extended.budget_exhausted;
    out.malformed = extended.malformed;
    if out.budget_exhausted || out.malformed {
        // Fail closed; do not emit a partially verified alternative.
        return out;
    }
    for c in extended.contexts {
        let Some(&mi) = new_goals.get(&c.goal) else {
            continue;
        };
        let Some(assumption) = assumptions.remove(&(c.goal, c.anchor)) else {
            out.malformed = true;
            return out;
        };
        if c.dependencies.iter().any(|d| {
            d.evidence_alternatives
                .iter()
                .any(|e| !e.contains(&assumption.evidence_edge))
        }) {
            out.malformed = true;
            return out;
        }
        out.mentions[mi].alternatives.push(Alternative {
            assumption,
            dependencies: c.dependencies,
        });
    }
    if !assumptions.is_empty() {
        out.malformed = true;
        return out;
    }
    for mention in &mut out.mentions {
        let mut union = BTreeSet::new();
        let mut common: Option<BTreeSet<usize>> = None;
        for a in &mention.alternatives {
            let d: BTreeSet<_> = a.dependencies.iter().map(|x| x.observation).collect();
            union.extend(d.iter().copied());
            common = Some(common.map_or(d.clone(), |x| x.intersection(&d).copied().collect()));
        }
        mention.possible_observations = union.into_iter().collect();
        if mention.kind == Kind::PossibleIndividual {
            mention.common_observations = common.unwrap_or_default().into_iter().collect();
        }
    }
    out
}
#[cfg(test)]
mod tests {
    use super::super::pipeline::audit_research;
    use super::*;
    #[test]
    fn pronoun_alternatives_preserve_exact_anchor_and_provenance() {
        let q = "How many rings does she have now?";
        let p = "Ada had 5 rings. Bea gave 3 rings to Ada.";
        let r = audit_research(q, p, &[], &[], false);
        let b = r.goal_binding.unwrap();
        assert!(!b.admissible && !b.semantic_verified && !b.malformed && !b.budget_exhausted);
        let m = b
            .mentions
            .iter()
            .find(|m| m.question.text(q, p) == Ok("she"))
            .unwrap();
        assert!(m.alternatives.len() >= 2);
        assert!(m.distinct_lexical_candidates >= 2);
        assert!(m
            .alternatives
            .iter()
            .all(|a| a.assumption.evidence_edge >= b.original_edges));
        assert!(m
            .alternatives
            .iter()
            .all(|a| a.dependencies.iter().all(|d| d
                .evidence_alternatives
                .iter()
                .all(|e| e.contains(&a.assumption.evidence_edge)))));
    }
    #[test]
    fn group_or_nonperson_does_not_assert_common_identity() {
        let p = "Ada had 5 rings. Bea gave 3 rings to Ada.";
        let q = "How many rings do they have now?";
        let r = audit_research(q, p, &[], &[], false);
        let b = r.goal_binding.unwrap();
        let m = b
            .mentions
            .iter()
            .find(|m| m.question.text(q, p) == Ok("they"))
            .unwrap();
        assert_eq!(m.kind, Kind::PossibleGroup);
        assert!(m.common_observations.is_empty());
        assert!(!b.admissible);
        let q = "How many rings does it have now?";
        let r = audit_research(q, p, &[], &[], false);
        let b = r.goal_binding.unwrap();
        let m = b
            .mentions
            .iter()
            .find(|m| m.question.text(q, p) == Ok("it"))
            .unwrap();
        assert_eq!(m.kind, Kind::NonpersonOrUnknown);
        assert!(m.alternatives.is_empty());
    }
    #[test]
    fn query_scope_does_not_discard_preconditions() {
        let p = "Ada had 5 rings. Bea had 4 rings.";
        let q = "If Ada gives 2 rings to Bea, how many rings does she have now?";
        let r = audit_research(q, p, &[], &[], false);
        let g = r.goal_contract.as_ref().unwrap();
        let b = r.goal_binding.unwrap();
        assert!(b.mentions.iter().all(|m| inside(m.question, g.query)));
        assert!(!b.premise_observations.is_empty());
        assert!(!b.admissible);
    }
}

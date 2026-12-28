//! Bounded candidate ledger: source roles -> balance states -> affine equations.
//! No claim of complete events, temporal semantics, or a uniquely correct parse.
use super::super::{Source, Span};
use super::{
    goal_inventory::{GoalInventory, GoalRole},
    grounded_problem::{
        GroundedProblem, GroundedRelation, GroundedScalar, GroundedTerm, ScalarInventory,
        ScalarSource,
    },
    problem::{Domain, Evidence, ModelStudy, Variable},
};
use serde::Serialize;
use std::collections::BTreeSet;
const MAX_BRANCHES: usize = 8;
const MAX_EVENTS: usize = 16;
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    Snapshot,
    Gain,
    Loss,
}
#[derive(Clone, Debug, Serialize)]
pub struct Event {
    pub observation: usize,
    pub quantity: Span,
    pub actor: Span,
    pub peer: Option<Span>,
    pub predicate: Span,
    pub item: Span,
    pub preferred: Effect,
    pub alternatives: Vec<Effect>,
}
#[derive(Debug, Serialize)]
pub struct LedgerBranch {
    pub effects: Vec<Effect>,
    pub problem: GroundedProblem,
    pub study: Option<ModelStudy>,
    pub projection: Option<super::affine_projection::Projection>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LedgerStatus {
    GoalUnresolved,
    NoInitialSnapshot,
    MultipleSnapshots,
    NoChange,
    UnsupportedDimension,
    BudgetExceeded,
    CompiledCandidates,
}
#[derive(Debug, Serialize)]
pub struct Ledger {
    pub status: LedgerStatus,
    pub goal_owner: Option<Span>,
    pub goal_item: Option<Span>,
    pub events: Vec<Event>,
    pub unused_observations: Vec<usize>,
    pub unresolved_observations: Vec<usize>,
    pub branches: Vec<LedgerBranch>,
    pub semantic_verified: bool,
    pub admissible: bool,
}
fn raw<'a>(s: Span, q: &'a str, p: &'a str) -> Option<&'a str> {
    match s.source {
        Source::Question => q,
        Source::Passage => p,
    }
    .get(s.start..s.end)
}
fn e(s: Span) -> Evidence {
    Evidence {
        question: s.source == Source::Question,
        start: s.start,
        end: s.end,
    }
}
fn unique_goal(g: &GoalInventory, q: &str, p: &str, role: GoalRole) -> Option<Span> {
    if g.truncated {
        return None;
    }
    let mut m = g.mentions.iter().filter(|x| x.role == role);
    let first = m.next()?.question;
    let a = raw(first, q, p)?.to_lowercase();
    m.all(|x| raw(x.question, q, p).is_some_and(|s| s.to_lowercase() == a))
        .then_some(first)
}
fn effect(word: &str) -> Option<Effect> {
    match word {
        "has" | "had" | "have" | "possède" | "avait" => Some(Effect::Snapshot),
        "got" | "gets" | "received" | "receives" | "receive" | "found" | "earned" | "reçu"
        | "reçoit" | "trouvé" => Some(Effect::Gain),
        "gave" | "gives" | "give" | "lost" | "loses" | "ate" | "eats" | "spent" | "donne"
        | "donné" | "perdu" => Some(Effect::Loss),
        _ => None,
    }
}
fn opposite(x: Effect) -> Effect {
    match x {
        Effect::Gain => Effect::Loss,
        Effect::Loss => Effect::Gain,
        Effect::Snapshot => Effect::Snapshot,
    }
}
fn coeff(negate: bool) -> GroundedScalar {
    GroundedScalar {
        source: ScalarSource::One {},
        negate,
    }
}
fn safe_scalar(x: GroundedScalar) -> bool {
    !x.negate
        && matches!(
            x.source,
            ScalarSource::Number { .. }
                | ScalarSource::NumberWord { .. }
                | ScalarSource::Count { .. }
        )
}
pub fn suggest(q: &str, p: &str, source: &ScalarInventory, goal: &GoalInventory) -> Ledger {
    let mut out = Ledger {
        status: LedgerStatus::GoalUnresolved,
        goal_owner: unique_goal(goal, q, p, GoalRole::Owner),
        goal_item: unique_goal(goal, q, p, GoalRole::Item),
        events: vec![],
        unused_observations: vec![],
        unresolved_observations: vec![],
        branches: vec![],
        semantic_verified: false,
        admissible: false,
    };
    let (Some(owner), Some(item)) = (out.goal_owner, out.goal_item) else {
        return out;
    };
    let Some(owner_text) = raw(owner, q, p).map(str::to_lowercase) else {
        return out;
    };
    let Some(item_text) = raw(item, q, p).map(str::to_lowercase) else {
        return out;
    };
    let eq = |s: Span, w: &str| raw(s, q, p).is_some_and(|x| x.to_lowercase() == w);
    let mut scalars = vec![];
    let mut dimensions = BTreeSet::new();
    for (i, c) in source.candidates.iter().enumerate() {
        let o = &c.observation;
        if o.number.source != Source::Passage {
            out.unused_observations.push(i);
            continue;
        }
        let (Some(actor), Some(predicate), Some(obj), Some(scalar)) =
            (o.subject, o.predicate, o.item, c.candidate)
        else {
            out.unresolved_observations.push(i);
            continue;
        };
        if !eq(obj, &item_text) {
            out.unused_observations.push(i);
            continue;
        }
        if !safe_scalar(scalar) {
            out.unresolved_observations.push(i);
            continue;
        }
        let Some(mut kind) = raw(predicate, q, p)
            .map(str::to_lowercase)
            .as_deref()
            .and_then(effect)
        else {
            out.unresolved_observations.push(i);
            continue;
        };
        let direct = eq(actor, &owner_text);
        let peer = o.counterparty.is_some_and(|x| eq(x, &owner_text));
        // Only explicit transfer verbs can reverse perspective. A lexical peer is a candidate, not an identity proof.
        let transfer = raw(predicate, q, p).is_some_and(|x| {
            matches!(
                x.to_lowercase().as_str(),
                "gave"
                    | "gives"
                    | "give"
                    | "received"
                    | "receives"
                    | "receive"
                    | "donne"
                    | "donné"
                    | "reçu"
                    | "reçoit"
            )
        });
        if direct && peer && transfer {
            out.unresolved_observations.push(i);
            continue;
        }
        if !direct {
            if peer && transfer {
                kind = opposite(kind)
            } else {
                out.unused_observations.push(i);
                continue;
            }
        }
        if out.events.len() >= MAX_EVENTS {
            out.status = LedgerStatus::BudgetExceeded;
            return out;
        }
        let Some(dim) = c.dimension.clone() else {
            out.unresolved_observations.push(i);
            continue;
        };
        dimensions.insert(dim);
        scalars.push(scalar);
        let alternatives = if kind == Effect::Snapshot {
            vec![kind]
        } else {
            vec![kind, opposite(kind)]
        };
        out.events.push(Event {
            observation: i,
            quantity: o.number,
            actor,
            peer: o.counterparty,
            predicate,
            item: obj,
            preferred: kind,
            alternatives,
        });
    }
    if out
        .events
        .first()
        .is_none_or(|x| x.preferred != Effect::Snapshot)
    {
        out.status = LedgerStatus::NoInitialSnapshot;
        return out;
    }
    if out
        .events
        .iter()
        .skip(1)
        .any(|x| x.preferred == Effect::Snapshot)
    {
        out.status = LedgerStatus::MultipleSnapshots;
        return out;
    }
    if out.events.len() < 2 {
        out.status = LedgerStatus::NoChange;
        return out;
    }
    if dimensions.len() != 1 {
        out.status = LedgerStatus::UnsupportedDimension;
        return out;
    }
    let dim = dimensions.into_iter().next().expect("one dimension");
    let changes = out.events.len() - 1;
    let branch_count = 1usize.checked_shl(changes as u32).unwrap_or(usize::MAX);
    if branch_count > MAX_BRANCHES {
        out.status = LedgerStatus::BudgetExceeded;
        return out;
    }
    let vars: Vec<_> = (0..out.events.len())
        .map(|i| Variable {
            identity: format!("ledger-state-{i}"),
            dimension: dim.clone(),
            domain: if dim.starts_with("count:") {
                Domain::NonnegativeInteger
            } else {
                Domain::Rational
            },
        })
        .collect();
    let target = if goal
        .mentions
        .iter()
        .filter(|m| m.role == GoalRole::Temporal)
        .filter_map(|m| raw(m.question, q, p))
        .any(|x| {
            matches!(
                x.to_lowercase().as_str(),
                "initially" | "initial" | "before" | "départ"
            )
        }) {
        0
    } else {
        vars.len() - 1
    };
    for mask in 0..branch_count {
        let mut relations = vec![];
        let mut effects = vec![];
        for (i, (event, scalar)) in out.events.iter().zip(&scalars).enumerate() {
            let chosen = if i == 0 {
                Effect::Snapshot
            } else {
                event.alternatives[(mask >> (i - 1)) & 1]
            };
            effects.push(chosen);
            let mut terms = vec![GroundedTerm {
                variable: i,
                coefficient: coeff(false),
            }];
            if i > 0 {
                terms.push(GroundedTerm {
                    variable: i - 1,
                    coefficient: coeff(true),
                })
            }
            let mut constant = *scalar;
            if chosen == Effect::Loss {
                constant.negate = !constant.negate
            }
            let mut evidence = vec![
                e(event.quantity),
                e(event.actor),
                e(event.predicate),
                e(event.item),
            ];
            if let Some(peer) = event.peer {
                evidence.push(e(peer))
            }
            relations.push(GroundedRelation {
                terms,
                constant,
                evidence,
            });
        }
        let problem = GroundedProblem {
            french: source.french,
            variables: vars.clone(),
            relations,
            target,
            target_evidence: e(owner),
        };
        let study = problem
            .compile(q, p)
            .ok()
            .and_then(|x| x.study_models(q, p, 32).ok());
        let projection = match &study {
            Some(ModelStudy::UniqueWithinSystem { proof }) => problem
                .bind_certificate(q, p, proof.clone())
                .and_then(|c| {
                    let projection = super::affine_projection::derive(&problem, q, p, &c)?;
                    super::affine_projection::verify(&problem, q, p, &c, &projection)?;
                    Ok(projection)
                })
                .ok(),
            _ => None,
        };
        out.branches.push(LedgerBranch {
            effects,
            problem,
            study,
            projection,
        });
    }
    out.status = LedgerStatus::CompiledCandidates;
    out
}

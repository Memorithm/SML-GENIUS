//! Predicate-first research path. Events do not require a numeric token.
//! Narrow stock compilation proposes complete and incomplete interpretations;
//! no lexical alignment, pronoun, ellipsis, or temporal guess is a proof.
use super::super::{Source, Span};
use super::{
    affine_projection::{self, Projection},
    event_ledger::Effect,
    grounded_problem::{
        GroundedProblem, GroundedRelation, GroundedScalar, GroundedTerm, ScalarInventory,
        ScalarSource,
    },
    problem::{Domain, Evidence, ModelStudy, Variable},
};
use crate::episodic::text::{sentences, tokenize, Token};
use serde::Serialize;
#[derive(Clone, Debug, Serialize)]
pub struct Frame {
    pub predicate: Span,
    pub effect: Effect,
    pub subject_mentions: Vec<Span>,
    pub quantity_indices: Vec<usize>,
    pub sentence: usize,
    pub semantic_verified: bool,
}
#[derive(Debug, Serialize)]
pub struct Branch {
    pub effects: Vec<Effect>,
    pub model: GroundedProblem,
    pub projection: Option<Projection>,
    pub executable: Option<affine_projection::ExecutableProjection>,
    pub study: Option<ModelStudy>,
}
#[derive(Debug, Serialize)]
pub struct Ledger {
    pub frames: Vec<Frame>,
    pub goal_owner: Option<Span>,
    pub goal_item: Option<Span>,
    pub status: &'static str,
    pub assumptions: Vec<&'static str>,
    pub branches: Vec<Branch>,
    pub admissible: bool,
}
fn span(t: &Token, source: Source) -> Span {
    Span {
        source,
        start: t.lo,
        end: t.hi,
    }
}
fn ev(s: Span) -> Evidence {
    Evidence {
        question: s.source == Source::Question,
        start: s.start,
        end: s.end,
    }
}
fn effect(t: &str) -> Option<Effect> {
    match t {
        "had" | "has" | "have" | "owned" | "possessed" => Some(Effect::Snapshot),
        "bought" | "buy" | "buys" | "ordered" | "orders" | "got" | "gets" | "received"
        | "receives" | "found" | "finds" | "earned" | "earns" => Some(Effect::Gain),
        "gave" | "gives" | "lost" | "loses" | "ate" | "eats" | "spent" | "spends" | "sold"
        | "sells" => Some(Effect::Loss),
        _ => None,
    }
}
fn pronoun(t: &str) -> bool {
    matches!(t, "he" | "she" | "they" | "il" | "elle")
}
fn named(t: &Token, p: &str) -> bool {
    t.capital
        && !matches!(
            t.lower.as_str(),
            "this"
                | "that"
                | "next"
                | "last"
                | "during"
                | "in"
                | "then"
                | "after"
                | "before"
                | "on"
                | "at"
                | "while"
        )
        && super::relation_frames::looks_named(&p[t.lo..t.hi])
}
fn coeff(negate: bool) -> GroundedScalar {
    GroundedScalar {
        source: ScalarSource::One {},
        negate,
    }
}
fn goal(q: &str) -> Option<(Span, Span)> {
    let t = tokenize(q);
    if !matches!(t.as_slice(),[a,b,_,d,_,h,..]if a.lower=="how"&&b.lower=="many"&&matches!(d.lower.as_str(),"does"|"did")&&h.lower=="have")
    {
        return None;
    }
    let rest = t[6..].iter().map(|t| t.lower.as_str()).collect::<Vec<_>>();
    if !matches!(
        rest.as_slice(),
        ["now"] | ["left"] | ["remaining"] | ["in", "the", "end"] | ["at", "the", "end"] | []
    ) {
        return None;
    }
    if !named(&t[4], q) {
        return None;
    }
    Some((span(&t[4], Source::Question), span(&t[2], Source::Question)))
}
#[must_use]
pub fn suggest(
    q: &str,
    p: &str,
    s: &ScalarInventory,
    contract: Option<&super::goal_contract::GoalContract>,
) -> Ledger {
    let mut out = Ledger {
        frames: vec![],
        goal_owner: None,
        goal_item: None,
        status: "goal_unresolved",
        assumptions: vec![],
        branches: vec![],
        admissible: false,
    };
    let ts = tokenize(p);
    // Scan predicate anchors even where no adjacent number exists. A clause
    // window ends at the next predicate or sentence boundary, not the next number.
    for (sentence, (lo, hi)) in sentences(p).into_iter().enumerate() {
        let t: Vec<_> = ts.iter().filter(|x| x.lo >= lo && x.hi <= hi).collect();
        let pivots: Vec<_> = t
            .iter()
            .enumerate()
            .filter_map(|(i, x)| effect(&x.lower).map(|k| (i, k)))
            .collect();
        for (j, &(i, k)) in pivots.iter().enumerate() {
            if out.frames.len() >= 64 {
                out.status = "budget_exceeded";
                return out;
            }
            let start = if j == 0 { 0 } else { pivots[j - 1].0 + 1 };
            let end = pivots.get(j + 1).map_or(hi, |(n, _)| t[*n].lo);
            let subject_mentions = t[start..i]
                .iter()
                .filter(|x| named(x, p) || pronoun(&x.lower))
                .map(|t| span(t, Source::Passage))
                .collect();
            let quantity_indices = s
                .candidates
                .iter()
                .enumerate()
                .filter(|(_, c)| {
                    let n = c.observation.number;
                    n.source == Source::Passage && n.start >= t[i].hi && n.end <= end
                })
                .map(|(i, _)| i)
                .collect();
            out.frames.push(Frame {
                predicate: span(t[i], Source::Passage),
                effect: k,
                subject_mentions,
                quantity_indices,
                sentence,
                semantic_verified: false,
            });
        }
    }
    // A premise embedded in the question is not a disposable prefix.
    if contract.is_some_and(|c| c.premise_prefix.is_some()) {
        out.status = "question_premise_unresolved";
        return out;
    }
    let Some((owner, item)) = goal(q) else {
        return out;
    };
    out.goal_owner = Some(owner);
    out.goal_item = Some(item);
    let owner_text = q[owner.start..owner.end].to_lowercase();
    let item_text = q[item.start..item.end].to_lowercase();
    if out
        .frames
        .first()
        .is_none_or(|f| f.effect != Effect::Snapshot)
    {
        out.status = "no_initial_snapshot";
        return out;
    }
    if out.frames.len() < 2 {
        out.status = "no_change";
        return out;
    }
    if out.frames.len() > 4 {
        out.status = "budget_exceeded";
        return out;
    }
    let mut data = vec![];
    let mut previous_actor = None;
    let mut used = std::collections::BTreeSet::new();
    let mut infer_item = false;
    let mut infer_actor = false;
    let mut inherit_actor = false;
    for (i, f) in out.frames.iter().enumerate() {
        if i > 0 && f.effect == Effect::Snapshot {
            out.status = "multiple_snapshots";
            return out;
        }
        if f.quantity_indices.len() != 1 {
            out.status = "quantity_scope_unresolved";
            return out;
        }
        let idx = f.quantity_indices[0];
        used.insert(idx);
        let c = &s.candidates[idx];
        let Some(scalar) = c.candidate else {
            out.status = "quantity_unresolved";
            return out;
        };
        if scalar.negate
            || !matches!(
                scalar.source,
                ScalarSource::Number { .. } | ScalarSource::NumberWord { .. }
            )
            || c.dimension.as_deref() != Some("scalar")
            || c.observation.ratio
            || c.observation.percent
        {
            out.status = "unsupported_dimension";
            return out;
        }
        // Select only a unique explicit matching name or a single anaphoric
        // candidate from the preceding event. Both anaphora and ellipsis remain
        // listed assumptions; other accounts or several names fail closed.
        let mut mentions = f
            .subject_mentions
            .iter()
            .filter(|a| p[a.start..a.end].to_lowercase() == owner_text);
        let explicit = mentions.next().copied();
        let actor = if f.subject_mentions.len() == 1 {
            let a = f.subject_mentions[0];
            let w = p[a.start..a.end].to_lowercase();
            if explicit.is_some() {
                a
            } else if pronoun(&w) && previous_actor.is_some() {
                infer_actor = true;
                a
            } else {
                out.status = "actor_unresolved";
                return out;
            }
        } else if f.subject_mentions.is_empty() && previous_actor.is_some() {
            inherit_actor = true;
            previous_actor.unwrap()
        } else {
            out.status = "actor_unresolved";
            return out;
        };
        if i == 0 && explicit.is_none() {
            out.status = "actor_unresolved";
            return out;
        }
        previous_actor = Some(actor);
        let observed_item = c.observation.item;
        let matched = observed_item.is_some_and(|o| {
            o.source == Source::Passage && p[o.start..o.end].to_lowercase() == item_text
        });
        if !matched {
            if i == 0
                || observed_item.is_some_and(|o| {
                    !matches!(
                        p[o.start..o.end].to_lowercase().as_str(),
                        "more" | "less" | "fewer"
                    )
                })
            {
                out.status = "item_unresolved";
                return out;
            }
            infer_item = true;
        }
        data.push((scalar, actor, observed_item.filter(|_| matched)));
    }
    // Unknown quantities cannot be silently ignored in this candidate lane.
    if s.candidates
        .iter()
        .enumerate()
        .any(|(i, c)| c.observation.number.source == Source::Passage && !used.contains(&i))
        || !s.unparsed.is_empty()
    {
        out.status = "unbound_quantity";
        return out;
    }
    out.assumptions
        .push("predicate polarity and source chronology are hypotheses");
    if infer_actor {
        out.assumptions
            .push("pronoun antecedent assumed from preceding event");
    }
    if inherit_actor {
        out.assumptions
            .push("omitted subject assumed from preceding event");
    }
    if infer_item {
        out.assumptions
            .push("omitted object assumed from goal and first snapshot");
    }
    let vars: Vec<_> = (0..data.len())
        .map(|i| Variable {
            identity: format!("state-{i}"),
            dimension: "scalar".into(),
            domain: Domain::NonnegativeInteger,
        })
        .collect();
    for bits in 0..(1usize << (data.len() - 1)) {
        let mut relations = vec![];
        let mut effects = vec![];
        for (i, (frame, (mut scalar, actor, object))) in
            out.frames.iter().zip(data.iter().copied()).enumerate()
        {
            let k = if i == 0 || bits & (1 << (i - 1)) == 0 {
                frame.effect
            } else if frame.effect == Effect::Gain {
                Effect::Loss
            } else {
                Effect::Gain
            };
            effects.push(k);
            let mut terms = vec![GroundedTerm {
                variable: i,
                coefficient: coeff(false),
            }];
            if i > 0 {
                terms.push(GroundedTerm {
                    variable: i - 1,
                    coefficient: coeff(true),
                });
            }
            if k == Effect::Loss {
                scalar.negate = true;
            }
            let mut evidence = vec![
                ev(frame.predicate),
                ev(actor),
                ev(s.candidates[frame.quantity_indices[0]].observation.number),
                ev(item),
            ];
            if let Some(o) = object {
                evidence.push(ev(o));
            }
            relations.push(GroundedRelation {
                terms,
                constant: scalar,
                evidence,
            });
        }
        let model = GroundedProblem {
            french: false,
            variables: vars.clone(),
            relations,
            target: vars.len() - 1,
            target_evidence: ev(owner),
        };
        let study = model
            .compile(q, p)
            .ok()
            .and_then(|x| x.study_models(q, p, 32).ok());
        let projection = match &study {
            Some(ModelStudy::UniqueWithinSystem { proof }) => model
                .bind_certificate(q, p, proof.clone())
                .and_then(|cert| {
                    let v = affine_projection::derive(&model, q, p, &cert)?;
                    affine_projection::verify(&model, q, p, &cert, &v)?;
                    Ok(v)
                })
                .ok(),
            _ => None,
        };
        let executable = match (&study, &projection) {
            (Some(ModelStudy::UniqueWithinSystem { proof }), Some(v)) => model
                .bind_certificate(q, p, proof.clone())
                .and_then(|c| affine_projection::emit(&model, q, p, &c, v))
                .ok(),
            _ => None,
        };
        out.branches.push(Branch {
            effects,
            model,
            projection,
            executable,
            study,
        });
    }
    out.status = "compiled_candidates";
    out
}

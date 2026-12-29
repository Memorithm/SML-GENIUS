//! Opt-in operand proposals. The output is a set of source occurrences, never
//! values or permission to edit evidence. No arithmetic outcome is a feature.
use super::{observe, Decision, Mode, Model, Observation, Refusal, Source, Span};
use crate::episodic::text::{self, Token};
use serde::{Deserialize, Serialize};
use sml_core::tutor::hash::Digest;
use std::collections::BTreeSet;

const ATTRS: usize = 22;
const LOCAL: usize = 10;
const TERMS: usize = 1 + ATTRS * (ATTRS + 1) / 2;
const LIMIT: usize = 8192;
const PASSES: usize = 12;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Policy {
    All,
    Local,
    Links,
    Joint,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Lesson {
    question: String,
    passage: String,
    // Source, half-open UTF-8 start and end, operand membership.
    labels: Vec<(String, usize, usize, bool)>,
}
#[derive(Debug, Serialize)]
pub struct Proposal {
    pub number: Span,
    pub required: Option<bool>,
    pub margin: i64,
    pub attributes: u32,
}

#[derive(Debug, Serialize)]
pub struct Selection {
    pub schema: &'static str,
    pub policy: Policy,
    pub training: String,
    pub weights: String,
    pub question: String,
    pub passage: String,
    pub proposals: Vec<Proposal>,
    pub refusal: Option<Refusal>,
}

#[derive(Debug, Serialize)]
pub struct Checked {
    pub selection: Selection,
    pub inventory: Decision,
}

#[derive(Debug)]
pub struct Selector {
    policy: Policy,
    training: String,
    weights: [i64; TERMS],
    identity: String,
}

// Local cues are structural. Relations compare anonymous endpoints in the
// current request only. No raw vocabulary, value, name, or index in the weights.
fn features(q: &str, p: &str, obs: &[Observation]) -> Vec<u32> {
    let words = |s: &str, source: Source| {
        text::tokenize(s)
            .into_iter()
            .filter(|t| {
                !t.lower.chars().any(char::is_numeric)
                    && !obs.iter().any(|o| {
                        o.number.source == source && t.lo < o.number.end && o.number.start < t.hi
                    })
            })
            .collect::<Vec<_>>()
    };
    let qt = words(q, Source::Question);
    let pt = words(p, Source::Passage);
    let spans = text::sentences(p);
    let terms = qt.iter().map(|t| &t.lemma).collect::<BTreeSet<_>>();
    let named = |t: &Token| t.capital && qt.iter().any(|x| x.capital && t.lower == x.lower);
    let has_owner = pt.iter().any(named);
    let mentioned = |t: &Token| terms.contains(&t.lemma);
    let shared_item = obs.iter().filter(|o| o.sentence.is_some()).any(|o| {
        let i = pt.partition_point(|t| t.lo < o.number.end);
        pt.get(i)
            .is_some_and(|t| o.item.is_some_and(|s| t.lo == s.start) && mentioned(t))
    });
    let mut attributes = Vec::with_capacity(obs.len());
    for (i, o) in obs.iter().enumerate() {
        let (tokens, (start, end)) = match o.sentence {
            Some(s) => (&pt, spans[s]),
            None => (&qt, (0, q.len())),
        };
        let within = |ts: &[Token], lo: usize, hi: usize| {
            ts.partition_point(|t| t.lo < lo)..ts.partition_point(|t| t.hi <= hi)
        };
        let left_limit = i
            .checked_sub(1)
            .and_then(|j| obs.get(j))
            .filter(|v| v.sentence == o.sentence)
            .map_or(start, |v| v.number.end);
        let right_limit = obs
            .get(i + 1)
            .filter(|v| v.sentence == o.sentence)
            .map_or(end, |v| v.number.start);
        let before = &tokens[within(tokens, left_limit, o.number.start)];
        let after = &tokens[within(tokens, o.number.end, right_limit)];
        let left = &tokens[within(tokens, start, o.number.start)];
        let agent = left.iter().rev().find(|t| t.capital);
        let next = after.first();
        let same = agent.is_some_and(named);
        let peer = after.iter().any(named);
        let item = next.is_some_and(mentioned);
        let bits: [bool; ATTRS] = [
            o.sentence.is_none(),
            o.unit_kind.is_some(),
            o.ratio,
            o.percent,
            o.spelled,
            left_limit > start,
            right_limit < end,
            before.is_empty(),
            after.is_empty(),
            agent.is_some(),
            has_owner,
            shared_item,
            same,
            peer,
            item,
            before.last().is_some_and(mentioned),
            before.iter().any(mentioned),
            after.iter().skip(1).any(mentioned),
            before.iter().any(named),
            next.is_some_and(|t| {
                !t.capital && pt.iter().any(|u| t.lo != u.lo && t.lemma == u.lemma)
            }),
            same || peer,
            after.iter().any(|t| t.capital),
        ];
        attributes.push(
            bits.into_iter()
                .enumerate()
                .fold(0, |bits, (j, b)| bits | u32::from(b) << j),
        );
    }
    attributes
}

fn observe_all(q: &str, p: &str) -> Result<(Vec<Observation>, Vec<u32>), Refusal> {
    let (_, obs, unknown) = observe::extract(q, p)?;
    if !unknown.is_empty() {
        return Err(Refusal::Source);
    }
    if obs.is_empty() {
        return Err(Refusal::Missing);
    }
    let x = features(q, p, &obs);
    Ok((obs, x))
}

// Same upper bound and feature slots across ablations. The diagonal
// represents unary terms. Only interactions between two distinct bits are new.
fn terms(bits: u32, policy: Policy) -> impl Iterator<Item = usize> {
    let local = (1 << LOCAL) - 1;
    let mask = match policy {
        Policy::Local => bits & local,
        Policy::Links => bits & !local,
        _ => bits,
    };
    std::iter::once(0).chain((0..ATTRS).flat_map(move |i| {
        (0..=i).filter_map(move |j| {
            ((mask >> i) & (mask >> j) & 1 != 0).then_some(1 + i * (i + 1) / 2 + j)
        })
    }))
}
fn score(w: &[i64; TERMS], bits: u32, policy: Policy) -> i64 {
    terms(bits, policy).map(|k| w[k]).sum()
}
fn digest(data: &[u8]) -> String {
    Digest::of(data).to_hex()
}

impl Selector {
    /// Averaged integer margin perceptron. At most 98,304 steps. With unit
    /// updates even TERMS * steps^2 fits i64. Each observation is visited
    /// independently; neither a target result nor a proof is consulted.
    pub fn fit(train: &str, policy: Policy) -> Result<Self, Refusal> {
        if train.len() > 1 << 20 {
            return Err(Refusal::Budget);
        }
        let mut rows = Vec::new();
        let mut seen = BTreeSet::new();
        for line in train.lines() {
            let Lesson {
                question,
                passage,
                labels,
            } = serde_json::from_str(line).map_err(|_| Refusal::Source)?;
            let (obs, bits) = observe_all(&question, &passage)?;
            if labels.len() != obs.len() {
                return Err(Refusal::Source);
            }
            if rows.len() + bits.len() > LIMIT {
                return Err(Refusal::Budget);
            }
            if !seen.insert((question, passage)) {
                return Err(Refusal::Conflict);
            }
            for ((x, o), (source, start, end, yes)) in bits.into_iter().zip(obs).zip(labels) {
                let expected = match o.number.source {
                    Source::Passage => "Passage",
                    Source::Question => "Question",
                };
                if source != expected || (start, end) != (o.number.start, o.number.end) {
                    return Err(Refusal::Source);
                }
                rows.push((x, if yes { 1_i64 } else { -1 }));
            }
        }
        if ![-1, 1].iter().all(|y| rows.iter().any(|r| r.1 == *y)) {
            return Err(Refusal::Untrained);
        }
        let mut weights = [0; TERMS];
        let mut current = [0; TERMS];
        for _ in 0..PASSES {
            for &(x, y) in &rows {
                if score(&current, x, policy) * y <= 0 {
                    for j in terms(x, policy) {
                        current[j] += y;
                    }
                }
                for (s, v) in weights.iter_mut().zip(current.iter()) {
                    *s += v;
                }
            }
        }
        let mut image = b"sml.astra.necessity.v1".to_vec();
        image.extend(serde_json::to_vec(&policy).map_err(|_| Refusal::Source)?);
        for w in weights {
            image.extend(w.to_le_bytes());
        }
        Ok(Self {
            training: digest(train.as_bytes()),
            identity: digest(&image),
            weights,
            policy,
        })
    }
    pub fn select(&self, q: &str, p: &str) -> Selection {
        let mut out = Selection {
            schema: "sml.astra.necessity.v1",
            policy: self.policy,
            training: self.training.clone(),
            weights: self.identity.clone(),
            question: digest(q.as_bytes()),
            passage: digest(p.as_bytes()),
            proposals: Vec::new(),
            refusal: None,
        };
        let (obs, features) = match observe_all(q, p) {
            Ok(x) => x,
            Err(e) => {
                out.refusal = Some(e);
                return out;
            }
        };
        for (o, attributes) in obs.into_iter().zip(features) {
            let margin = score(&self.weights, attributes, self.policy);
            let required = if self.policy == Policy::All {
                Some(true)
            } else if margin == 0 {
                None
            } else {
                Some(margin > 0)
            };
            out.proposals.push(Proposal {
                number: o.number,
                attributes,
                margin,
                required,
            });
        }
        if out.proposals.iter().any(|p| p.required.is_none()) {
            out.refusal = Some(Refusal::Ambiguous);
        } else if !out.proposals.iter().any(|p| p.required == Some(true)) {
            out.refusal = Some(Refusal::Missing);
        }
        out
    }

    /// Keep the original question and evidence. Only a fresh, internally
    /// computed selection may influence the role proposal, never a caller's
    /// serialized mask. All is a matched unfiltered inventory control.
    pub fn inventory(&self, model: &Model, q: &str, p: &str, gate_budget: usize) -> Checked {
        let selection = self.select(q, p);
        let active = (self.policy != Policy::All).then_some(&selection);
        let inventory = model.read_inner(q, p, gate_budget, Mode::Learned, active);
        Checked {
            selection,
            inventory,
        }
    }
}

/// Research-only exposure audit of the identical historical feature encoder.
/// No weights, labels, output admission, or alternative representation.
#[derive(Debug, Serialize)]
pub struct FeatureObservation {
    pub number: Span,
    pub attributes: u32,
}
pub fn diagnostic_features(q: &str, p: &str) -> Result<Vec<FeatureObservation>, Refusal> {
    let (observations, bits) = observe_all(q, p)?;
    Ok(observations
        .into_iter()
        .zip(bits)
        .map(|(o, attributes)| FeatureObservation {
            number: o.number,
            attributes,
        })
        .collect())
}

/// Versioned diagnostic extension, never used to prune or admit answers.
/// The role bits are hypotheses based on source text, not semantic proof.
/// The historical 22-bit feature encoder remains byte-for-byte unchanged.
#[derive(Debug, Serialize)]
pub struct RelationFeatureObservation {
    pub number: Span,
    pub attributes: u32,
    pub role_attributes: u16,
}
pub fn diagnostic_relation_features(
    q: &str,
    p: &str,
) -> Result<Vec<RelationFeatureObservation>, Refusal> {
    use super::{
        goal_inventory::{self, GoalRole},
        grounded_problem, rate_inventory,
        relation_frames::{self, Direction, Kind},
        relation_graph,
    };
    let legacy = diagnostic_features(q, p)?;
    let source = grounded_problem::inventory(q, p)?;
    let goals = goal_inventory::suggest(q, p, &source);
    let rates = rate_inventory::suggest(q, p, &source);
    let graph = relation_graph::build(q, p, &source, Some(&goals), &rates);
    let deps = relation_graph::goal_dependencies(&graph);
    let frames = relation_frames::suggest(q, p, &source);
    let matches_goal = |span: Option<Span>, role: GoalRole| {
        span.is_some_and(|s| {
            goals
                .mentions
                .iter()
                .any(|m| m.role == role && m.source == Some(s))
        })
    };
    let mut result = Vec::with_capacity(legacy.len());
    for x in legacy {
        let mut indices = source
            .candidates
            .iter()
            .enumerate()
            .filter(|(_, s)| s.observation.number == x.number);
        let (i, _) = indices.next().ok_or(Refusal::Source)?;
        if indices.next().is_some() {
            return Err(Refusal::Conflict);
        }
        let f: Vec<_> = frames
            .frames
            .iter()
            .filter(|f| f.observation == i)
            .collect();
        let l: Vec<_> = frames
            .local_bindings
            .iter()
            .filter(|l| l.observation == i)
            .collect();
        let paths: Vec<_> = deps
            .contexts
            .iter()
            .flat_map(|c| &c.paths)
            .filter(|p| p.observation == i)
            .collect();
        let has_dir = |d| f.iter().any(|v| v.direction == d) || l.iter().any(|v| v.direction == d);
        let flags = [
            has_dir(Direction::ActorToPeer),
            has_dir(Direction::PeerToActor),
            f.iter().any(|v| v.kind == Kind::Snapshot),
            f.iter()
                .any(|v| matches!(v.kind, Kind::Ratio | Kind::Rate | Kind::Comparison)),
            f.iter().any(|v| matches_goal(v.actor, GoalRole::Owner))
                || l.iter()
                    .any(|v| matches_goal(Some(v.actor), GoalRole::Owner)),
            f.iter().any(|v| matches_goal(v.peer, GoalRole::Owner))
                || l.iter()
                    .any(|v| matches_goal(Some(v.peer), GoalRole::Owner)),
            f.iter().any(|v| matches_goal(v.item, GoalRole::Item))
                || l.iter().any(|v| matches_goal(Some(v.item), GoalRole::Item)),
            f.iter().any(|v| v.unresolved_roles),
            l.iter().any(|v| v.named_roles),
            !paths.is_empty(),
            paths.iter().any(|v| v.event_hops > 1),
            deps.budget_exhausted,
            // The first two bits preserve both possible directions; these
            // two preserve directional surface evidence separately, without
            // eliminating the competing interpretation.
            f.iter()
                .any(|v| v.lexical_preference && v.direction == Direction::ActorToPeer)
                || l.iter().any(|v| v.direction == Direction::ActorToPeer),
            f.iter()
                .any(|v| v.lexical_preference && v.direction == Direction::PeerToActor)
                || l.iter().any(|v| v.direction == Direction::PeerToActor),
        ];
        let role_attributes = flags
            .into_iter()
            .enumerate()
            .fold(0u16, |bits, (i, enabled)| bits | (u16::from(enabled) << i));
        result.push(RelationFeatureObservation {
            number: x.number,
            attributes: x.attributes,
            role_attributes,
        });
    }
    Ok(result)
}

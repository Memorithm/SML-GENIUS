//! Two metric learners. An edge prototype is a relational signature, not a
//! stored question. The second model sees only the incidence of inferred edges.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Lesson {
    question: String,
    passage: String,
    roles: Vec<Edge>,
    target: Form,
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
struct Context {
    links: [bool; 4],
    predicate: Option<String>,
    connector: Option<String>,
}

impl Context {
    fn new(q: &str, p: &str, t: &Target, o: &Observation) -> Self {
        let term = |span: Option<Span>| span.and_then(|s| s.text(q, p).ok()).map(str::to_lowercase);
        let matches = |x: Option<Span>, y: Option<Span>| x.is_some() && term(x) == term(y);
        // Keep only local relational words. Never put a digit or a name
        // from the document into the prototype dictionary.
        let cue = |s: Option<Span>| {
            s.and_then(|s| s.text(q, p).ok())
                .filter(|s| s.chars().all(char::is_lowercase))
                .map(str::to_owned)
        };
        Self {
            links: [
                matches(o.subject, t.owner),
                matches(o.counterparty, t.owner),
                matches(o.item, t.item),
                o.counterparty.is_some(),
            ],
            predicate: cue(o.predicate),
            connector: cue(o.connector),
        }
    }
    fn distance(&self, other: &Self, mode: Mode) -> u16 {
        let links = hamming(self.links, other.links);
        let words = u16::from(self.predicate != other.predicate)
            + u16::from(self.connector != other.connector);
        match mode {
            Mode::Lexical => words,
            Mode::Structure => links,
            _ => links + words,
        }
    }
}

fn hamming<const N: usize>(a: [bool; N], b: [bool; N]) -> u16 {
    a.into_iter().zip(b).map(|(x, y)| u16::from(x != y)).sum()
}
// Invariant to renaming, magnitudes, insertion of unrelated events and
// the number of transfers. Neither endpoint-specific vocabulary nor text.
fn incidence(edges: &[Edge]) -> [bool; 5] {
    let mut scoped = edges.iter().copied().filter(|e| *e != Edge::Other);
    let stocks = edges
        .iter()
        .filter(|e| matches!(e, Edge::Opening | Edge::Closing))
        .count();
    let first = scoped.next();
    let last = scoped.next_back().or(first);
    [
        edges.contains(&Edge::Opening),
        edges.contains(&Edge::Closing),
        stocks > 1,
        matches!(first, Some(Edge::Opening | Edge::Closing)),
        matches!(last, Some(Edge::Opening | Edge::Closing)),
    ]
}
fn vote<T: Ord + Copy>(distances: impl Iterator<Item = (T, u16)>) -> Vote<T> {
    let mut best = BTreeMap::<T, u16>::new();
    for (class, dist) in distances {
        let item = best.entry(class).or_insert(dist);
        *item = (*item).min(dist);
    }
    let mut ranked: Vec<_> = best.into_iter().collect();
    ranked.sort_by_key(|(_, d)| *d);
    let chosen = match ranked.as_slice() {
        [(x, _)] => Some(*x),
        [(x, d), (_, other), ..] if d < other => Some(*x),
        _ => None,
    };
    Vote { ranked, chosen }
}

#[derive(Debug)]
pub struct Model {
    pub(super) checkpoint: String,
    edges: BTreeSet<(Context, Edge)>,
    forms: BTreeSet<([bool; 5], Form)>,
}

impl Model {
    /// Supervised masked-label reconstruction. Only the two projection
    /// dictionaries survive. Ties across labels always mean unresolved.
    pub fn fit(train: &str) -> Result<Self, Refusal> {
        if train.len() > 1 << 20 {
            return Err(Refusal::Budget);
        }
        let mut edges = BTreeSet::new();
        let mut forms = BTreeSet::new();
        for row in train.lines() {
            let Lesson {
                question,
                passage,
                roles,
                target,
            } = serde_json::from_str(row).map_err(|_| Refusal::Source)?;
            let (goal, observations, unparsed) = observe::extract(&question, &passage)?;
            if observations.is_empty()
                || roles.len() != observations.len()
                || !unparsed.is_empty()
                || observations.iter().any(|o| o.sentence.is_none())
            {
                return Err(Refusal::Source);
            }
            for (o, &label) in observations.iter().zip(&roles) {
                edges.insert((Context::new(&question, &passage, &goal, o), label));
            }
            forms.insert((incidence(&roles), target));
        }
        if edges.is_empty() {
            return Err(Refusal::Untrained);
        }
        Ok(Self {
            checkpoint: Digest::of(train.as_bytes()).to_hex(),
            edges,
            forms,
        })
    }

    // Project the existing prototypes onto the grammatical subject.
    // Identical lexical contexts with incompatible lessons never get
    // resolved by a numeric value or by the independent verifier.
    pub(super) fn subject_edge(
        &self,
        verb: &str,
        connector: Option<&str>,
    ) -> Result<Edge, Refusal> {
        let mut votes = self.edges.iter().filter_map(|(context, edge)| {
            (context.links[0]
                && context.links[2]
                && context.links[3] == connector.is_some()
                && context.predicate.as_deref() == Some(verb)
                && context.connector.as_deref() == connector)
                .then_some(*edge)
        });
        let first = votes.next().ok_or(Refusal::Untrained)?;
        if votes.any(|edge| edge != first) {
            return Err(Refusal::Ambiguous);
        }
        Ok(first)
    }

    pub(super) fn propose(
        &self,
        q: &str,
        p: &str,
        d: &mut Decision,
        mask: Option<&necessity::Selection>,
    ) -> Result<(Vec<Edge>, Form), Refusal> {
        for o in &d.observations {
            let context = Context::new(q, p, &d.target, o);
            d.hypotheses.push(vote(
                self.edges
                    .iter()
                    .map(|(c, e)| (*e, c.distance(&context, d.mode))),
            ));
            d.comparisons += self.edges.len();
        }
        let roles = d
            .hypotheses
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let Some(selection) = mask else {
                    return v.chosen.ok_or(Refusal::Ambiguous);
                };
                // Resolve only equal best distances across the two relevance
                // classes. A disagreement with a unique role is a veto.
                let best = v.ranked.first().ok_or(Refusal::Untrained)?.1;
                let active = selection.proposals[i].required.ok_or(Refusal::Ambiguous)?;
                let mut consistent = v
                    .ranked
                    .iter()
                    .filter(|(edge, cost)| *cost == best && (*edge != Edge::Other) == active);
                let role = consistent.next().ok_or(Refusal::Conflict)?.0;
                if consistent.next().is_some() {
                    return Err(Refusal::Ambiguous);
                }
                Ok(role)
            })
            .collect::<Result<Vec<_>, _>>()?;
        let features = incidence(&roles);
        let ranking = vote(self.forms.iter().map(|(f, y)| (*y, hamming(features, *f))));
        let selected = ranking.chosen;
        d.forms = Some(ranking);
        d.comparisons += self.forms.len();
        // Keep the work and trace of both stages in the fixed policy arm.
        let form = if d.mode == Mode::Fixed {
            Form::Forward
        } else {
            selected.ok_or(Refusal::Ambiguous)?
        };
        Ok((roles, form))
    }
}

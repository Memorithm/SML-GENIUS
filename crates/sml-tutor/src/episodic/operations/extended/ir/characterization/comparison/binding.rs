//! Opt-in second-stage interpretation. The B15 result is kept intact,
//! including its abstentions, citations and intermediate evidence.
use super::{
    language, native, solve, Digest, Mode, Plan, PlanBank, Proof, Reading, Refusal, Selector,
    Source, Span,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[path = "binding/measure.rs"]
mod measure;
#[path = "binding/people.rs"]
pub(super) mod people;
#[path = "binding/rate.rs"]
mod rate;
#[path = "binding/total.rs"]
mod total;

pub use measure::{Equation, Kind, Term};
type Result<T> = std::result::Result<T, Refusal>;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Route {
    Prior,
    People,
    Pairs,
    Total,
    Rate,
    All,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Pool,
    Equal,
    Period,
    Unit,
}

#[derive(Debug, Serialize)]
pub struct Marker {
    pub source: Span,
    pub role: Role,
}

#[derive(Debug)]
pub struct Model {
    pub parent: super::Model,
    checkpoint: String,
    votes: BTreeMap<String, BTreeSet<Role>>,
}

#[derive(Debug, Serialize)]
pub struct Decision {
    pub schema: &'static str,
    pub checkpoint: String,
    pub mode: Route,
    pub route: Option<Route>,
    pub graph: Option<Plan>,
    pub equation: Option<Equation>,
    pub proof: Proof,
    pub answer: Option<String>,
    pub refusal: Option<Refusal>,
}
#[derive(Debug, Serialize)]
pub struct Prediction {
    pub prior: Reading,
    pub extension: Decision,
    pub value: Option<String>,
    pub changed: bool,
}

impl Model {
    pub fn fit(parent: &str, labels: &str) -> Result<Self> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Lesson {
            clause: String,
            marker: String,
            role: Role,
        }
        if labels.len() > 1 << 20 {
            return Err(Refusal::Budget);
        }
        let mut votes = BTreeMap::<String, BTreeSet<Role>>::new();
        for l in labels.lines() {
            let x: Lesson = serde_json::from_str(l).map_err(|_| Refusal::Source)?;
            if x.marker.is_empty()
                || x.marker.len() > 24
                || !x.marker.chars().all(|c| c.is_ascii_lowercase())
                || x.clause
                    .split_whitespace()
                    .filter(|w| w.eq_ignore_ascii_case(&x.marker))
                    .count()
                    != 1
            {
                return Err(Refusal::Source);
            }
            votes.entry(x.marker).or_default().insert(x.role);
        }
        if votes.is_empty() {
            return Err(Refusal::Untrained);
        }
        Ok(Self {
            parent: super::Model::fit(parent)?,
            checkpoint: Digest::of(labels.as_bytes()).to_hex(),
            votes,
        })
    }
    fn require(&self, word: &str, role: Role) -> Result<()> {
        let labels = self
            .votes
            .get(&word.to_ascii_lowercase())
            .ok_or(Refusal::Untrained)?;
        if labels.len() != 1 {
            return Err(Refusal::Ambiguous);
        }
        if !labels.contains(&role) {
            return Err(Refusal::Conflict);
        }
        Ok(())
    }
    // Do not dispatch a new solver on an existing answer, failed proof or
    // partially executed program. The old and new proofs share a single limit.
    fn extend(&self, q: &str, p: &str, mode: Route, prior: &super::Decision) -> Decision {
        let mut d = Decision {
            schema: "sml.astra.binding.v1",
            checkpoint: self.checkpoint.clone(),
            mode,
            route: None,
            graph: None,
            equation: None,
            proof: Proof::default(),
            answer: None,
            refusal: None,
        };
        let mut work = || -> Result<u64> {
            if mode == Route::Prior || prior.answer.is_some() {
                return Err(Refusal::Unsupported);
            }
            if prior.proof.program.is_some()
                || matches!(
                    prior.refusal,
                    Some(Refusal::Budget | Refusal::Proof | Refusal::Domain | Refusal::Conflict)
                )
            {
                return Err(prior.refusal.unwrap_or(Refusal::Proof));
            }
            super::super::super::source_bounds(q, p).map_err(|_| Refusal::Source)?;
            let mut failure = Refusal::Unsupported;
            for route in [Route::People, Route::Pairs, Route::Total, Route::Rate] {
                if mode != Route::All && route != mode {
                    continue;
                }
                if matches!(route, Route::Pairs | Route::People) {
                    if route == Route::Pairs
                        && !(p.contains("pairs of ") || q.contains("pairs of "))
                    {
                        continue;
                    }
                    let parsed = language::read_with(&self.parent, q, p, Mode::Both, route)
                        .and_then(|(facts, target)| solve::plan(facts, target, Mode::Both));
                    let plan = match parsed {
                        Ok(plan) => plan,
                        Err(r) => {
                            failure = r;
                            continue;
                        }
                    };
                    d.route = Some(route);
                    let plan = d.graph.insert(plan);
                    let amounts = language::check_with(q, p, plan, route)?;
                    let expected = solve::check(plan, &amounts)?;
                    let answer = native::execute(plan, &amounts, prior.gate_budget, &mut d.proof)?;
                    if answer != expected {
                        return Err(Refusal::Proof);
                    }
                    return Ok(answer);
                }
                let attempt = if route == Route::Total {
                    total::read(q, p)
                } else {
                    rate::read(q, p)
                };
                if let Some(eq) = attempt {
                    d.route = Some(route);
                    let eq = d.equation.insert(eq);
                    return eq.evaluate(self, q, p, prior.gate_budget, &mut d.proof);
                }
            }
            Err(failure)
        };
        match work() {
            Ok(n) => d.answer = Some(n.to_string()),
            Err(r) => d.refusal = Some(r),
        }
        d
    }
    pub fn read(&self, q: &str, p: &str, mode: Route, limit: usize) -> (super::Decision, Decision) {
        let parent = self.parent.read(q, p, Mode::Both, limit);
        let extra = self.extend(q, p, mode, &parent);
        (parent, extra)
    }
}
impl PlanBank {
    pub fn predict_bound(
        &self,
        sel: &Selector,
        m: &Model,
        q: &str,
        p: &str,
        mode: Route,
        budget: usize,
    ) -> Prediction {
        let prior = self.predict_comparison(sel, &m.parent, q, p, Mode::Both, budget);
        let extension = m.extend(q, p, mode, &prior.comparison);
        let value = extension.answer.clone().or_else(|| prior.value.clone());
        Prediction {
            changed: prior.value != value,
            prior,
            extension,
            value,
        }
    }
}

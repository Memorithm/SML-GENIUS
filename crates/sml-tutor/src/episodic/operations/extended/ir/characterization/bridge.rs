//! Two-source quantity proposals. A free-text mask is not a proof.
//! A verified answer requires independent reconstruction from both sources.
use super::{dependencies, Refusal, Source, Span};
use serde::{Deserialize, Serialize};
use sml_core::tutor::hash::Digest;

#[path = "bridge/audit.rs"]
mod audit;
pub use audit::{Audit, Certificate, Policy};
#[path = "bridge/fit.rs"]
mod fit;
#[path = "bridge/witness.rs"]
mod witness;
pub use fit::Model;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    All,
    Local,
    Units,
    Both,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Base,
    Rate,
}

#[derive(Debug, Serialize)]
pub struct Mention {
    pub number: Span,
    pub before: Option<Span>,
    pub input: Option<Span>,
    pub output: Option<Span>,
    pub role: Option<Role>,
    pub margin: i64,
}

#[derive(Debug, Serialize)]
pub struct Plan {
    pub schema: &'static str,
    pub mode: Mode,
    pub training: String,
    pub weights: String,
    pub question: String,
    pub passage: String,
    pub target: Option<Span>,
    pub mentions: Vec<Mention>,
    /// Original occurrence order, including both sources.
    pub needed: Vec<usize>,
    /// Executable hypothesis in flow order, before source verification.
    pub path: Vec<usize>,
    pub refusal: Option<Refusal>,
}

#[derive(Debug, Serialize)]
pub struct Step {
    pub operand: usize,
    pub width: usize,
    pub gates: usize,
    pub passes: usize,
    pub value: String,
    pub native_parity: bool,
}

#[derive(Debug, Serialize)]
pub struct Checked {
    pub plan: Plan,
    pub gate_budget: usize,
    pub verified_path: Option<Vec<usize>>,
    pub gates: usize,
    pub steps: Vec<Step>,
    pub answer: Option<String>,
    pub refusal: Option<Refusal>,
}

fn need(x: Option<Span>) -> Result<Span, Refusal> {
    x.ok_or(Refusal::Missing)
}

fn raw<'a>(s: Span, q: &'a str, p: &'a str) -> Result<&'a str, Refusal> {
    s.text(q, p).map_err(|_| Refusal::Source)
}

// The selector searches from the requested unit, independently of clause
// order. Never choose between competing parents using numeric values.
fn backward(q: &str, p: &str, plan: &Plan) -> Result<Vec<usize>, Refusal> {
    let mut key = raw(need(plan.target)?, q, p)?.to_lowercase();
    let mut reverse = vec![];
    loop {
        let mut found = plan.mentions.iter().enumerate().filter(|(_, x)| {
            x.output
                .is_some_and(|s| raw(s, q, p).is_ok_and(|w| w.to_lowercase() == key))
        });
        let (i, x) = found.next().ok_or(Refusal::Missing)?;
        if found.next().is_some() || reverse.contains(&i) {
            return Err(Refusal::Ambiguous);
        }
        reverse.push(i);
        match x.role.ok_or(Refusal::Untrained)? {
            Role::Base => break,
            Role::Rate => {
                let noun = raw(need(x.input)?, q, p)?.to_lowercase();
                let suffix = if noun.ends_with("ch")
                    || noun.ends_with("sh")
                    || noun.ends_with('x')
                    || noun.ends_with("ss")
                {
                    "es"
                } else {
                    "s"
                };
                key = noun + suffix;
            }
        }
    }
    // Matching the head of a single base count does not establish a
    // dependency. A partial observation must not suppress all other clues.
    if reverse.len() < 2 {
        return Err(Refusal::Missing);
    }
    reverse.reverse();
    Ok(reverse)
}

/// Only the selected expert may spend the gate budget. A fallback still
/// reports why the original selector abstained, independently of any proof.
#[derive(Debug, Serialize)]
#[serde(tag = "route", rename_all = "snake_case")]
pub enum Extension {
    Retained {
        original: Box<dependencies::Checked>,
    },
    Proposed {
        prior: Box<dependencies::Graph>,
        candidate: Box<Checked>,
    },
}

impl Model {
    /// Preserve every existing B11 selection, even if its stock contract
    /// later refuses. A failed calculation never triggers a second solver.
    pub fn extend(
        &self,
        prior: &dependencies::Model,
        q: &str,
        p: &str,
        mode: Mode,
        gate_budget: usize,
    ) -> Extension {
        let graph = prior.select(q, p, dependencies::Use::Both);
        if graph.refusal.is_none() {
            Extension::Retained {
                original: Box::new(prior.check_inventory(q, p, graph, gate_budget)),
            }
        } else {
            Extension::Proposed {
                prior: Box::new(graph),
                candidate: Box::new(self.solve(q, p, mode, gate_budget)),
            }
        }
    }

    pub fn select(&self, q: &str, p: &str, mode: Mode) -> Plan {
        let mut d = Plan {
            schema: "sml.astra.bridge.v1",
            training: self.training.clone(),
            weights: self.identity.clone(),
            mode,
            question: Digest::of(q.as_bytes()).to_hex(),
            passage: Digest::of(p.as_bytes()).to_hex(),
            mentions: vec![],
            needed: vec![],
            path: vec![],
            target: None,
            refusal: None,
        };
        if let Err(e) = self.observe(q, p, &mut d) {
            d.refusal = Some(e);
            return d;
        }
        let proposal = backward(q, p, &d);
        if matches!(mode, Mode::Both | Mode::Units) {
            if let Ok(path) = proposal {
                d.needed = path.clone();
                d.needed.sort_unstable();
                d.path = path;
                return d;
            }
        }
        // A missing graph still allows a fallible position-only proposal.
        let local = matches!(mode, Mode::Local | Mode::Both);
        for (i, x) in d.mentions.iter().enumerate() {
            if local && x.margin == 0 {
                d.needed.clear();
                d.refusal = Some(Refusal::Ambiguous);
                return d;
            }
            if !local || x.margin > 0 {
                d.needed.push(i);
            }
        }
        if d.needed.is_empty() {
            d.refusal = Some(Refusal::Missing);
        }
        d
    }

    /// No injection of externally chosen positions or results.
    pub fn solve(&self, q: &str, p: &str, mode: Mode, gate_budget: usize) -> Checked {
        let mut d = Checked {
            plan: self.select(q, p, mode),
            gate_budget,
            verified_path: None,
            gates: 0,
            steps: vec![],
            answer: None,
            refusal: None,
        };
        match witness::check(q, p, &d.plan).and_then(|path| {
            d.verified_path = Some(path);
            witness::execute(q, p, &mut d)
        }) {
            Ok(x) => d.answer = Some(x),
            Err(e) => d.refusal = Some(e),
        }
        d
    }
}

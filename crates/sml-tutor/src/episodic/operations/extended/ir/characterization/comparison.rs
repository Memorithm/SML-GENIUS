//! Opt-in second reading for comparable accounts. Learn a relation on
//! anonymized edges. Select dependencies before touching either arithmetic
//! engine, validate the entire story, and preserve the parent on every veto.
use super::{Digest, Refusal, Source, Span};
use crate::episodic::{
    operations::{extended::plans::PlanBank, Selector},
    text,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[path = "comparison/binding.rs"]
pub mod binding;
#[path = "comparison/language.rs"]
mod language;
#[path = "comparison/native.rs"]
mod native;
#[path = "comparison/solve.rs"]
mod solve;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Off,
    Local,
    Forward,
    Both,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Relation {
    Stock,
    Plus,
    Minus,
    Scale,
    Raise,
    Reduce,
}

#[derive(Debug, Serialize)]
pub struct Fact {
    pub clause: Span,
    pub subject: Span,
    pub owner: String,
    pub reference: Option<Span>,
    pub parent: Option<String>,
    pub object: Option<Span>,
    pub quantity: Span,
    pub offset: Option<(Span, Relation)>,
    pub relation: Relation,
}

#[derive(Debug, Serialize)]
pub struct Target {
    pub question: Span,
    pub item: Span,
    pub accounts: Vec<String>,
    pub difference: bool,
    pub cardinality: Option<Span>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct Link {
    pub row: usize,
    pub from: String,
    pub to: String,
    pub inverse: bool,
}

#[derive(Debug, Serialize)]
pub struct Plan {
    pub facts: Vec<Fact>,
    pub target: Target,
    pub paths: Vec<Vec<Link>>,
    pub needed: Vec<usize>,
}

#[derive(Debug, Serialize)]
pub struct Operation {
    pub node: usize,
    pub op: &'static str,
    pub left: usize,
    pub right: usize,
    pub gates: usize,
    pub value: u64,
    pub native_parity: bool,
}
#[derive(Debug, Serialize)]
pub struct Literal {
    pub node: usize,
    pub row: usize,
    pub component: &'static str,
    pub value: u64,
}
#[derive(Debug, Default, Serialize)]
pub struct Proof {
    pub program: Option<String>,
    pub literals: Vec<Literal>,
    pub steps: Vec<Operation>,
    pub gates: usize,
}

#[derive(Debug, Serialize)]
pub struct Decision {
    pub schema: &'static str,
    pub mode: Mode,
    pub checkpoint: String,
    pub question_sha256: String,
    pub passage_sha256: String,
    pub gate_budget: usize,
    pub plan: Option<Plan>,
    pub proof: Proof,
    pub answer: Option<String>,
    pub refusal: Option<Refusal>,
}

#[derive(Debug)]
pub struct Model {
    checkpoint: String,
    votes: BTreeMap<language::Cue, BTreeSet<Relation>>,
}

impl Model {
    pub fn fit(lessons: &str) -> Result<Self, Refusal> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Example {
            clause: String,
            role: Relation,
        }
        if lessons.len() > 1 << 20 {
            return Err(Refusal::Budget);
        }
        let mut votes = BTreeMap::<_, BTreeSet<_>>::new();
        for line in lessons.lines() {
            let e: Example = serde_json::from_str(line).map_err(|_| Refusal::Source)?;
            let key = language::cue(&e.clause)?;
            votes.entry(key).or_default().insert(e.role);
        }
        if votes.is_empty() {
            return Err(Refusal::Untrained);
        }
        Ok(Self {
            checkpoint: Digest::of(lessons.as_bytes()).to_hex(),
            votes,
        })
    }
    pub fn plan(&self, q: &str, p: &str, mode: Mode) -> Result<Plan, Refusal> {
        if mode == Mode::Off {
            return Err(Refusal::Unsupported);
        }
        let (facts, target) = language::read(self, q, p, mode)?;
        solve::plan(facts, target, mode)
    }
    pub fn read(&self, q: &str, p: &str, mode: Mode, gate_budget: usize) -> Decision {
        let mut decision = Decision {
            schema: "sml.astra.comparison.v1",
            mode,
            checkpoint: self.checkpoint.clone(),
            question_sha256: Digest::of(q.as_bytes()).to_hex(),
            passage_sha256: Digest::of(p.as_bytes()).to_hex(),
            gate_budget,
            plan: None,
            proof: Proof::default(),
            answer: None,
            refusal: None,
        };
        let result = self.plan(q, p, mode).and_then(|proposal| {
            let plan = decision.plan.insert(proposal);
            let observations = language::check(q, p, plan)?;
            let expected = solve::check(plan, &observations)?;
            let answer = native::execute(plan, &observations, gate_budget, &mut decision.proof)?;
            if answer != expected {
                return Err(Refusal::Proof);
            }
            Ok(answer.to_string())
        });
        match result {
            Ok(n) => decision.answer = Some(n),
            Err(e) => decision.refusal = Some(e),
        }
        decision
    }
}

#[derive(Debug, Serialize)]
pub struct Baseline {
    pub value: Option<String>,
    pub operator: Option<&'static str>,
    pub program: Option<String>,
    pub citations: Vec<[usize; 2]>,
}

#[derive(Debug, Serialize)]
pub struct Reading {
    pub baseline: Baseline,
    pub comparison: Decision,
    pub changed: bool,
    pub value: Option<String>,
}

impl PlanBank {
    /// Compare only a certified answer to the ordinary prediction. If the
    /// value is unchanged the original program and citations keep priority.
    pub fn predict_comparison(
        &self,
        sel: &Selector,
        model: &Model,
        q: &str,
        p: &str,
        mode: Mode,
        budget: usize,
    ) -> Reading {
        let comparison = model.read(q, p, mode, budget);
        let (answer, program) = self.predict(sel, q, p);
        let spans = text::sentences(p);
        let baseline = Baseline {
            operator: answer.as_ref().map(|a| a.operator),
            citations: answer
                .as_ref()
                .into_iter()
                .flat_map(|a| &a.evidence)
                .map(|&i| [spans[i].0, spans[i].1])
                .collect(),
            value: answer.map(|a| a.text),
            program,
        };
        let value = comparison.answer.clone().or_else(|| baseline.value.clone());
        Reading {
            changed: value != baseline.value,
            value,
            comparison,
            baseline,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn comparison_checks_target_and_path_despite_equal_values() {
        let m = Model::fit(concat!(
            "{\"clause\":\"Fran has 8 pins\",\"role\":\"stock\"}\n",
            "{\"clause\":\"Kit has 3 more pins than Fran\",\"role\":\"plus\"}\n"
        ))
        .unwrap();
        let q = "How many pins does April have?";
        let p = "Ethan has 12 pins. April has 0 more pins than Ethan.";
        let mut plan = m.plan(q, p, Mode::Both).unwrap();
        let amounts = language::check(q, p, &plan).unwrap();
        assert_eq!(solve::check(&plan, &amounts).unwrap(), 12);
        plan.paths[0][1].inverse = true;
        assert_eq!(solve::check(&plan, &amounts), Err(Refusal::Proof));
        plan.target.accounts = vec!["Ethan".into()];
        assert!(matches!(
            language::check(q, p, &plan),
            Err(Refusal::Conflict)
        ));
    }
}

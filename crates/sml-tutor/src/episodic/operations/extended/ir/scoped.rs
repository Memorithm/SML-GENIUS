//! Research-only typed purchase documents. The learner has no arithmetic
//! labels. Binding, program construction, native evaluation and independent
//! source checks are distinct stages. No fallback to a legacy answer.
use super::source_bounds;
use serde::Serialize;
use sml_core::tutor::hash::Digest;
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

#[path = "scoped/bind.rs"]
mod bind;
#[path = "scoped/program.rs"]
mod program;
#[path = "scoped/retention.rs"]
mod retention;
#[path = "scoped/witness.rs"]
mod witness;
pub(super) use witness::arithmetic as decimal_oracle;

pub use retention::{Headings, Review};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
enum Field {
    Id,
    Owner,
    Period,
    Item,
    Count,
    Price,
    Amount,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
struct Cell {
    field: Field,
    start: usize,
    end: usize,
}
impl Cell {
    fn raw<'p>(&self, p: &'p str) -> &'p str {
        &p[self.start..self.end]
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Selection {
    Included,
    OtherOwner,
    OtherPeriod,
    OtherItem,
}
#[derive(Clone, Debug, Serialize)]
struct Record {
    cells: Vec<Cell>,
    selection: Selection,
}
impl Record {
    fn cell(&self, k: Field) -> Option<&Cell> {
        self.cells.iter().find(|c| c.field == k)
    }
    fn value<'a>(&self, p: &'a str, k: Field) -> Option<&'a str> {
        self.cell(k).map(|c| c.raw(p))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Goal {
    Units,
    Spend,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
struct Intent {
    goal: Goal,
    owner: String,
    item: String,
    period: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    Source,
    Question,
    UnknownField,
    AmbiguousField,
    UnverifiedField,
    Shape,
    DuplicateId,
    Missing,
    Dimension,
    UnsupportedNumber,
    Binding,
    Program,
    Conflict,
    Budget,
    Native,
    Parity,
}
type Result<T> = std::result::Result<T, Refusal>;

/// A complete verdict distinguishes a verified source, a well-typed plan,
/// execution of actual native operations and a justified answer. A direct
/// read has no execution claim.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Checks {
    pub binding: bool,
    pub program: bool,
    pub native: bool,
    pub conclusion: bool,
}
/// Wall-clock nanoseconds are observations, never a replay key.
#[derive(Debug, Default, Serialize)]
pub struct Timing {
    pub binding_ns: u128,
    pub compose_ns: u128,
    pub compile_ns: u128,
    pub native_ns: u128,
    pub witness_ns: u128,
    pub total_ns: u128,
}
#[derive(Debug, Serialize)]
pub struct Decision {
    format: &'static str,
    question_sha256: String,
    document_sha256: String,
    lesson_sha256: String,
    pub gate_budget: usize,
    intent: Option<Intent>,
    headers: Vec<Cell>,
    role_votes: Vec<BTreeMap<Field, u64>>,
    #[serde(skip)]
    pub timing: Timing,
    records: Vec<Record>,
    pub graph: Vec<program::Node>,
    pub root: Option<usize>,
    pub steps: Vec<program::Execution>,
    pub checks: Checks,
    pub answer: Option<String>,
    pub unit: Option<String>,
    pub refusal: Option<Refusal>,
}
impl Decision {
    fn empty(model: &Model, q: &str, p: &str, budget: usize) -> Self {
        Self {
            format: "sml-quantity-dag-r3",
            question_sha256: Digest::of(q.as_bytes()).to_hex(),
            document_sha256: Digest::of(p.as_bytes()).to_hex(),
            lesson_sha256: model.digest.clone(),
            gate_budget: budget,
            intent: None,
            headers: vec![],
            role_votes: vec![],
            timing: Timing::default(),
            records: vec![],
            graph: vec![],
            root: None,
            steps: vec![],
            checks: Checks::default(),
            answer: None,
            unit: None,
            refusal: None,
        }
    }
}

/// A sparse binary-feature vote per header token. Training examples label
/// only column roles. Ties are refusals. A winning vote is not a certificate.
pub struct Model {
    counts: BTreeMap<String, BTreeMap<Field, u32>>,
    digest: String,
}
impl Model {
    pub fn fit(lesson: &str) -> Result<Self> {
        if lesson.is_empty() || lesson.len() > 1 << 20 {
            return Err(Refusal::Source);
        }
        let mut counts = BTreeMap::new();
        let mut seen = BTreeSet::new();
        for row in lesson.lines() {
            let (field, label) = row.split_once('\t').ok_or(Refusal::Source)?;
            let role = match field {
                "id" => Field::Id,
                "owner" => Field::Owner,
                "period" => Field::Period,
                "item" => Field::Item,
                "count" => Field::Count,
                "price" => Field::Price,
                "amount" => Field::Amount,
                _ => return Err(Refusal::UnknownField),
            };
            let label = label.trim().to_lowercase();
            if label.is_empty()
                || !label.chars().all(|c| c.is_alphabetic() || c == ' ')
                || !seen.insert((role, label.clone()))
            {
                return Err(Refusal::Source);
            }
            for feature in label.split_whitespace().collect::<BTreeSet<_>>() {
                let v = counts
                    .entry(feature.to_owned())
                    .or_insert_with(BTreeMap::new);
                *v.entry(role).or_insert(0u32) += 1;
            }
        }
        Ok(Self {
            counts,
            digest: Digest::of(lesson.as_bytes()).to_hex(),
        })
    }
    fn classify(&self, header: &str, log: &mut Vec<BTreeMap<Field, u64>>) -> Result<Field> {
        let mut votes = BTreeMap::new();
        let text = header.to_lowercase();
        for token in text.split_whitespace().collect::<BTreeSet<_>>() {
            if let Some(scores) = self.counts.get(token) {
                for (field, score) in scores {
                    *votes.entry(*field).or_insert(0u64) += u64::from(*score)
                }
            }
        }
        log.push(votes.clone());
        let max = *votes.values().max().ok_or(Refusal::UnknownField)?;
        let mut top = votes.into_iter().filter(|(_, count)| *count == max);
        let role = top.next().ok_or(Refusal::UnknownField)?.0;
        if top.next().is_some() {
            return Err(Refusal::AmbiguousField);
        }
        Ok(role)
    }

    /// The caller sets the limit in evaluated truth-table gates, not rows.
    pub fn read(&self, q: &str, p: &str, gate_budget: usize) -> Decision {
        let total = Instant::now();
        let mut d = Decision::empty(self, q, p, gate_budget);
        if let Err(e) = self.resolve(q, p, &mut d) {
            d.refusal = Some(e);
        }
        d.timing.total_ns = total.elapsed().as_nanos();
        d
    }
    fn resolve(&self, q: &str, p: &str, d: &mut Decision) -> Result<()> {
        let start = Instant::now();
        source_bounds(q, p).map_err(|_| Refusal::Source)?;
        let intent = bind::intent(q)?;
        d.intent = Some(intent.clone());
        let binding = bind::document(self, &intent, p, d);
        d.timing.binding_ns = start.elapsed().as_nanos();
        binding?;
        let verify = Instant::now();
        let checked = witness::check_sources(q, p, &intent, d);
        d.timing.witness_ns = verify.elapsed().as_nanos();
        let expected = checked?;
        d.checks.binding = true;
        let plan = Instant::now();
        let planned = program::compose(p, &intent, d);
        d.timing.compose_ns = plan.elapsed().as_nanos();
        let unit = planned?;
        let verify = Instant::now();
        let checked = witness::check_graph(p, &intent, d, &unit);
        d.timing.witness_ns += verify.elapsed().as_nanos();
        checked?;
        d.checks.program = true;
        let value = program::run(p, d)?;
        d.checks.native = !d.steps.is_empty();
        if value != expected {
            return Err(Refusal::Parity);
        }
        d.checks.conclusion = true;
        d.answer = Some(value);
        d.unit = Some(unit);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mutating_equal_valued_sources_breaks_the_certificate() {
        let roles = Model::fit(include_str!(
            "../../../../../../../scripts/episodic/scoped/columns.tsv"
        ))
        .unwrap();
        let q = "How much did Lin spend on pens in 2026?";
        let p="id|buyer|year|item|quantity|unit price\n1|Lin|2026|pens|2|4 EUR\n2|Lin|2026|pens|2|4 EUR\n3|Lin|2026|books|2|4 EUR";
        let mut d = roles.read(q, p, 1000);
        let i = d.intent.clone().unwrap();
        assert_eq!(d.answer.as_deref(), Some("16"));
        d.graph.swap(1, 4);
        assert_eq!(
            witness::check_graph(p, &i, &d, "EUR"),
            Err(Refusal::Program)
        );
        d.graph.swap(1, 4);
        d.graph[0].op = program::Op::Source {
            row: 2,
            field: Field::Count,
        };
        assert_eq!(
            witness::check_graph(p, &i, &d, "EUR"),
            Err(Refusal::Program)
        );
        d.records[0].cells[4] = d.records[1].cells[4].clone();
        assert_eq!(witness::check_sources(q, p, &i, &d), Err(Refusal::Binding));
    }
}

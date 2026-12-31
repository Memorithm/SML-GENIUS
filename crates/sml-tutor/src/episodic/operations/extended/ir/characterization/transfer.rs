//! Projection of learned inventory edges onto a time slice and a set of
//! accounts. Proposals are untrusted. Only the closed witness can admit one.
use super::{execute, witness, Digest, Edge, Fact, Model, Proof, Refusal, Source, Span};
use serde::{Deserialize, Serialize};
#[path = "transfer/check.rs"]
mod check;
#[path = "transfer/document.rs"]
pub mod document;

#[derive(Debug, Copy, Clone, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Surface,
    Time,
    Group,
    Both,
}

#[derive(Debug, Copy, Clone, Eq, PartialEq, Serialize)]
pub enum Moment {
    Initial,
    Now,
    After(usize),
}

#[derive(Debug, Eq, PartialEq, Serialize)]
pub struct Goal {
    pub owners: Vec<Span>,
    pub item: Span,
    pub time: Span,
    pub moment: Moment,
}

#[derive(Debug, Eq, PartialEq, Serialize)]
pub struct Observation {
    pub number: Span,
    pub actor: Option<Span>,
    pub predicate: Option<Span>,
    pub item: Option<Span>,
    pub connector: Option<Span>,
    pub peer: Option<Span>,
    /// Relative to actor, never to the question.
    pub role: Edge,
}

#[derive(Debug, Serialize)]
pub struct Plan {
    pub goal: Goal,
    pub rows: Vec<Observation>,
    /// Per account in question order, then by occurrence in passage order.
    pub paths: Vec<Vec<i8>>,
    pub coefficients: Vec<i8>,
}

#[derive(Debug, Serialize)]
pub struct Certificate {
    pub support: Vec<usize>,
    pub cancelled: Vec<usize>,
    pub outside: Vec<usize>,
    /// Partition of support under single-coordinate changes in valid histories.
    pub indispensable: Vec<usize>,
    pub locked: Vec<usize>,
    pub unobserved_accounts: usize,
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
    pub certificate: Option<Certificate>,
    pub proof: Proof,
    pub answer: Option<String>,
    pub refusal: Option<Refusal>,
}

fn question_span(q: &str, part: &str) -> Span {
    Span {
        source: Source::Question,
        ..witness::span(q, part)
    }
}

fn goal(q: &str, p: &str, rows: &[Observation]) -> Result<Goal, Refusal> {
    let words: Vec<_> = q.trim().trim_end_matches('?').split_whitespace().collect();
    let mut owners = vec![];
    let mut item = None;
    for &w in &words {
        let matches = |s: Span| p.get(s.start..s.end) == Some(w);
        if rows
            .iter()
            .any(|r| r.actor.is_some_and(matches) || r.peer.is_some_and(matches))
        {
            owners.push(question_span(q, w));
        }
        if rows.iter().any(|r| r.item.is_some_and(matches)) {
            item = Some(question_span(q, w));
        }
    }
    if !(1..=2).contains(&owners.len()) {
        return Err(Refusal::Missing);
    }
    let last = *words.last().ok_or(Refusal::Missing)?;
    let moment = match last {
        "initially" | "départ" => Moment::Initial,
        "now" | "maintenant" => Moment::Now,
        n => Moment::After(n.parse().map_err(|_| Refusal::Unsupported)?),
    };
    Ok(Goal {
        owners,
        item: item.ok_or(Refusal::Dimension)?,
        time: question_span(q, last),
        moment,
    })
}

impl Model {
    fn transfer_row(&self, p: &str, s: &str) -> Result<Observation, Refusal> {
        let words: Vec<_> = s.split_whitespace().collect();
        let mut positions = words
            .iter()
            .enumerate()
            .filter(|(_, w)| w.bytes().any(|c| c.is_ascii_digit()));
        let (i, &n) = positions.next().ok_or(Refusal::Missing)?;
        if i == 0 || positions.next().is_some() {
            return Err(Refusal::Source);
        }
        let loc = |w: &str| witness::span(p, w);
        let mut row = Observation {
            number: loc(n),
            actor: None,
            predicate: None,
            item: None,
            connector: None,
            peer: None,
            role: Edge::Other,
        };
        if i + 1 == words.len() {
            return Ok(row);
        }
        let verb = words[i - 1];
        row.actor = Some(loc(words[0]));
        row.predicate = Some(loc(verb));
        row.item = Some(loc(words[i + 1]));
        let link = match &words[i + 2..] {
            [c, b] if b.starts_with(char::is_uppercase) => {
                row.connector = Some(loc(c));
                row.peer = Some(loc(b));
                Some(*c)
            }
            _ => None,
        };
        row.role = self.subject_edge(verb, link)?;
        Ok(row)
    }

    /// The ordinal is structural. No amount has been parsed or evaluated.
    pub fn transfer_plan(&self, q: &str, p: &str, mode: Mode) -> Result<Plan, Refusal> {
        super::super::source_bounds(q, p).map_err(|_| Refusal::Source)?;
        let mut rows = Vec::new();
        for s in p
            .trim_end()
            .strip_suffix('.')
            .ok_or(Refusal::Source)?
            .split('.')
        {
            if rows.len() == 128 {
                return Err(Refusal::Budget);
            }
            rows.push(self.transfer_row(p, s)?);
        }
        let goal = goal(q, p, &rows)?;
        let upto = match goal.moment {
            Moment::Initial => 0,
            Moment::Now => usize::MAX,
            Moment::After(i) => i,
        };
        let item = &q[goal.item.start..goal.item.end];
        let at = |s: Span| &p[s.start..s.end];
        let mut paths = Vec::new();
        let mut coefficients = vec![0; rows.len()];
        for span in &goal.owners {
            let owner = &q[span.start..span.end];
            let mut anchors = rows.iter().enumerate().filter(|(_, r)| {
                matches!(r.role, Edge::Opening | Edge::Closing)
                    && r.actor.map(at) == Some(owner)
                    && r.item.map(at) == Some(item)
            });
            let (index, anchor) = anchors.next().ok_or(Refusal::Missing)?;
            if anchors.next().is_some() {
                return Err(Refusal::Ambiguous);
            }
            let inverse = anchor.role == Edge::Closing;
            let mut path = vec![0; rows.len()];
            path[index] = 1;
            let mut ordinal = 0;
            for (i, r) in rows.iter().enumerate() {
                let sign = match r.role {
                    Edge::Outflow => -1,
                    Edge::Inflow => 1,
                    _ => continue,
                };
                ordinal += 1;
                if r.item.map(at) != Some(item)
                    || (matches!(mode, Mode::Time | Mode::Both) && (ordinal <= upto) == inverse)
                {
                    continue;
                }
                let incidence = i8::from(r.actor.map(at) == Some(owner))
                    - i8::from(r.peer.map(at) == Some(owner));
                path[i] = incidence * if inverse { -sign } else { sign };
            }
            for (c, &v) in coefficients.iter_mut().zip(&path) {
                if *c == 0 || matches!(mode, Mode::Group | Mode::Both) {
                    *c += v
                }
            }
            paths.push(path);
        }
        Ok(Plan {
            goal,
            rows,
            paths,
            coefficients,
        })
    }

    /// No API accepts externally supplied plans, certificates or answers.
    pub fn transfers(&self, q: &str, p: &str, mode: Mode, gate_budget: usize) -> Decision {
        let mut d = Decision {
            schema: "sml.astra.transfers.v1",
            mode,
            checkpoint: self.checkpoint.clone(),
            question_sha256: Digest::of(q.as_bytes()).to_hex(),
            passage_sha256: Digest::of(p.as_bytes()).to_hex(),
            gate_budget,
            plan: None,
            certificate: None,
            proof: Proof::default(),
            answer: None,
            refusal: None,
        };
        let attempt = self.transfer_plan(q, p, mode).and_then(|proposal| {
            let plan = d.plan.insert(proposal);
            let (cert, terms, expected) = check::certify(q, p, plan)?;
            d.certificate = Some(cert);
            let result = execute::sum_transfers(q, p, &terms, gate_budget, &mut d.proof)?;
            if result != expected.to_string() {
                return Err(Refusal::Proof);
            }
            Ok(result)
        });
        match attempt {
            Ok(s) => d.answer = Some(s),
            Err(e) => d.refusal = Some(e),
        }
        d
    }
}

pub(super) fn goal_reference(q: &str, p: &str) -> Result<(Vec<(Span, i8)>, i128), Refusal> {
    super::super::source_bounds(q, p).map_err(|_| Refusal::Source)?;
    check::goal_reference(q, p)
}

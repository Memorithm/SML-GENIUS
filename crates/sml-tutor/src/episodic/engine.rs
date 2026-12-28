//! One verified image and one conversation. The host appends observations,
//! then asks a dated question or submits a hypothesis. Nothing here opens a
//! network connection, writes a file or keeps a state between conversations.
use super::{
    calendar, grounding,
    inference::{Judge, Pair, Verdict},
    memory::{Memory, Voice},
    operations::extended::ir::characterization,
    plan,
    reader::Reader,
    reason::{Limits, Reasoner},
    syntax::Syntax,
};
use sml_core::tutor::hash::Digest;
use std::cell::Cell;
use std::{io, path::Path};

const MAGIC: &[u8; 8] = b"SML25E01";
/// Bytes of observations compared at once with a hypothesis.
const PREMISE: usize = 2048;

/// Lessons of the episodic reader: span reader with its word meanings, directed
/// syntax, inference judge.
pub struct Engine {
    pub reader: Reader,
    pub syntax: Syntax,
    pub judge: Judge,
}
impl Engine {
    pub fn encode(&self) -> Vec<u8> {
        let parts = [
            self.reader.encode(),
            self.syntax.encode(),
            self.judge.encode(),
        ];
        let mut out = MAGIC.to_vec();
        for p in &parts {
            out.extend_from_slice(&(p.len() as u64).to_le_bytes());
        }
        parts.iter().for_each(|p| out.extend_from_slice(p));
        out
    }
    pub fn decode(b: &[u8]) -> Option<Self> {
        let b = b.strip_prefix(MAGIC)?;
        let (head, mut body) = b.split_at_checked(24)?;
        let mut parts = Vec::new();
        for n in head.chunks_exact(8) {
            let n = usize::try_from(u64::from_le_bytes(n.try_into().ok()?)).ok()?;
            let (a, rest) = body.split_at_checked(n)?;
            parts.push(a);
            body = rest;
        }
        let [reader, syntax, judge] = parts[..] else {
            return None;
        };
        body.is_empty().then_some(())?;
        Some(Self {
            reader: Reader::decode(reader)?,
            syntax: Syntax::decode(syntax)?,
            judge: Judge::decode(judge)?,
        })
    }
    /// Read the whole image, compare its SHA-256, then decode every section.
    pub fn open(path: &Path, pin: Digest) -> io::Result<Self> {
        let b = std::fs::read(path)?;
        if Digest::of(&b) != pin {
            return Err(io::Error::other("episodic image digest"));
        }
        Self::decode(&b).ok_or_else(|| io::Error::other("invalid episodic image"))
    }
    pub fn follows(&self, premise: &str, hypothesis: &str) -> Verdict {
        let r = &self.reader;
        let pair = Pair::new(premise, hypothesis, &self.syntax, &r.senses, &r.kinds);
        self.judge.judge(&pair, &r.senses)
    }

    pub fn follows_with_votes<E>(
        &self,
        premise: &str,
        hypothesis: &str,
        reduce: impl FnOnce(&[u32]) -> Result<[i32; super::inference::CLASSES], E>,
    ) -> Result<Verdict, E> {
        let r = &self.reader;
        let pair = Pair::new(premise, hypothesis, &self.syntax, &r.senses, &r.kinds);
        self.judge.judge_with_votes(&pair, &r.senses, reduce)
    }
}

/// An answer with the statements that support it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    pub text: String,
    /// Statement and session of every citation.
    pub evidence: Vec<(usize, u64)>,
    pub bytes: usize,
    pub operator: &'static str,
}
/// An NLI verdict and the exact observations actually presented to the judge.
/// A class without this receipt is not a grounded NLI answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Judgement {
    pub verdict: Verdict,
    /// Statement and session of each compared observation, in premise order.
    pub evidence: Vec<(usize, u64)>,
    /// Bytes of the actual premise string, including between-statement separators.
    pub bytes: usize,
}

/// No-evidence and over-budget attempts are different routing outcomes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NliOutcome {
    Answer(Judgement),
    /// No relevant complete observation was found; another reader may try.
    Unknown,
    /// Compared observations exceed the bound; no partial-page fallback.
    Refused,
}
impl NliOutcome {
    fn answer(self) -> Option<Judgement> {
        match self {
            Self::Answer(r) => Some(r),
            Self::Unknown | Self::Refused => None,
        }
    }
}

/// Result of a question.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Answer(Reply),
    /// The abstention is final: an operand is missing, or the memory rules
    /// out what the question supposes. No other reader may guess.
    Refused,
    /// Nothing supported within the byte budget. Another reader may try.
    Unknown,
}
pub struct Conversation<'a> {
    engine: &'a Engine,
    memory: Memory<'a>,
    /// First observations as given, for a direct comparison.
    premise: String,
    whole: bool,
    /// Lasting memory: a hypothesis is compared with the statements about it,
    /// never with everything that was said since the memory began.
    lasting: bool,
}
/// In a lasting memory, a statement joins the best one in a premise when it
/// supports at least this fraction of what the best one supports.
const RELATED: f32 = 0.5;
/// `@YYYY-MM-DD question` gives the day on which the question is asked.
pub fn dated(q: &str) -> (Option<i32>, &str) {
    let split = q.strip_prefix('@').and_then(|r| r.split_once(' '));
    match split.and_then(|(d, rest)| Some((calendar::header(d)?, rest))) {
        Some((day, rest)) => (Some(day), rest),
        None => (None, q),
    }
}
// Reject punctuation-only hypotheses or premises before invoking learned votes.
fn inference_text(s: &str) -> bool {
    s.chars().any(char::is_alphanumeric)
}
impl<'a> Conversation<'a> {
    pub fn new(engine: &'a Engine) -> Self {
        Self {
            engine,
            memory: Memory::new(Some(&engine.reader.kinds)),
            premise: String::new(),
            whole: true,
            lasting: false,
        }
    }
    /// A memory that outlives its questions. A journal conversation holds one
    /// subject, this one holds everything.
    pub fn lasting(engine: &'a Engine) -> Self {
        let mut talk = Self::new(engine);
        talk.whole = false;
        talk.lasting = true;
        talk.memory.named = true;
        talk
    }
    pub fn analyzed(analysis: &'a super::nir_analysis::Analysis<'a>) -> Self {
        let mut talk = Self::new(analysis.engine);
        talk.memory.analysis = Some(analysis);
        talk
    }
    pub fn observe(&mut self, session: u64, text: &str) {
        self.memory.append(session, text);
        self.whole &= self.premise.len() + text.len() < PREMISE;
        if self.whole {
            self.premise.push_str(text);
            self.premise.push('\n');
        }
    }
    /// Optional scoped intent over the complete observed document. Never
    /// operate on a truncated premise or on ranked fragments of lasting memory.
    pub fn ask_purchase_document(
        &self,
        roles: &super::operations::extended::ir::scoped::Model,
        question: &str,
        gate_budget: usize,
    ) -> Result<
        super::operations::extended::ir::scoped::Decision,
        super::operations::extended::ir::scoped::Refusal,
    > {
        if !self.whole {
            return Err(super::operations::extended::ir::scoped::Refusal::Source);
        }
        Ok(roles.read(question, &self.premise, gate_budget))
    }
    /// Opt-in characterization over the complete document. No access to
    /// retrieved fragments, hidden deployment state or persistent writes.
    pub fn ask_inventory(
        &self,
        model: &characterization::Model,
        question: &str,
        gate_budget: usize,
        mode: characterization::Mode,
    ) -> Result<characterization::Decision, characterization::Refusal> {
        if !self.whole {
            return Err(characterization::Refusal::Source);
        }
        Ok(model.read(question, &self.premise, gate_budget, mode))
    }
    /// Optional comparison proof over the complete premise, with no
    /// access to prior answers, memory fragments or expected values.
    pub fn ask_comparison(
        &self,
        model: &characterization::comparison::Model,
        question: &str,
        mode: characterization::comparison::Mode,
        gate_budget: usize,
    ) -> Result<characterization::comparison::Decision, characterization::Refusal> {
        if !self.whole {
            return Err(characterization::Refusal::Source);
        }
        Ok(model.read(question, &self.premise, mode, gate_budget))
    }
    /// Keep the exact parent decision alongside an explicit supplemental reading.
    pub fn ask_bound(
        &self,
        model: &characterization::comparison::binding::Model,
        question: &str,
        mode: characterization::comparison::binding::Route,
        gate_budget: usize,
    ) -> Result<
        (
            characterization::comparison::Decision,
            characterization::comparison::binding::Decision,
        ),
        characterization::Refusal,
    > {
        if !self.whole {
            return Err(characterization::Refusal::Source);
        }
        Ok(model.read(question, &self.premise, mode, gate_budget))
    }
    /// Re-evaluate the complete chronology for each time and target.
    pub fn ask_transfers(
        &self,
        model: &characterization::Model,
        question: &str,
        mode: characterization::transfer::Mode,
        gate_budget: usize,
    ) -> Result<characterization::transfer::Decision, characterization::Refusal> {
        if !self.whole {
            return Err(characterization::Refusal::Source);
        }
        Ok(model.transfers(question, &self.premise, mode, gate_budget))
    }
    /// Select operand occurrences before the first inventory subgoal. No
    /// fragment or selection supplied by the caller can replace the premise.
    pub fn ask_needed_inventory(
        &self,
        selector: &characterization::necessity::Selector,
        model: &characterization::Model,
        question: &str,
        gate_budget: usize,
    ) -> Result<characterization::necessity::Checked, characterization::Refusal> {
        if !self.whole {
            return Err(characterization::Refusal::Source);
        }
        Ok(selector.inventory(model, question, &self.premise, gate_budget))
    }
    /// Research-only, single-account dependency check. No fragments or
    /// caller-supplied graphs are accepted as input to numerical execution.
    pub fn ask_dependent_inventory(
        &self,
        model: &characterization::dependencies::Model,
        question: &str,
        mode: characterization::dependencies::Use,
        gate_budget: usize,
    ) -> Result<characterization::dependencies::Checked, characterization::Refusal> {
        if !self.whole {
            return Err(characterization::Refusal::Source);
        }
        Ok(model.inventory(question, &self.premise, mode, gate_budget))
    }
    /// Optional two-source count-flow experiment. No partial memory is accepted.
    pub fn ask_unit_flow(
        &self,
        model: &characterization::bridge::Model,
        question: &str,
        mode: characterization::bridge::Mode,
        gate_budget: usize,
    ) -> Result<characterization::bridge::Checked, characterization::Refusal> {
        if !self.whole {
            return Err(characterization::Refusal::Source);
        }
        Ok(model.solve(question, &self.premise, mode, gate_budget))
    }
    /// Classify necessary values without authorizing or running arithmetic.
    pub fn audit_unit_flow(
        &self,
        model: &characterization::bridge::Model,
        question: &str,
        mode: characterization::bridge::Mode,
        policy: characterization::bridge::Policy,
    ) -> Result<characterization::bridge::Audit, characterization::Refusal> {
        if !self.whole {
            return Err(characterization::Refusal::Source);
        }
        Ok(model.audit(question, &self.premise, mode, policy))
    }

    pub fn statements(&self) -> usize {
        self.memory.statements.len()
    }
    /// Return the exact, immutable statements that the reader cited. Never
    /// return extras from a ranked or merely similar context.
    pub fn cited_statements(&self, evidence: &[(usize, u64)]) -> Option<Vec<&str>> {
        let mut seen = std::collections::BTreeSet::new();
        if evidence.is_empty() {
            return None;
        }
        evidence
            .iter()
            .map(|&(i, session)| {
                let item = self.memory.statements.get(i)?;
                (item.session == session && seen.insert(i)).then_some(item.text.as_str())
            })
            .collect()
    }
    /// Exact compared premise for the short branch; for the long branch,
    /// complete compared statements with their original ordering. The caller
    /// never receives a fragment merely because it fits a lexical window.
    pub fn compared_statements(&self, judgement: &Judgement) -> Option<Vec<&str>> {
        let statements = self.cited_statements(&judgement.evidence)?;
        if self.whole
            && judgement.evidence.len() == self.statements()
            && judgement.evidence.iter().enumerate().all(|(i, e)| i == e.0)
        {
            for premise in [self.premise.trim_end(), self.premise.trim()] {
                if premise.len() == judgement.bytes {
                    return Some(vec![premise]);
                }
            }
            return None;
        }
        let bytes = statements
            .iter()
            .try_fold(statements.len().saturating_sub(1), |n, s| {
                n.checked_add(s.len())
            })?;
        (bytes == judgement.bytes).then_some(statements)
    }
    pub fn ask(&self, question: &str) -> Outcome {
        self.answer(question, false, false)
    }
    /// Research arm only. Never fall through to a second reader when an
    /// attribution or event constraint failed.
    pub fn ask_checked(&self, question: &str) -> Outcome {
        self.answer(question, true, false)
    }
    /// Separate preflight. Does not read or update any new weights.
    pub fn ask_candidate(&self, question: &str) -> Outcome {
        self.answer(question, true, true)
    }
    pub fn judge_candidate(&self, hypothesis: &str) -> Option<Verdict> {
        self.judge_candidate_with_evidence(hypothesis)
            .map(|r| r.verdict)
    }
    pub fn judge_candidate_with_evidence(&self, hypothesis: &str) -> Option<Judgement> {
        self.judge_candidate_outcome(hypothesis).answer()
    }
    pub fn judge_candidate_outcome(&self, hypothesis: &str) -> NliOutcome {
        if !inference_text(hypothesis) {
            return NliOutcome::Refused;
        }
        if self.whole && self.statements() != 0 && inference_text(&self.premise) {
            let premise = self.premise.trim();
            if let Some(v) = super::candidate::universal(premise, hypothesis) {
                return NliOutcome::Answer(self.judgement(v, premise.len(), 0..self.statements()));
            }
        }
        self.judge_outcome(hypothesis)
    }
    fn answer(&self, question: &str, checked: bool, candidate: bool) -> Outcome {
        self.answer_observed(question, checked, candidate, None)
    }
    /// Execute exactly the checked reader, recording only observed decisions.
    pub fn ask_checked_traced(
        &self,
        question: &str,
        trace: &mut super::trace::ReasoningTrace,
    ) -> Outcome {
        self.answer_observed(question, true, false, Some(trace))
    }
    pub fn ask_candidate_traced(
        &self,
        question: &str,
        trace: &mut super::trace::ReasoningTrace,
    ) -> Outcome {
        self.answer_observed(question, true, true, Some(trace))
    }
    fn answer_observed(
        &self,
        question: &str,
        checked: bool,
        candidate: bool,
        mut trace: Option<&mut super::trace::ReasoningTrace>,
    ) -> Outcome {
        let kinds = Some(&self.engine.reader.kinds);
        let (now, q) = dated(question);
        if candidate
            && question.starts_with('@')
            && (now.is_none()
                || q.trim().is_empty()
                || q.trim_start().starts_with('@')
                || !question.as_bytes().get(1..11).is_some_and(|d| {
                    d.iter().enumerate().all(|(i, b)| {
                        if i == 4 || i == 7 {
                            *b == b'-'
                        } else {
                            b.is_ascii_digit()
                        }
                    })
                })
                || question.as_bytes().get(11) != Some(&b' '))
        {
            if let Some(t) = trace.as_deref_mut() {
                t.record("request", "invalid_date", None, &[], None, None);
            }
            return Outcome::Refused;
        }
        let mut p = plan::plan(q, now, kinds);
        if self.lasting && now.is_none() && p.period.is_none() {
            p.period = plan::dated(&p.request);
        }
        if let Some(t) = trace.as_deref_mut() {
            t.record(
                "plan",
                "selected",
                Some(p.operation.trace_kind()),
                &[],
                None,
                None,
            );
        }
        let r = Reasoner {
            memory: &self.memory,
            now,
            limits: match self.lasting {
                true => Limits::lasting(),
                false => Limits::default(),
            },
            reader: Some(&self.engine.reader),
            syntax: Some(&self.engine.syntax),
            refused: Cell::new(false),
        };
        let mut proposed = if checked {
            match candidate
                .then(|| super::candidate::preference(&self.memory, q, now))
                .flatten()
                .map(|a| (a, "preference"))
                .or_else(|| grounding::lifetime(&self.memory, q, now).map(|a| (a, "lifetime")))
                .or_else(|| {
                    super::inventory::resolve(&self.memory, q, now).map(|a| (a, "inventory"))
                }) {
                Some((None, route)) => {
                    if let Some(t) = trace.as_deref_mut() {
                        t.record("specialized", "refused", Some(route), &[], None, None);
                    }
                    return Outcome::Refused;
                }
                Some((Some(a), route)) => {
                    if let Some(t) = trace.as_deref_mut() {
                        t.record(
                            "specialized",
                            "candidate",
                            Some(route),
                            &a.evidence,
                            None,
                            Some(&a.text),
                        );
                    }
                    Some(a)
                }
                None => match trace.as_deref_mut() {
                    Some(t) => r.run_traced(&p, t),
                    None => r.run(&p),
                },
            }
        } else {
            match trace.as_deref_mut() {
                Some(t) => r.run_traced(&p, t),
                None => r.run(&p),
            }
        };
        if checked {
            if !grounding::supported(&self.memory, q, proposed.as_ref()) {
                if let Some(t) = trace.as_deref_mut() {
                    t.record("grounding", "refused", None, &[], None, None);
                }
                return Outcome::Refused;
            }
            if let Some(t) = trace.as_deref_mut() {
                t.record(
                    "grounding",
                    if proposed.is_some() {
                        "candidate_not_refused"
                    } else {
                        "no_candidate_not_refused"
                    },
                    None,
                    &[],
                    None,
                    None,
                );
            }
        }
        if candidate {
            if !super::candidate::verify(&self.memory, q, now, &mut proposed) {
                if let Some(t) = trace.as_deref_mut() {
                    t.record("candidate_verification", "refused", None, &[], None, None);
                }
                return Outcome::Refused;
            }
            if let Some(t) = trace.as_deref_mut() {
                t.record(
                    "candidate_verification",
                    if proposed.is_some() {
                        "candidate_not_refused"
                    } else {
                        "no_candidate_not_refused"
                    },
                    None,
                    &[],
                    None,
                    None,
                );
            }
        }
        let Some(a) = proposed else {
            let refusal = r.refused.get();
            if let Some(t) = trace.as_deref_mut() {
                t.record(
                    "answer",
                    if refusal { "refused" } else { "unknown" },
                    None,
                    &[],
                    None,
                    None,
                );
            }
            return if refusal {
                Outcome::Refused
            } else {
                Outcome::Unknown
            };
        };
        let evidence: Vec<(usize, u64)> = a
            .evidence
            .iter()
            .map(|&i| (i, self.memory.statements[i].session))
            .collect();
        let bytes = a
            .evidence
            .iter()
            .map(|&i| self.memory.statements[i].text.len())
            .sum();
        if let Some(t) = trace {
            t.record(
                "answer",
                "returned",
                Some(a.operator),
                &a.evidence,
                Some(bytes),
                Some(&a.text),
            );
        }
        let cites: String = evidence.iter().map(|e| format!(" [#{}]", e.0)).collect();
        Outcome::Answer(Reply {
            text: a.text + &cites,
            evidence,
            bytes,
            operator: a.operator,
        })
    }
    /// Judge a hypothesis against the observations, or against the closest
    /// statements when there are too many to compare.
    pub fn judge(&self, hypothesis: &str) -> Option<Verdict> {
        self.judge_with_evidence(hypothesis).map(|r| r.verdict)
    }

    fn judgement(
        &self,
        verdict: Verdict,
        bytes: usize,
        ids: impl IntoIterator<Item = usize>,
    ) -> Judgement {
        Judgement {
            verdict,
            evidence: ids
                .into_iter()
                .map(|i| (i, self.memory.statements[i].session))
                .collect(),
            bytes,
        }
    }

    /// Retain the short-premise decision unchanged. In a long history, select
    /// complete statements only within the existing 2048-byte premise budget.
    /// No empty or oversized premise may silently produce a learned class.
    pub fn judge_with_evidence(&self, hypothesis: &str) -> Option<Judgement> {
        self.judge_outcome(hypothesis).answer()
    }
    pub fn judge_outcome(&self, hypothesis: &str) -> NliOutcome {
        self.judge_outcome_via(hypothesis, |p, h| {
            let verdict = match self.memory.analysis {
                Some(a) => self
                    .engine
                    .judge
                    .measured(&Pair::analyzed(p, h, a), a, p, h),
                None => self.engine.follows(p, h),
            };
            Ok::<_, std::convert::Infallible>(verdict)
        })
        .unwrap_or_else(|never| match never {})
    }
    pub fn judge_outcome_with_votes<E>(
        &self,
        hypothesis: &str,
        reduce: impl FnOnce(&[u32]) -> Result<[i32; super::inference::CLASSES], E>,
    ) -> Result<NliOutcome, E> {
        self.judge_outcome_via(hypothesis, |p, h| {
            self.engine.follows_with_votes(p, h, reduce)
        })
    }
    fn judge_outcome_via<E>(
        &self,
        hypothesis: &str,
        compare: impl FnOnce(&str, &str) -> Result<Verdict, E>,
    ) -> Result<NliOutcome, E> {
        if !inference_text(hypothesis) {
            return Ok(NliOutcome::Refused);
        }
        if self.statements() == 0 {
            return Ok(NliOutcome::Unknown);
        }
        if self.whole {
            let premise = self.premise.trim_end();
            if premise.len() > PREMISE || !inference_text(premise) {
                return Ok(NliOutcome::Refused);
            }
            return Ok(NliOutcome::Answer(self.judgement(
                compare(premise, hypothesis)?,
                premise.len(),
                0..self.statements(),
            )));
        }
        let terms = self.memory.terms(hypothesis, Voice::User);
        let mut best = Vec::new();
        let mut bytes = 0usize;
        let hits = self.memory.search(&terms, Voice::User);
        let least = match hits.first() {
            Some(best) if self.lasting => best.own * RELATED,
            _ => 0.,
        };
        for hit in hits.iter().take(4).filter(|h| h.own >= least) {
            let statement = &self.memory.statements[hit.statement].text;
            let separator = usize::from(!best.is_empty());
            let Some(size) = bytes
                .checked_add(separator)
                .and_then(|n| n.checked_add(statement.len()))
            else {
                return Ok(NliOutcome::Refused);
            };
            if size > PREMISE {
                // Never omit or truncate a ranked observation: its negation
                // or subject could lie in the removed suffix. A page-reader
                // fallback could expose exactly such an incomplete fragment.
                return Ok(NliOutcome::Refused);
            }
            bytes = size;
            best.push(hit.statement);
        }
        if best.is_empty() {
            return Ok(NliOutcome::Unknown);
        }
        best.sort_unstable();
        let premise = best
            .iter()
            .map(|&i| self.memory.statements[i].text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        debug_assert_eq!(premise.len(), bytes);
        if !inference_text(&premise) {
            return Ok(NliOutcome::Refused);
        }
        Ok(NliOutcome::Answer(self.judgement(
            compare(&premise, hypothesis)?,
            bytes,
            best,
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retrieval_has_evidence_and_respects_the_declared_premise_budget() {
        use super::super::{
            inference::{BITS, CLASSES},
            kinds::Kinds,
            signature::Signatures,
            syntax::{Forms, Votes, ARC_BITS, ARC_ROW, TAG_BITS, TAG_ROW},
        };
        // Valid synthetic vote tables: Follows is the fixed learned prior.
        // No real model, training material, or benchmark data are used.
        let mut labels = vec![0i8; CLASSES << BITS];
        for row in labels.chunks_exact_mut(CLASSES) {
            row[0] = 1;
        }
        let votes = Votes {
            tag: vec![0; TAG_ROW << TAG_BITS],
            arc: vec![0; ARC_ROW << ARC_BITS],
        };
        let engine = Engine {
            reader: Reader::new(Signatures::default(), Kinds::default(), vec![0], 1.).unwrap(),
            syntax: Syntax::new([votes.clone(), votes], [Forms::default(), Forms::default()])
                .unwrap(),
            judge: Judge::new(labels).unwrap(),
        };
        let model = super::super::operations::extended::ir::scoped::Model::fit(include_str!(
            "../../../../scripts/episodic/scoped/columns.tsv"
        ))
        .unwrap();
        let mut purchase = Conversation::new(&engine);
        purchase.observe(1, "id|buyer|year|item|quantity|unit price");
        purchase.observe(2, "71|Ana|2026|pens|3|6 USD");
        let question = "How much did Ana spend on pens in 2026?";
        let receipt = purchase
            .ask_purchase_document(&model, question, 1000)
            .unwrap();
        assert_eq!(receipt.answer.as_deref(), Some("18"));
        assert!(receipt.checks.native);
        purchase.observe(3, &"x".repeat(PREMISE));
        assert!(purchase
            .ask_purchase_document(&model, question, 1000)
            .is_err());
        let h = "Xylophor quazmib orvex.";
        let unrelated = "Zabruf flonid trevot. ".repeat(130);
        assert_eq!(engine.follows("", h), Verdict::Follows);
        assert!(unrelated.len() > PREMISE);
        let mut talk = Conversation::new(&engine);
        talk.observe(1, &unrelated);
        assert_eq!(talk.judge(h), None);
        assert_eq!(talk.judge_candidate(h), None);
        // Short matching evidence still reaches exactly the existing judge.
        talk.observe(1, "Xylophor quazmib orvex.");
        assert_eq!(talk.judge(h), Some(Verdict::Follows));
        assert_eq!(talk.judge("?"), None);
        assert_eq!(talk.judge_outcome("?"), NliOutcome::Refused);
        assert_eq!(talk.judge_candidate_outcome("?"), NliOutcome::Refused);
        let mut direct = Conversation::new(&engine);
        direct.observe(1, h);
        assert_eq!(direct.judge(h), Some(Verdict::Follows));
        let mut oversized = Conversation::new(&engine);
        oversized.observe(1, &("Quazmib ".repeat(350) + "orvex."));
        assert_eq!(oversized.judge(h), None);
        assert_eq!(oversized.judge_outcome(h), NliOutcome::Refused);
        // Each sentence individually fits, but the selected joined premise
        // cannot exceed the budget through several matching hits.
        let mut joined = Conversation::new(&engine);
        for _ in 0..3 {
            joined.observe(
                1,
                &("quazmib ".to_owned() + &"xylophor ".repeat(100) + "orvex."),
            );
        }
        assert_eq!(joined.judge(h), None);
        assert_eq!(joined.judge_outcome(h), NliOutcome::Refused);
    }

    #[test]
    fn a_question_may_carry_its_day() {
        assert_eq!(
            dated("@2023-05-30 How many?"),
            (calendar::header("2023-05-30"), "How many?")
        );
        assert_eq!(dated("@home?"), (None, "@home?"));
    }
    #[test]
    fn a_truncated_image_is_refused() {
        assert!(Engine::decode(MAGIC).is_none());
        let mut b = MAGIC.to_vec();
        b.extend_from_slice(&[0; 24]);
        assert!(Engine::decode(&b).is_none());
    }
}

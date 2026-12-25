//! One verified image and one conversation. The host appends observations,
//! then asks a dated question or submits a hypothesis. Nothing here opens a
//! network connection, writes a file or keeps a state between conversations.
use super::{
    calendar, grounding,
    inference::{Judge, Pair, Verdict},
    memory::{Memory, Voice},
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
}
/// `@YYYY-MM-DD question` gives the day on which the question is asked.
pub fn dated(q: &str) -> (Option<i32>, &str) {
    let split = q.strip_prefix('@').and_then(|r| r.split_once(' '));
    match split.and_then(|(d, rest)| Some((calendar::header(d)?, rest))) {
        Some((day, rest)) => (Some(day), rest),
        None => (None, q),
    }
}
impl<'a> Conversation<'a> {
    pub fn new(engine: &'a Engine) -> Self {
        Self {
            engine,
            memory: Memory::new(Some(&engine.reader.kinds)),
            premise: String::new(),
            whole: true,
        }
    }
    pub fn observe(&mut self, session: u64, text: &str) {
        self.memory.append(session, text);
        self.whole &= self.premise.len() + text.len() < PREMISE;
        if self.whole {
            self.premise.push_str(text);
            self.premise.push('\n');
        }
    }
    pub fn statements(&self) -> usize {
        self.memory.statements.len()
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
        if self.whole {
            if let Some(v) = super::candidate::universal(self.premise.trim(), hypothesis) {
                return Some(v);
            }
        }
        self.judge(hypothesis)
    }
    fn answer(&self, question: &str, checked: bool, candidate: bool) -> Outcome {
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
            return Outcome::Refused;
        }
        let p = plan::plan(q, now, kinds);
        let r = Reasoner {
            memory: &self.memory,
            now,
            limits: Limits::default(),
            reader: Some(&self.engine.reader),
            syntax: Some(&self.engine.syntax),
            refused: Cell::new(false),
        };
        let mut proposed = if checked {
            match candidate
                .then(|| super::candidate::preference(&self.memory, q, now))
                .flatten()
                .or_else(|| grounding::lifetime(&self.memory, q, now))
                .or_else(|| super::inventory::resolve(&self.memory, q, now))
            {
                Some(None) => return Outcome::Refused,
                Some(answer) => answer,
                None => r.run(&p),
            }
        } else {
            r.run(&p)
        };
        if checked && !grounding::supported(&self.memory, q, proposed.as_ref()) {
            return Outcome::Refused;
        }
        if candidate && !super::candidate::verify(&self.memory, q, now, &mut proposed) {
            return Outcome::Refused;
        }
        let Some(a) = proposed else {
            return if r.refused.get() {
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
        if self.statements() == 0 {
            return None;
        }
        if self.whole {
            return Some(self.engine.follows(self.premise.trim_end(), hypothesis));
        }
        let terms = self.memory.terms(hypothesis, Voice::User);
        let mut best: Vec<usize> = self
            .memory
            .search(&terms, Voice::User)
            .iter()
            .take(4)
            .map(|h| h.statement)
            .collect();
        best.sort_unstable();
        let premise: Vec<&str> = best
            .iter()
            .map(|&i| self.memory.statements[i].text.as_str())
            .collect();
        Some(self.engine.follows(&premise.join("\n"), hypothesis))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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

//! Bounded review on a private native session. No solver or answer API.
//! The caller supplies independent, immutable exam records. No callbacks,
//! user-defined Clone, shared mutable kernel, IO or learned updates.
use crate::{
    semantic::{
        bind, session::SemanticSession, unbind, SemanticBitField as Bits, SemanticRewriteStep,
        SemanticRewriter, SemanticState as State, SemanticStateDelta,
    },
    HaltingPolicy,
};
use std::{collections::BTreeSet, sync::Arc};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit<const N: usize> {
    Bind(Bits<N>),
    Unbind(Bits<N>),
    Project(Bits<N>),
    RequestAlternative,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Meaning {
    /// Canonical external reference supplied by the exact reader, never a sketch hash.
    pub interpretation: u64,
    pub frame: u64,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposal<const N: usize> {
    pub after: Meaning,
    pub source: u64,
    pub edits: Vec<Edit<N>>,
    pub pending: BTreeSet<u64>,
    pub expressions: u32,
    pub tree_ops: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Finding {
    Continue,
    Resolved,
    Insufficient,
}
/// Boundary for Iris. An independent reader must supply this record from
/// the original source. Matching the record cannot establish its truth.
pub struct Exam<const N: usize> {
    pub proposal: Proposal<N>,
    pub prior: Meaning,
    pub prior_pending: BTreeSet<u64>,
    pub before: State<N>,
    pub predicted: State<N>,
    pub pending: BTreeSet<u64>,
    pub finding: Finding,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    InvalidPlan,
    Budget,
    Provenance,
    MissingExam,
    Disagreement,
    Insufficient,
    Cycle,
    Unresolved,
    ForeignCheckpoint,
    Kernel,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Next,
    ReviewedResolution,
    Abstain(Stop),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub attempt: u32,
    pub proposal: usize,
    pub stages: Vec<SemanticStateDelta>,
    pub stability_blocked: bool,
    pub status: Status,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Spent {
    pub cycles: u32,
    pub candidates: u32,
    pub expressions: u32,
    pub tree_ops: u32,
    pub exams: u32,
}

#[derive(Debug, Clone)]
struct Kernel<const N: usize> {
    plan: Arc<[Proposal<N>]>,
    stages: Vec<SemanticStateDelta>,
}
impl<const N: usize> SemanticRewriter<N> for Kernel<N> {
    type Error = Stop;
    fn rewrite(&mut self, state: &State<N>, depth: u32) -> Result<SemanticRewriteStep<N>, Stop> {
        let p = &self.plan[depth as usize - 1];
        self.stages.clear();
        let mut next = state.clone();
        for edit in &p.edits {
            let before = next.clone();
            match edit {
                Edit::Bind(k) => next.value = bind(k, &next.value).map_err(|_| Stop::Kernel)?,
                Edit::Unbind(k) => next.value = unbind(k, &next.value).map_err(|_| Stop::Kernel)?,
                Edit::Project(m) => next.meaning_mask = m.clone(),
                Edit::RequestAlternative => {}
            }
            self.stages
                .push(SemanticStateDelta::between(&before, &next));
        }
        Ok(SemanticRewriteStep {
            state: next,
            stability_blocked: !p.pending.is_empty() && (depth as usize) < self.plan.len(),
        })
    }
}

// One controller fixes the source inventory. The reader supplies the canonical
// interpretation and frame, including scope, time and reference. BTreeSet
// canonicalizes obligations. Depth, attempt and revision are not identity.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Logical<const N: usize> {
    meaning: Meaning,
    state: State<N>,
    pending: BTreeSet<u64>,
}
#[derive(Debug, Clone)]
pub struct Checkpoint<const N: usize> {
    session: SemanticSession<Kernel<N>, N>,
    seen: Vec<Logical<N>>,
    status: Status,
}
/// Sole budget owner. Checkpoints never own or restore the counters or log.
pub struct Controller<const N: usize> {
    current: Checkpoint<N>,
    sources: BTreeSet<u64>,
    limit: u32,
    spent: Spent,
    journal: Vec<Entry>,
}

impl<const N: usize> Controller<N> {
    pub fn new(
        state: State<N>,
        meaning: Meaning,
        pending: BTreeSet<u64>,
        sources: BTreeSet<u64>,
        plan: Vec<Proposal<N>>,
        limit: u32,
    ) -> Result<Self, Stop> {
        if limit == 0
            || sources.is_empty()
            || sources.len() > 16
            || plan.is_empty()
            || plan.len() > 12
            || plan.iter().any(|p| {
                p.edits.is_empty()
                    || p.edits.len() > 12
                    || p.edits
                        .iter()
                        .any(|e| matches!(e,Edit::Bind(k)|Edit::Unbind(k) if k.count_ones()==0))
            })
        {
            return Err(Stop::InvalidPlan);
        }
        let policy = HaltingPolicy {
            min_depth: 1,
            max_depth: plan.len() as u32,
            stable_hamming_threshold: 0,
        };
        let session = SemanticSession::new(
            state.clone(),
            Kernel {
                plan: plan.into(),
                stages: vec![],
            },
            policy,
        )
        .map_err(|_| Stop::InvalidPlan)?;
        Ok(Self {
            current: Checkpoint {
                session,
                seen: vec![Logical {
                    state,
                    pending,
                    meaning,
                }],
                status: Status::Next,
            },
            sources,
            limit,
            spent: Spent::default(),
            journal: vec![],
        })
    }
    pub fn checkpoint(&self) -> Checkpoint<N> {
        self.current.clone()
    }
    pub fn resume(&mut self, point: &Checkpoint<N>) -> Result<(), Stop> {
        if !Arc::ptr_eq(
            &self.current.session.inner().plan,
            &point.session.inner().plan,
        ) {
            return Err(Stop::ForeignCheckpoint);
        }
        self.current = point.clone();
        Ok(())
    }
    pub fn state(&self) -> &State<N> {
        self.current.session.state()
    }
    pub fn spent(&self) -> Spent {
        self.spent
    }
    pub fn journal(&self) -> &[Entry] {
        &self.journal
    }
    pub fn proposal(&self, index: usize) -> Option<&Proposal<N>> {
        self.current.session.inner().plan.get(index)
    }
    pub fn advance(&mut self, exam: Option<&Exam<N>>) -> Status {
        if self.current.status != Status::Next {
            return self.current.status;
        }
        let index = self.current.session.depth() as usize;
        let p = &self.current.session.inner().plan[index];
        if self.spent.cycles >= self.limit
            || self.spent.candidates >= 12
            || p.expressions > 2048 - self.spent.expressions
            || p.tree_ops > 3 - self.spent.tree_ops
        {
            self.current.status = Status::Abstain(Stop::Budget);
            return self.current.status;
        }
        self.spent.cycles += 1;
        self.spent.candidates += 1;
        self.spent.expressions += p.expressions;
        self.spent.tree_ops += p.tree_ops;
        let mut trial = self.current.session.clone();
        let result = trial.advance(1);
        let mut entry = Entry {
            attempt: self.spent.cycles,
            proposal: index,
            stages: vec![],
            stability_blocked: false,
            status: Status::Next,
        };
        let mut accepted = None;
        let verdict = (|| {
            result.map_err(|_| Stop::Kernel)?;
            entry.stages = trial.inner().stages.clone();
            entry.stability_blocked = trial.trace().last().ok_or(Stop::Kernel)?.stability_blocked;
            if !self.sources.contains(&p.source) {
                return Err(Stop::Provenance);
            }
            let e = exam.ok_or(Stop::MissingExam)?;
            self.spent.exams += 1;
            let prior = &self.current.seen[index];
            if &e.proposal != p
                || prior.meaning != e.prior
                || prior.pending != e.prior_pending
                || &e.before != self.current.session.state()
                || &e.predicted != trial.state()
                || e.pending != p.pending
            {
                return Err(Stop::Disagreement);
            }
            let key = Logical {
                meaning: p.after.clone(),
                state: trial.state().clone(),
                pending: p.pending.clone(),
            };
            let status = match e.finding {
                Finding::Insufficient => return Err(Stop::Insufficient),
                Finding::Resolved if !key.pending.is_empty() => return Err(Stop::Disagreement),
                Finding::Resolved => Status::ReviewedResolution,
                Finding::Continue if self.current.seen.contains(&key) => return Err(Stop::Cycle),
                Finding::Continue if trial.halt_reason().is_some() => return Err(Stop::Unresolved),
                Finding::Continue => Status::Next,
            };
            accepted = Some(key);
            Ok(status)
        })();
        if let Some(key) = accepted {
            self.current.seen.push(key);
            self.current.session = trial;
        }
        self.current.status = verdict.unwrap_or_else(Status::Abstain);
        entry.status = self.current.status;
        self.journal.push(entry);
        self.current.status
    }
}
#[cfg(test)]
mod tests;

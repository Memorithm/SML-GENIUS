//! Bounded scheduler as a pure state machine.
//!
//! ```text
//! Requested -> Admitted -> Planned -> Submitted -> Completed -> Examined -> Committed
//!      |           |          |                        |            |
//!      +-----------+-- Refused / Cancelled / Failed ---+------------+
//! ```
//!
//! `Submitted` has a single exit, `Completed`: a cancelled or stale operation
//! keeps its reservation until the backend reports that it has stopped using
//! it. Every admitted operation yields exactly one [`Record`], emitted in plan
//! order. Independent operations may finish in any order, and a plan whose
//! operations all settle by themselves always gives the same records.
//!
//! Progress. An operation starts only if, once the work in flight has
//! finished, all remaining operations could still run one at a time in
//! admission order within the byte budget. The scheduler therefore never
//! parks itself with memory held by results that wait for an operation it can
//! no longer afford. The check costs one pass over the live operations.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use sml_core::tutor::hash::Digest;

use super::plan::{BackendClass, Binding, OpId, OperatorId, OutputSize, Plan};

/// Immutable output shared with dependents and with the caller.
pub type Output = Arc<Vec<u8>>;

/// Life of one operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Requested,
    Admitted,
    Planned,
    Submitted,
    Completed,
    Examined,
    Committed,
    Refused,
    Cancelled,
    Failed,
}

impl Phase {
    #[must_use]
    pub const fn can_become(self, next: Self) -> bool {
        use Phase::{
            Admitted, Cancelled, Committed, Completed, Examined, Failed, Planned, Refused,
            Requested, Submitted,
        };
        matches!(
            (self, next),
            (Requested, Admitted | Refused)
                | (Admitted, Planned | Refused | Cancelled)
                | (Planned, Submitted | Refused | Cancelled)
                | (Submitted, Completed)
                | (Completed, Examined | Refused | Cancelled | Failed)
                | (Examined, Committed | Refused | Cancelled)
        )
    }

    #[must_use]
    pub const fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Committed | Self::Refused | Self::Cancelled | Self::Failed
        )
    }
}

/// Why an operation that ran has no usable output.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    /// Reported by the operator.
    Operator(String),
    Panicked,
    /// The backend certifies that it stopped without producing an output.
    Drained,
    /// The output does not match the declared reservation.
    OutputSize {
        len: usize,
    },
    /// The output does not match the digest computed by its producer.
    Corrupt,
    /// The receipt names another model or memory generation.
    ForeignGeneration,
}

/// Why an admitted operation was not run or not published.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The model or memory generation changed before the commit.
    StaleGeneration,
    /// First operation, in plan order, that this one needed and did not get.
    Dependency(OpId),
}

/// Final state of one operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum End {
    Committed { output: Output, digest: Digest },
    Refused(Refusal),
    Cancelled,
    Failed(Fault),
}

impl End {
    const fn phase(&self) -> Phase {
        match self {
            Self::Committed { .. } => Phase::Committed,
            Self::Refused(_) => Phase::Refused,
            Self::Cancelled => Phase::Cancelled,
            Self::Failed(_) => Phase::Failed,
        }
    }
}

/// The one final record of an operation. Records come in plan order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub index: usize,
    pub op: OpId,
    pub end: End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PlanId(u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Outputs and scratch owned by the scheduler at any time.
    pub host_bytes: u64,
    /// Operations prepared or submitted at any time.
    pub max_in_flight: usize,
    /// Operations of all admitted plans that are not finished.
    pub max_live_ops: usize,
    /// Operations handed over by one [`Scheduler::prepare`] call.
    pub max_batch: usize,
    /// Younger operations that may start while an older one waits for memory.
    pub max_bypass: u32,
}

/// `max_in_flight`, `max_live_ops` or `max_batch` is zero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ZeroLimit;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdmissionError {
    /// Too much live work. The same plan can be admitted later.
    Backpressure,
    /// The plan has more operations than the scheduler ever holds.
    TooManyOperations,
    /// Even alone and one operation at a time, this step exceeds the budget.
    OverBudget {
        index: usize,
    },
    /// The plan was built for another model or memory generation.
    StaleGeneration,
    /// No backend of the required class. Nothing falls back.
    BackendUnavailable {
        index: usize,
    },
    /// The caller cancelled before admission.
    Cancelled,
    IdentifiersExhausted,
}

/// A refused plan, returned unchanged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rejected {
    pub plan: Box<Plan>,
    pub reason: AdmissionError,
}

/// Memory is reserved and the command can be built. Not yet visible to the
/// backend, so a cancellation at this point releases the memory at once.
#[derive(Debug, PartialEq, Eq)]
#[must_use = "a prepared operation holds memory until it is submitted or cancelled"]
pub struct Prepared {
    ticket: u64,
}

/// The operation was cancelled or refused before its submission.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotPlanned;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnknownPlan;

/// Everything a backend needs. Not clonable: one submission, one owner.
#[derive(Debug, PartialEq, Eq)]
#[must_use = "a submitted operation holds memory until its completion is reported"]
pub struct WorkOrder {
    pub(super) ticket: u64,
    pub(super) op: OpId,
    pub(super) binding: Binding,
    pub(super) operator: OperatorId,
    pub(super) input: Digest,
    pub(super) inputs: Vec<Output>,
    pub(super) output: OutputSize,
}

impl WorkOrder {
    #[must_use]
    pub const fn op(&self) -> OpId {
        self.op
    }
    #[must_use]
    pub const fn binding(&self) -> Binding {
        self.binding
    }
    #[must_use]
    pub const fn operator(&self) -> OperatorId {
        self.operator
    }
    /// Identity of the direct input.
    #[must_use]
    pub const fn input(&self) -> Digest {
        self.input
    }
    /// Outputs of the declared dependencies, in declaration order.
    #[must_use]
    pub fn inputs(&self) -> &[Output] {
        &self.inputs
    }
    #[must_use]
    pub const fn output(&self) -> OutputSize {
        self.output
    }

    /// Ends the order and releases its inputs.
    #[must_use]
    pub fn finish(self, result: Result<Vec<u8>, Fault>) -> Completion {
        Completion {
            ticket: self.ticket,
            op: self.op,
            binding: self.binding,
            result: result.map(|bytes| Produced {
                digest: Digest::of(&bytes),
                bytes,
            }),
        }
    }
}

/// Output bytes with the digest computed by their producer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Produced {
    pub bytes: Vec<u8>,
    pub digest: Digest,
}

/// Receipt of a backend. Plain data, because a transport may repeat, delay or
/// damage it. The scheduler trusts none of its fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Completion {
    pub ticket: u64,
    pub op: OpId,
    pub binding: Binding,
    pub result: Result<Produced, Fault>,
}

/// A receipt that matches no submitted operation. The state is unchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompletionError {
    /// Never issued by this scheduler.
    UnknownTicket,
    /// Issued, but not submitted yet.
    NotSubmitted,
    /// Already reported: a duplicate.
    AlreadySettled,
    /// The ticket belongs to another operation.
    WrongOperation,
}

macro_rules! plain_error {
    ($($t:ty => $m:literal),* $(,)?) => {$(
        impl fmt::Display for $t {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, concat!($m, ": {:?}"), self)
            }
        }
        impl std::error::Error for $t {}
    )*};
}
plain_error! {
    Fault => "operation failed",
    AdmissionError => "plan not admitted",
    NotPlanned => "operation is no longer planned",
    UnknownPlan => "no such live plan",
    CompletionError => "completion ignored",
    ZeroLimit => "scheduler limits",
}

#[derive(Clone, Debug)]
struct LiveOp {
    phase: Phase,
    /// Set while in flight: the end to apply once the backend has finished.
    doom: Option<End>,
    end: Option<End>,
    /// Present from `Examined` until no operation needs it any more.
    output: Option<(Output, Digest)>,
    /// Bytes of this operation counted in `Scheduler::held`.
    held: u64,
    /// Operations that may still read the output.
    readers: usize,
    /// True once this operation no longer reads its dependencies.
    inputs_done: bool,
    bypassed: u32,
}

impl LiveOp {
    fn step(&mut self, next: Phase) {
        assert!(
            self.phase.can_become(next),
            "illegal transition {:?} -> {next:?}",
            self.phase
        );
        self.phase = next;
    }
}

#[derive(Clone, Debug)]
struct LivePlan {
    plan: Plan,
    ops: Vec<LiveOp>,
    /// Operations before this position have been recorded.
    cursor: usize,
}

impl LivePlan {
    fn ready(&self, i: usize) -> bool {
        let op = &self.plan.ops[i];
        self.ops[i].phase == Phase::Admitted
            && op.deps.iter().all(|&d| self.ops[d].output.is_some())
            && op
                .previous
                .is_none_or(|p| self.ops[p].phase == Phase::Committed)
    }
}

/// See the module documentation.
#[derive(Clone, Debug)]
pub struct Scheduler {
    limits: Limits,
    backend: BackendClass,
    binding: Binding,
    /// Keyed by the ticket of the first operation, hence by admission order.
    /// Operation `i` of a plan has ticket `key + i`.
    plans: BTreeMap<u64, LivePlan>,
    next_ticket: u64,
    held: u64,
    peak: u64,
    in_flight: usize,
    live_ops: usize,
}

impl Scheduler {
    /// `backend` is the only class this scheduler can serve.
    pub fn new(limits: Limits, backend: BackendClass, binding: Binding) -> Result<Self, ZeroLimit> {
        if limits.max_in_flight == 0 || limits.max_live_ops == 0 || limits.max_batch == 0 {
            return Err(ZeroLimit);
        }
        Ok(Self {
            limits,
            backend,
            binding,
            plans: BTreeMap::new(),
            next_ticket: 0,
            held: 0,
            peak: 0,
            in_flight: 0,
            live_ops: 0,
        })
    }

    #[must_use]
    pub const fn limits(&self) -> Limits {
        self.limits
    }
    #[must_use]
    pub const fn binding(&self) -> Binding {
        self.binding
    }
    /// Bytes reserved now.
    #[must_use]
    pub const fn held_bytes(&self) -> u64 {
        self.held
    }
    /// Largest value reached by [`Self::held_bytes`].
    #[must_use]
    pub const fn peak_bytes(&self) -> u64 {
        self.peak
    }
    #[must_use]
    pub const fn in_flight(&self) -> usize {
        self.in_flight
    }
    #[must_use]
    pub const fn live_ops(&self) -> usize {
        self.live_ops
    }
    #[must_use]
    pub fn is_idle(&self) -> bool {
        self.plans.is_empty()
    }
    /// Plans with at least one operation not recorded, oldest first.
    #[must_use]
    pub fn live_plans(&self) -> Vec<PlanId> {
        self.plans.keys().map(|&k| PlanId(k)).collect()
    }
    /// Phase of an operation of a live plan.
    #[must_use]
    pub fn phase(&self, plan: PlanId, index: usize) -> Option<Phase> {
        self.plans.get(&plan.0)?.ops.get(index).map(|op| op.phase)
    }

    /// Admits a whole plan or none of it.
    pub fn admit(&mut self, plan: Plan) -> Result<PlanId, Rejected> {
        match self.check(&plan) {
            Err(reason) => Err(Rejected {
                plan: Box::new(plan),
                reason,
            }),
            Ok((key, next)) => {
                let mut readers = vec![0usize; plan.len()];
                for &d in plan.ops.iter().flat_map(|op| &op.deps) {
                    readers[d] += 1;
                }
                let ops = readers
                    .into_iter()
                    .map(|readers| {
                        let mut op = LiveOp {
                            phase: Phase::Requested,
                            doom: None,
                            end: None,
                            output: None,
                            held: 0,
                            readers,
                            inputs_done: false,
                            bypassed: 0,
                        };
                        op.step(Phase::Admitted);
                        op
                    })
                    .collect();
                self.live_ops += plan.len();
                self.next_ticket = next;
                self.plans.insert(
                    key,
                    LivePlan {
                        plan,
                        ops,
                        cursor: 0,
                    },
                );
                Ok(PlanId(key))
            }
        }
    }

    /// First ticket of the plan and first ticket after it.
    fn check(&self, plan: &Plan) -> Result<(u64, u64), AdmissionError> {
        if plan.binding() != self.binding {
            return Err(AdmissionError::StaleGeneration);
        }
        let foreign = |op: &super::plan::PlannedOp| op.request.backend != self.backend;
        if let Some(index) = plan.ops.iter().position(foreign) {
            return Err(AdmissionError::BackendUnavailable { index });
        }
        if plan.len() > self.limits.max_live_ops {
            return Err(AdmissionError::TooManyOperations);
        }
        let fresh = vec![Load::Waiting; plan.len()];
        replay(plan, &fresh, &mut 0, self.limits.host_bytes)
            .map_err(|index| AdmissionError::OverBudget { index })?;
        if plan.len() > self.limits.max_live_ops - self.live_ops {
            return Err(AdmissionError::Backpressure);
        }
        let count = u64::try_from(plan.len()).map_err(|_| AdmissionError::IdentifiersExhausted)?;
        let next = self
            .next_ticket
            .checked_add(count)
            .ok_or(AdmissionError::IdentifiersExhausted)?;
        Ok((self.next_ticket, next))
    }

    /// Reserves memory for the next compatible operations, oldest first.
    ///
    /// All operations of a batch use the same operator representation. Their
    /// outputs are separate reservations and none depends on another. An
    /// empty batch means that a completion is needed first, or that the
    /// scheduler is idle.
    #[must_use = "prepared operations hold memory"]
    pub fn prepare(&mut self) -> Vec<Prepared> {
        let mut batch = Vec::new();
        let mut name = None;
        let mut blocked: Vec<(u64, usize)> = Vec::new();
        let candidates: Vec<(u64, usize)> = self
            .plans
            .iter()
            .flat_map(|(&k, p)| {
                (p.cursor..p.ops.len())
                    .filter(|&i| p.ready(i))
                    .map(move |i| (k, i))
            })
            .collect();
        for (key, i) in candidates {
            if batch.len() == self.limits.max_batch || self.in_flight == self.limits.max_in_flight {
                break;
            }
            let exhausted =
                |&(k, j): &(u64, usize)| self.plans[&k].ops[j].bypassed >= self.limits.max_bypass;
            if blocked.iter().any(exhausted) {
                break;
            }
            let op = &self.plans[&key].plan.ops[i];
            let operator = op.request.operator.name;
            if name.is_some_and(|n| n != operator) {
                continue;
            }
            let bytes = op.peak_bytes();
            let fits = self
                .held
                .checked_add(bytes)
                .is_some_and(|total| total <= self.limits.host_bytes);
            if !fits || !self.can_finish_after(key, i) {
                blocked.push((key, i));
                continue;
            }
            name = Some(operator);
            for &(k, j) in &blocked {
                self.op_mut(k, j).bypassed += 1;
            }
            let live = self.op_mut(key, i);
            live.step(Phase::Planned);
            live.held = bytes;
            self.held += bytes;
            self.peak = self.peak.max(self.held);
            self.in_flight += 1;
            batch.push(Prepared {
                ticket: key + i as u64,
            });
        }
        batch
    }

    fn op_mut(&mut self, key: u64, i: usize) -> &mut LiveOp {
        &mut self.plans.get_mut(&key).expect("live plan").ops[i]
    }

    /// Could everything still run one by one if `(key, i)` started now?
    fn can_finish_after(&self, key: u64, i: usize) -> bool {
        let mut held = 0u64;
        let mut loads = Vec::with_capacity(self.plans.len());
        for (&k, p) in &self.plans {
            let mut row: Vec<Load> = p
                .ops
                .iter()
                .zip(&p.plan.ops)
                .enumerate()
                .map(|(j, (live, op))| match live.phase {
                    Phase::Admitted if (k, j) != (key, i) => Load::Waiting,
                    // Scratch is gone once the work in flight has finished.
                    Phase::Admitted | Phase::Planned | Phase::Submitted => {
                        Load::Holding(op.output_bytes())
                    }
                    _ => Load::Holding(live.held),
                })
                .collect();
            settle(&p.plan, &mut row);
            for load in &row {
                if let Load::Holding(n) = load {
                    match held.checked_add(*n) {
                        Some(sum) => held = sum,
                        None => return false,
                    }
                }
            }
            loads.push(row);
        }
        self.plans
            .values()
            .zip(&loads)
            .all(|(p, row)| replay(&p.plan, row, &mut held, self.limits.host_bytes).is_ok())
    }

    /// Hands a prepared operation to the backend.
    pub fn submit(&mut self, prepared: Prepared) -> Result<WorkOrder, NotPlanned> {
        let (key, i) = self.locate(prepared.ticket).ok_or(NotPlanned)?;
        let p = self.plans.get_mut(&key).ok_or(NotPlanned)?;
        if p.ops[i].phase != Phase::Planned {
            return Err(NotPlanned);
        }
        p.ops[i].step(Phase::Submitted);
        let op = &p.plan.ops[i];
        let input = |&d: &usize| {
            let (bytes, _) = p.ops[d].output.as_ref().expect("a ready operation");
            Arc::clone(bytes)
        };
        Ok(WorkOrder {
            ticket: prepared.ticket,
            op: op.id,
            binding: p.plan.binding(),
            operator: op.request.operator,
            input: op.request.input,
            inputs: op.deps.iter().map(input).collect(),
            output: op.request.output,
        })
    }

    fn locate(&self, ticket: u64) -> Option<(u64, usize)> {
        let (&key, p) = self.plans.range(..=ticket).next_back()?;
        let i = usize::try_from(ticket - key).ok()?;
        (i < p.ops.len()).then_some((key, i))
    }

    /// Reconciles one receipt and returns the records it makes final.
    pub fn complete(
        &mut self,
        completion: Completion,
    ) -> Result<Vec<(PlanId, Record)>, CompletionError> {
        if completion.ticket >= self.next_ticket {
            return Err(CompletionError::UnknownTicket);
        }
        let (key, i) = self
            .locate(completion.ticket)
            .ok_or(CompletionError::AlreadySettled)?;
        let p = &self.plans[&key];
        match p.ops[i].phase {
            Phase::Submitted => {}
            Phase::Requested | Phase::Admitted | Phase::Planned => {
                return Err(CompletionError::NotSubmitted)
            }
            _ => return Err(CompletionError::AlreadySettled),
        }
        let planned = &p.plan.ops[i];
        if completion.op != planned.id {
            return Err(CompletionError::WrongOperation);
        }
        let verdict = examine(completion, p.plan.binding(), planned.request.output);
        self.in_flight -= 1;
        let op = self.op_mut(key, i);
        op.step(Phase::Completed);
        let doom = op.doom.take();
        match (doom, verdict) {
            (Some(end), _) => self.end(key, i, end),
            (None, Err(fault)) => self.end(key, i, End::Failed(fault)),
            (None, Ok((bytes, digest))) => {
                let kept = bytes.len() as u64;
                let op = self.op_mut(key, i);
                op.step(Phase::Examined);
                op.output = Some((Arc::new(bytes), digest));
                let freed = op.held - kept;
                op.held = kept;
                self.held -= freed;
                self.inputs_done(key, i);
            }
        }
        Ok(self.record(key))
    }

    /// Cancels every operation of the plan that is not committed. Operations
    /// in flight keep their memory until their completion is reported.
    pub fn cancel(&mut self, plan: PlanId) -> Result<Vec<(PlanId, Record)>, UnknownPlan> {
        if !self.plans.contains_key(&plan.0) {
            return Err(UnknownPlan);
        }
        self.stop(plan.0, &End::Cancelled);
        Ok(self.record(plan.0))
    }

    /// Declares a new model or memory generation. Work bound to the previous
    /// one is refused, even if that generation comes back later.
    pub fn advance(&mut self, binding: Binding) -> Vec<(PlanId, Record)> {
        self.binding = binding;
        let stale: Vec<u64> = self
            .plans
            .iter()
            .filter(|(_, p)| p.plan.binding() != binding)
            .map(|(&k, _)| k)
            .collect();
        let mut out = Vec::new();
        for key in stale {
            self.stop(key, &End::Refused(Refusal::StaleGeneration));
            out.extend(self.record(key));
        }
        out
    }

    fn stop(&mut self, key: u64, end: &End) {
        for i in 0..self.plans[&key].ops.len() {
            let op = self.op_mut(key, i);
            match op.phase {
                Phase::Submitted => {
                    op.doom.get_or_insert_with(|| end.clone());
                }
                Phase::Planned => {
                    self.in_flight -= 1;
                    self.end(key, i, end.clone());
                }
                phase if !phase.is_terminal() => self.end(key, i, end.clone()),
                _ => {}
            }
        }
    }

    /// Terminal state without a published output. An output already handed to
    /// a submitted operation stays counted until that operation completes.
    fn end(&mut self, key: u64, i: usize, end: End) {
        let op = self.op_mut(key, i);
        op.step(end.phase());
        op.end = Some(end);
        if op.output.take().is_none() {
            let freed = std::mem::take(&mut op.held);
            self.held -= freed;
        }
        self.inputs_done(key, i);
        self.release_if_unused(key, i);
    }

    /// The operation will not read its dependencies again.
    fn inputs_done(&mut self, key: u64, i: usize) {
        if std::mem::replace(&mut self.op_mut(key, i).inputs_done, true) {
            return;
        }
        for n in 0..self.plans[&key].plan.ops[i].deps.len() {
            let d = self.plans[&key].plan.ops[i].deps[n];
            self.op_mut(key, d).readers -= 1;
            self.release_if_unused(key, d);
        }
    }

    fn release_if_unused(&mut self, key: u64, i: usize) {
        let op = self.op_mut(key, i);
        if op.phase.is_terminal() && op.readers == 0 {
            op.output = None;
            let freed = std::mem::take(&mut op.held);
            self.held -= freed;
        }
    }

    /// Commits and records in plan order as far as possible.
    fn record(&mut self, key: u64) -> Vec<(PlanId, Record)> {
        let mut out = Vec::new();
        loop {
            let p = &self.plans[&key];
            let i = p.cursor;
            if i == p.ops.len() {
                self.live_ops -= i;
                self.plans.remove(&key);
                break;
            }
            match p.ops[i].phase {
                Phase::Examined => {
                    let op = self.op_mut(key, i);
                    op.step(Phase::Committed);
                    let (output, digest) = op.output.clone().expect("an examined output");
                    op.end = Some(End::Committed { output, digest });
                    self.release_if_unused(key, i);
                }
                Phase::Admitted => {
                    // All earlier operations are final, so the first missing
                    // one does not depend on the completion order.
                    let op = &p.plan.ops[i];
                    let missing = op
                        .deps
                        .iter()
                        .chain(&op.previous)
                        .filter(|&&d| p.ops[d].phase != Phase::Committed)
                        .min();
                    let Some(&d) = missing else { break };
                    let cause = p.plan.ops[d].id;
                    self.end(key, i, End::Refused(Refusal::Dependency(cause)));
                }
                phase if phase.is_terminal() => {}
                _ => break,
            }
            let p = self.plans.get_mut(&key).expect("live plan");
            p.cursor += 1;
            out.push((
                PlanId(key),
                Record {
                    index: i,
                    op: p.plan.ops[i].id,
                    end: p.ops[i].end.take().expect("a final state"),
                },
            ));
        }
        out
    }
}

fn examine(
    completion: Completion,
    binding: Binding,
    size: OutputSize,
) -> Result<(Vec<u8>, Digest), Fault> {
    if completion.binding != binding {
        return Err(Fault::ForeignGeneration);
    }
    let Produced { bytes, digest } = completion.result?;
    if !size.admits(bytes.len()) {
        return Err(Fault::OutputSize { len: bytes.len() });
    }
    if Digest::of(&bytes) != digest {
        return Err(Fault::Corrupt);
    }
    Ok((bytes, digest))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Load {
    /// Not started: will need its peak, then keep its output.
    Waiting,
    /// Started or finished: keeps this many bytes until released.
    Holding(u64),
}

/// Once the work in flight has finished, everything before the first waiting
/// operation is committed, and outputs that nobody will read are released.
fn settle(plan: &Plan, loads: &mut [Load]) {
    let is_waiting = |load: &Load| *load == Load::Waiting;
    let first = loads.iter().position(is_waiting).unwrap_or(loads.len());
    let mut needed = vec![false; first];
    for (op, load) in plan.ops.iter().zip(loads.iter()) {
        for &d in op.deps.iter().filter(|&&d| is_waiting(load) && d < first) {
            needed[d] = true;
        }
    }
    for (load, needed) in loads.iter_mut().zip(needed) {
        if !needed {
            *load = Load::Holding(0);
        }
    }
}

/// Runs the waiting operations one at a time in plan order, on paper. `held`
/// counts the bytes held at the start and is updated to the end of the plan.
/// Returns the first operation that does not fit in `limit`.
fn replay(plan: &Plan, loads: &[Load], held: &mut u64, limit: u64) -> Result<(), usize> {
    let mut readers = vec![0usize; plan.len()];
    for (op, load) in plan.ops.iter().zip(loads) {
        if *load == Load::Waiting {
            op.deps.iter().for_each(|&d| readers[d] += 1);
        }
    }
    let mut kept: Vec<u64> = loads
        .iter()
        .map(|load| match load {
            Load::Waiting => 0,
            Load::Holding(n) => *n,
        })
        .collect();
    for (i, op) in plan.ops.iter().enumerate() {
        if loads[i] == Load::Waiting {
            let peak = held.checked_add(op.peak_bytes()).ok_or(i)?;
            if peak > limit {
                return Err(i);
            }
            kept[i] = op.output_bytes();
            *held += kept[i];
            for &d in &op.deps {
                readers[d] -= 1;
                if readers[d] == 0 {
                    *held -= std::mem::take(&mut kept[d]);
                }
            }
        }
        // Everything up to `i` is now committed.
        if readers[i] == 0 {
            *held -= std::mem::take(&mut kept[i]);
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "scheduler_tests.rs"]
mod tests;

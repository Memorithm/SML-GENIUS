//! Immutable execution plans. A dependency must already be in the plan, so a
//! plan is acyclic by construction and its order is a valid serial order.

use std::collections::BTreeMap;
use std::fmt;

use sml_core::tutor::hash::{Canonical, Digest};

/// Exact model image and memory snapshot that every operation reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Binding {
    pub model: Digest,
    pub memory: Digest,
}

/// Semantic operator. `revision` identifies its parameters (for example the
/// coefficients of a gate bank), `name` its representation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OperatorId {
    pub name: &'static str,
    pub revision: Digest,
}

/// Where an operation must run. A requirement is never relaxed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackendClass {
    Cpu,
    Gpu,
}

/// Ordering constraint beyond the declared dependencies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Depends on nothing but the declared inputs.
    Pure,
    /// One step of an ordered recurrence or of a sequence of proposed memory
    /// writes. It starts only once the previous step of the same stream has
    /// been committed. Streams are local to a plan.
    Ordered { stream: u64 },
}

/// Size of the output reservation, in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputSize {
    Exact(u64),
    AtMost(u64),
}

impl OutputSize {
    /// Bytes reserved before the operation starts.
    #[must_use]
    pub const fn reserved(self) -> u64 {
        match self {
            Self::Exact(n) | Self::AtMost(n) => n,
        }
    }

    #[must_use]
    pub fn admits(self, len: usize) -> bool {
        u64::try_from(len).is_ok_and(|len| match self {
            Self::Exact(n) => len == n,
            Self::AtMost(n) => len <= n,
        })
    }
}

/// Declaration of one operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpRequest {
    pub operator: OperatorId,
    /// Identity of the direct input, excluding dependency outputs.
    pub input: Digest,
    /// Operations whose outputs are read, in the order the operator expects.
    pub deps: Vec<OpId>,
    pub effect: Effect,
    pub backend: BackendClass,
    pub output: OutputSize,
    /// Working memory, released when the backend reports completion.
    pub scratch_bytes: u64,
}

/// Stable identity: the same declaration in the same task and generation has
/// the same identity in every run, whatever the scheduling.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OpId(pub Digest);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanError {
    Empty,
    /// The plan already holds its declared maximum of operations.
    Full,
    /// The dependency is not an earlier operation of this plan.
    UnknownDependency(OpId),
    RepeatedDependency(OpId),
    /// The same pure operation is already in the plan: reuse its identity.
    DuplicateOperation(OpId),
    /// Output and scratch bytes do not fit in a `u64`.
    BytesOverflow,
}

impl fmt::Display for PlanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "execution plan refused: {self:?}")
    }
}

impl std::error::Error for PlanError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PlannedOp {
    pub id: OpId,
    pub request: OpRequest,
    /// Plan positions of `request.deps`, in the same order.
    pub deps: Vec<usize>,
    /// Previous step of the same ordered stream.
    pub previous: Option<usize>,
}

impl PlannedOp {
    pub fn output_bytes(&self) -> u64 {
        self.request.output.reserved()
    }

    /// Checked by the planner, so the sum cannot overflow.
    pub fn peak_bytes(&self) -> u64 {
        self.output_bytes() + self.request.scratch_bytes
    }
}

/// A validated, immutable plan for one task and one generation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    task: Digest,
    binding: Binding,
    pub(super) ops: Vec<PlannedOp>,
}

impl Plan {
    #[must_use]
    pub const fn task(&self) -> Digest {
        self.task
    }

    #[must_use]
    pub const fn binding(&self) -> Binding {
        self.binding
    }

    /// Number of operations, never zero.
    #[allow(clippy::len_without_is_empty)]
    #[must_use]
    pub fn len(&self) -> usize {
        self.ops.len()
    }

    #[must_use]
    pub fn op_id(&self, index: usize) -> Option<OpId> {
        self.ops.get(index).map(|op| op.id)
    }
}

/// Builds one [`Plan`]. A refused operation leaves the plan unchanged.
#[derive(Clone, Debug)]
pub struct Planner {
    plan: Plan,
    index: BTreeMap<OpId, usize>,
    /// Last position and number of steps of each ordered stream.
    streams: BTreeMap<u64, (usize, u64)>,
    max_ops: usize,
}

impl Planner {
    #[must_use]
    pub fn new(task: Digest, binding: Binding, max_ops: usize) -> Self {
        Self {
            plan: Plan {
                task,
                binding,
                ops: Vec::new(),
            },
            index: BTreeMap::new(),
            streams: BTreeMap::new(),
            max_ops,
        }
    }

    pub fn push(&mut self, request: OpRequest) -> Result<OpId, PlanError> {
        let position = self.plan.ops.len();
        if position >= self.max_ops {
            return Err(PlanError::Full);
        }
        request
            .output
            .reserved()
            .checked_add(request.scratch_bytes)
            .ok_or(PlanError::BytesOverflow)?;
        let mut deps = Vec::with_capacity(request.deps.len());
        for id in &request.deps {
            let at = *self
                .index
                .get(id)
                .ok_or(PlanError::UnknownDependency(*id))?;
            if deps.contains(&at) {
                return Err(PlanError::RepeatedDependency(*id));
            }
            deps.push(at);
        }
        let (previous, step) = match request.effect {
            Effect::Pure => (None, 0),
            Effect::Ordered { stream } => match self.streams.get(&stream) {
                Some(&(last, steps)) => (Some(last), steps),
                None => (None, 0),
            },
        };
        let id = self.identity(&request, step);
        if self.index.contains_key(&id) {
            return Err(PlanError::DuplicateOperation(id));
        }
        if let Effect::Ordered { stream } = request.effect {
            self.streams.insert(stream, (position, step + 1));
        }
        self.index.insert(id, position);
        self.plan.ops.push(PlannedOp {
            id,
            request,
            deps,
            previous,
        });
        Ok(id)
    }

    pub fn finish(self) -> Result<Plan, PlanError> {
        if self.plan.ops.is_empty() {
            return Err(PlanError::Empty);
        }
        Ok(self.plan)
    }

    fn identity(&self, r: &OpRequest, step: u64) -> OpId {
        let mut c = Canonical::new("SML_NIR_OP_V1");
        c.digest(&self.plan.task)
            .digest(&self.plan.binding.model)
            .digest(&self.plan.binding.memory)
            .str(r.operator.name)
            .digest(&r.operator.revision)
            .digest(&r.input)
            .u64(r.deps.len() as u64);
        for d in &r.deps {
            c.digest(&d.0);
        }
        match r.effect {
            Effect::Pure => c.str("pure"),
            Effect::Ordered { stream } => c.str("ordered").u64(stream).u64(step),
        };
        c.str(match r.backend {
            BackendClass::Cpu => "cpu",
            BackendClass::Gpu => "gpu",
        });
        match r.output {
            OutputSize::Exact(n) => c.str("exact").u64(n),
            OutputSize::AtMost(n) => c.str("at-most").u64(n),
        };
        c.u64(r.scratch_bytes);
        OpId(c.finish())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn binding() -> Binding {
        Binding {
            model: Digest::of(b"model"),
            memory: Digest::of(b"memory"),
        }
    }

    fn request(input: &[u8], deps: Vec<OpId>, effect: Effect) -> OpRequest {
        OpRequest {
            operator: OperatorId {
                name: "test",
                revision: Digest::ZERO,
            },
            input: Digest::of(input),
            deps,
            effect,
            backend: BackendClass::Cpu,
            output: OutputSize::Exact(8),
            scratch_bytes: 0,
        }
    }

    #[test]
    fn refusals_leave_the_plan_unchanged() {
        let mut p = Planner::new(Digest::ZERO, binding(), 2);
        assert_eq!(p.clone().finish(), Err(PlanError::Empty));
        let ghost = OpId(Digest::of(b"ghost"));
        assert_eq!(
            p.push(request(b"a", vec![ghost], Effect::Pure)),
            Err(PlanError::UnknownDependency(ghost))
        );
        let mut huge = request(b"a", vec![], Effect::Pure);
        huge.scratch_bytes = u64::MAX;
        assert_eq!(p.push(huge), Err(PlanError::BytesOverflow));
        let a = p.push(request(b"a", vec![], Effect::Pure)).unwrap();
        assert_eq!(
            p.push(request(b"a", vec![], Effect::Pure)),
            Err(PlanError::DuplicateOperation(a))
        );
        assert_eq!(
            p.push(request(b"b", vec![a, a], Effect::Pure)),
            Err(PlanError::RepeatedDependency(a))
        );
        p.push(request(b"b", vec![a], Effect::Pure)).unwrap();
        assert_eq!(
            p.push(request(b"c", vec![], Effect::Pure)),
            Err(PlanError::Full)
        );
        assert_eq!(p.finish().unwrap().len(), 2);
    }

    #[test]
    fn identical_ordered_steps_are_distinct_and_chained() {
        let mut p = Planner::new(Digest::ZERO, binding(), 8);
        let step = |s| request(b"write", vec![], Effect::Ordered { stream: s });
        let ids: Vec<_> = [1, 1, 2, 1].map(|s| p.push(step(s)).unwrap()).to_vec();
        let plan = p.finish().unwrap();
        assert!((0..4).all(|i| (0..i).all(|j| ids[i] != ids[j])));
        let previous: Vec<_> = plan.ops.iter().map(|o| o.previous).collect();
        assert_eq!(previous, [None, Some(0), None, Some(1)]);
    }

    #[test]
    fn identity_is_stable_and_covers_every_declared_field() {
        let id = |task: &[u8], b: Binding, change: &dyn Fn(&mut OpRequest)| {
            let mut p = Planner::new(Digest::of(task), b, 4);
            let first = p.push(request(b"first", vec![], Effect::Pure)).unwrap();
            let mut r = request(b"x", vec![], Effect::Pure);
            change(&mut r);
            if r.scratch_bytes == 77 {
                r.deps = vec![first];
                r.scratch_bytes = 0;
            }
            p.push(r).unwrap()
        };
        let base = id(b"t", binding(), &|_| ());
        assert_eq!(base, id(b"t", binding(), &|_| ()));
        let other = Digest::of(b"other");
        let (mut m, mut k) = (binding(), binding());
        m.model = other;
        k.memory = other;
        let changed = [
            id(b"u", binding(), &|_| ()),
            id(b"t", m, &|_| ()),
            id(b"t", k, &|_| ()),
            id(b"t", binding(), &|r| r.operator.name = "other"),
            id(b"t", binding(), &|r| r.operator.revision = other),
            id(b"t", binding(), &|r| r.input = other),
            id(b"t", binding(), &|r| r.scratch_bytes = 77),
            id(b"t", binding(), &|r| {
                r.effect = Effect::Ordered { stream: 0 }
            }),
            id(b"t", binding(), &|r| r.backend = BackendClass::Gpu),
            id(b"t", binding(), &|r| r.output = OutputSize::AtMost(8)),
            id(b"t", binding(), &|r| r.output = OutputSize::Exact(9)),
            id(b"t", binding(), &|r| r.scratch_bytes = 1),
        ];
        for (i, a) in changed.iter().enumerate() {
            assert_ne!(*a, base, "field {i} is not part of the identity");
            assert!(changed[..i].iter().all(|b| a != b));
        }
    }
}

//! NIR-01 and NIR-02: typed execution plans, a bounded scheduler with a serial
//! reference, and the choice of a qualified implementation. Research path,
//! opt-in. No default route uses it.
//!
//! The scheduler decides *when* a declared operation runs. A [`Backend`]
//! decides *how*. Neither may change the answer: whatever the completion
//! order, the records of a plan equal those of [`serial_reference`], which
//! shares no scheduling code.
//!
//! * [`Planner`] builds an immutable [`Plan`]: one model and memory
//!   generation, stable operation identities, dependencies, reservations.
//! * [`Scheduler`] is a pure state machine: no thread, clock or I/O.
//! * [`run_threaded`] drives it with a fixed set of CPU workers.
//! * [`anf`] runs the existing `Pvp6Bank` evaluator as plan operations.
//! * [`Registry`] (NIR-02) selects a qualified implementation for a declared
//!   target, or refuses. [`program`] applies it to factored ANF programs on
//!   CPU and, with the `portable-gpu` feature, on WGPU.
//! * [`derived`] (NIR-03) keeps outputs of pure operations for later plans,
//!   and rebuilds them exactly once they are gone.
//!
//! Byte budgets account for declared outputs and scratch owned by the
//! scheduler. They are not a measurement of process memory. Nothing here is
//! evidence of a speed-up. See `docs/SML-NIR-01-EXECUTION-SCHEDULER.md`,
//! `docs/SML-NIR-02-OPERATOR-REGISTRY.md` and `docs/SML-NIR-03-DERIVED-STATE.md`.

pub mod anf;
pub mod derived;
mod drive;
mod plan;
pub mod program;
mod registry;
mod scheduler;
#[cfg(feature = "portable-gpu")]
pub mod wgpu;

pub use drive::{run_threaded, serial_reference, Backend};
pub use plan::{
    BackendClass, Binding, Effect, OpId, OpRequest, OperatorId, OutputSize, Plan, PlanError,
    Planner,
};
pub use registry::{
    Cost, CostTable, Descriptor, Device, DuplicateImplementation, Need, NoImplementation, Panel,
    Placement, Reason, Registry, Rejection, RepeatedCost, Resources, Selection, Status, Target,
    WorkloadClass,
};
pub use scheduler::{
    AdmissionError, Completion, CompletionError, End, Fault, Limits, NotPlanned, Output, Phase,
    PlanId, Prepared, Produced, Record, Refusal, Rejected, Scheduler, UnknownPlan, WorkOrder,
    ZeroLimit,
};

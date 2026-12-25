//! NIR-01: typed execution plans and a bounded scheduler with a serial
//! reference. Research path, opt-in, CPU only. No default route uses it.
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
//!
//! Byte budgets account for declared outputs and scratch owned by the
//! scheduler. They are not a measurement of process memory. Nothing here is
//! evidence of a speed-up. See `docs/SML-NIR-01-EXECUTION-SCHEDULER.md`.

pub mod anf;
mod drive;
mod plan;
mod scheduler;

pub use drive::{run_threaded, serial_reference, Backend};
pub use plan::{
    BackendClass, Binding, Effect, OpId, OpRequest, OperatorId, OutputSize, Plan, PlanError,
    Planner,
};
pub use scheduler::{
    AdmissionError, Completion, CompletionError, End, Fault, Limits, NotPlanned, Output, Phase,
    PlanId, Prepared, Produced, Record, Refusal, Rejected, Scheduler, UnknownPlan, WorkOrder,
    ZeroLimit,
};

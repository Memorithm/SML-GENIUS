//! NIR-03: working memory for derived states that can always be rebuilt.
//!
//! The cache holds outputs of pure plan operations, never learned knowledge,
//! episodic evidence or any source. It never writes to CCOS: a memory snapshot
//! is only a digest in the [`Scope`] of an entry.
//!
//! * An entry is named by everything its bytes depend on ([`Recipe`]).
//! * Bytes are published after a digest check. Later copies, from local
//!   storage or from a rebuild, must match that digest or are not served.
//! * Memory is released by payload. A payload shared by several entries, or
//!   still held by a reader, never counts as free before it really is.
//! * [`Policy::WorkPerByte`] is compared with the control
//!   [`Policy::Recency`]. Both give the same answers.
//!
//! See `docs/SML-NIR-03-DERIVED-STATE.md`. No default route uses it.

mod cache;
mod plan;
mod retention;
mod storage;

pub use cache::{
    CacheError, Counters, DerivedCache, DerivedId, Limits, Rebuild, Recipe, Scope, Ticket,
};
pub use plan::{recipes, CachedBackend, Metered, PlanSource};
pub use retention::Policy;
pub use storage::{DirStore, LocalStore, Recovery};

#[cfg(test)]
mod tests;

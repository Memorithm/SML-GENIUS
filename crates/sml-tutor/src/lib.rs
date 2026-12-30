#![forbid(unsafe_code)]

//! SML-TUTOR massive continual-learning engine (P1 foundation).
//!
//! The native learning and examination modules live in `sml_core::tutor`.
//! This crate retains orchestration, storage and compatibility. It separates four roles
//! that must never be merged:
//!
//! * the **scheduler** ([`scheduler`], [`executor`]) decides *what* runs and
//!   *where*; it can never certify anything;
//! * **teachers** ([`teacher`]) propose lessons and are never trusted;
//! * the **examiner** ([`mastery`]) is the only code that can mint a
//!   [`mastery::Certificate`], and its admission rule (every cohort exactly
//!   100 %, abstention counted as failure) has no tunable threshold;
//! * the **consolidator** ([`store`]) only accepts certified entries and
//!   publishes them with compare-and-swap transactions.
//!
//! What this crate does *not* claim: it does not by itself teach French,
//! English, Mathematics or Rust. It is the orchestration and memory substrate
//! that native learners plug into. The built-in [`anf_lesson`] learner is a
//! native GF(2) ANF induction workload used to qualify the engine.

pub use sml_core::tutor::agentic_learning;
pub mod adaptive_session;
pub mod agentic_cycle;
pub mod anf_lesson;
pub mod archive;
pub mod ccos;
pub mod domain;
pub mod engine;
pub mod episodic;
pub mod executor;
pub mod g25;
pub mod g25_population;
pub mod gap;
pub mod graph;
pub mod hash;
pub mod host_probe;
mod hypothesis;
pub mod journal;
pub mod langlands;
pub mod lesson;
pub mod mastery;
pub mod native_executor;
pub mod qwl_exam;
pub mod registry;
pub mod resources;
pub mod scheduler;
pub mod store;
pub mod study_frames;
pub mod study_packet;
pub mod study_priority;
pub mod supervisor;
pub mod teacher;
pub mod telemetry;

/// Training and experimental replay of SML-Genius's native POSIT inference head.
pub mod posit_nli;

// Read-only, opt-in local tools and evidence screening.
pub use sml_core::tutor::{agentic_evidence, agentic_tools, evidence_deliberation};

// Experimental, trusted-host admission only; no serving model writes.
pub use sml_core::tutor::{adaptive_review, tool_composition};

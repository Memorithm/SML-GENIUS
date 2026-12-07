//! # sml-qwl07 — QWL-07 hybrid Qwen4 x SML research adapters
//!
//! Software-only adapters that reuse native SML-GENIUS mechanisms as
//! *external*, bounded, reversible companions of a large language model
//! (QWEN4-WEIGHT-LAB, phases QWL-07A and QWL-07B).
//!
//! Boundaries kept explicit by construction:
//!
//! * nothing in this crate reads, writes or modifies model weights;
//! * an external memory read is not prompt injection, not a logit correction,
//!   not an activation edit and not parameter learning — each is a separate
//!   interface and is evaluated separately;
//! * every benchmark here runs on synthetic or surrogate data. A software
//!   result is never a physical Qwen4 result.

pub mod assoc;
pub mod boolean;
pub mod codec;

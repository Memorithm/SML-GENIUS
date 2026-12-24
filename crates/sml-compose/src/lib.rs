#![forbid(unsafe_code)]
//! Compositional structure learning for native GF(2) Boolean models.
//!
//! See `docs/research/ANF-COMPOSITION-CSL.md` for the design, the measured
//! results and the interface shared with the adaptive local-gate work.

pub mod bits;
pub mod data;
pub mod gf2;
pub mod learn;
pub mod net;
pub mod tasks;

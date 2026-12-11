//! QWL-07A — Memorithm associative memory for an external LLM.
//!
//! | Sub-phase | Module | Reused SML component |
//! |---|---|---|
//! | A2 exact memory | [`exact`] | `sml_core::memory::BoundedAssociativeMemory` |
//! | A3 Delta-KV | [`delta`] | `sml_core::delta_kv::DeltaKvMemory` |
//! | A4 SBG index | [`sbg_index`] | `sml_core::semantic::{SemanticState, SemanticBitField}` |
//! | A5 hierarchy C0-C4 | [`hierarchy`] | A2 + A4 + `sml_core::elastic_ngram_paged_sha::sha256` |
//! | A6 bench | [`bench`] | all of the above + [`reference`] controls |
//!
//! Everything here is in-memory: no user data is persisted.

pub mod bench;
pub mod delta;
pub mod exact;
pub mod hierarchy;
pub mod layer11_capture;
pub mod reference;
pub mod sbg_index;

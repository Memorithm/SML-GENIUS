//! QWL-07B — SML Boolean mechanisms next to Qwen4 hidden states.
//!
//! | Sub-phase | Module | Reused SML component |
//! |---|---|---|
//! | B2 projections | [`projection`] | `gf2::Gf2LinearMap`, `boolean_fourier::fwht_in_place`, `semantic::SemanticState` (via `assoc::sbg_index`) |
//! | B3 residual modules | [`residual`] | `anf::AnfPolynomial`, `gf2::Gf2LinearMap` |
//! | B4 selection | [`selector`] | `mor::MixtureOfRouters`, SBG routing field |
//! | B5/B6 corrections | [`correction`] | `anf`, `ternary_bitplane::TernaryLayer` |
//! | data | [`surrogate`] | none (surrogate states + capture format) |
//!
//! All evaluations use surrogate or caller-provided vectors. No production
//! model is modified.

pub mod correction;
pub mod dense_memory;
pub mod packed_retrieval;
pub mod projection;
pub mod residual;
pub mod selector;
pub mod surrogate;

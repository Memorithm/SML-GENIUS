//! Episodic reasoning: dated statements across sessions, a plan of
//! boolean operations per question, a span reader, directed syntax and an
//! inference judge. All learned parts are integer votes over boolean
//! observations and 256-bit word signatures. There is no attention, no
//! embedding matrix and no floating-point product between layers.
pub mod calendar;
mod candidate;
pub mod engine;
mod grounding;
pub mod inference;
mod inventory;
pub mod kinds;
pub mod lexicon;
pub mod memory;
mod moment;
pub mod nir_analysis;
pub mod nir_votes;
pub mod operations;
pub mod plan;
pub mod quantity;
pub mod reader;
pub mod reason;
pub mod roles;
pub mod signature;
pub mod syntax;
pub mod text;
pub mod trace;

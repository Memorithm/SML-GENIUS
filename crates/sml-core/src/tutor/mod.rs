//! SML-Tutor is the model's learning and examination component. The POSIT
//! runtime has no access to the scheduler, store writer, teacher or host.
//! The sml-tutor package exposes these same types to the existing supervisor.
pub mod agentic_learning;
pub mod anf_lesson;
// Opt-in local inference within a declared, partially learned GF(2) basis.
pub mod partial_anf_projection;
pub use crate::learning::domain;
pub mod g25;
pub use crate::learning::hash;
pub mod lesson;
pub mod mastery;
pub mod posit_nli;
pub mod teacher;

// Opt-in bounded local tool and evidence contracts.
pub mod agentic_evidence;
pub mod agentic_tools;
pub mod evidence_deliberation;

// Opt-in experimental adaptation and internal tool construction.
pub mod adaptive_review;
pub mod tool_composition;

// Independent experimental acoustic feature learner.
pub mod acoustic_head;

// Opt-in causal conversation control; not automatic speech deployment.
pub mod acoustic_turn;
pub mod acoustic_waveform;

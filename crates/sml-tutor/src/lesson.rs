//! Compatibility export. SML-Genius owns the native implementation.
pub use sml_core::tutor::lesson::*;

#[cfg(test)]
use crate::{domain::Domain, hash::Digest};
#[cfg(test)]
pub(crate) fn test_spec(domain: Domain, skill: &str, prerequisites: Vec<LessonId>) -> LessonSpec {
    LessonSpec {
        domain,
        level: "T0".into(),
        skill: skill.into(),
        prerequisites,
        source: SourceRef {
            name: "unit-test".into(),
            version: "1".into(),
            license: "PolyForm-Noncommercial-1.0.0".into(),
            authors: "test".into(),
            sha256: Digest::of(b"unit-test"),
        },
        payload: Digest::of(skill.as_bytes()),
        difficulty: 100,
        scientific_value: 100,
        expected_gain: 100,
        user_priority: 0,
    }
}

//! R7d: read-only, deterministic gap planning over the admitted curriculum.
//! No teacher, certificate minting or store publication is available here.
use crate::domain::KnowledgeState;
use crate::hash::Digest;
use crate::lesson::LessonId;
use crate::registry::LessonRegistry;
use crate::scheduler::priority;
use crate::store::KnowledgeStore;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum GapKind {
    Acquire,
    Compose,
    Revise,
    Contradiction,
    MissingPayload,
    Blocked,
    InFlight,
    Consolidate,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gap {
    pub lesson: LessonId,
    pub kind: GapKind,
    pub missing_prerequisites: Vec<LessonId>,
    pub priority: i64,
    pub dispatchable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GapPlan {
    pub version: u64,
    pub gaps: Vec<Gap>,
    pub selected: Vec<LessonId>,
}

/// Inspect the actual store, not merely the registry's claimed state.
/// A corrupt object or changing HEAD fails closed. Keys are supplied by the
/// existing backend, since different disciplines have different key schemes.
/// Selection is bounded, and respects the existing acquisition state machine.
pub fn plan(
    registry: &LessonRegistry,
    store: &KnowledgeStore,
    key: impl Fn(&LessonId) -> Digest,
    budget: usize,
) -> Result<GapPlan, String> {
    use KnowledgeState::*;
    let snapshot = store.snapshot().map_err(|e| e.to_string())?;
    store.audit().map_err(|e| e.to_string())?;
    let present = |id: &LessonId| {
        snapshot
            .entries
            .get(&key(id))
            .is_some_and(|record| record.lesson == *id)
    };
    let mut gaps = Vec::new();
    for lesson in registry.iter() {
        let id = lesson.id;
        let mut missing: Vec<_> = lesson
            .spec
            .prerequisites
            .iter()
            .copied()
            .filter(|p| {
                !present(p)
                    || !registry
                        .state(p)
                        .is_some_and(KnowledgeState::satisfies_prerequisite)
            })
            .collect();
        missing.sort();
        missing.dedup();
        let kind = match lesson.state {
            Contradictory => GapKind::Contradiction,
            Consolidated if !present(&id) => GapKind::MissingPayload,
            _ if !missing.is_empty() => GapKind::Blocked,
            Consolidated => continue,
            Certified => GapKind::Consolidate,
            NeedsRevision => GapKind::Revise,
            Acquiring | Learned | Validating => GapKind::InFlight,
            Blocked => GapKind::Blocked,
            Unknown | Identified if lesson.failed_exams() > 0 => GapKind::Revise,
            Unknown | Identified if !lesson.spec.prerequisites.is_empty() => GapKind::Compose,
            Unknown | Identified => GapKind::Acquire,
        };
        let dispatchable = missing.is_empty()
            && matches!(lesson.state, Identified | NeedsRevision)
            && matches!(kind, GapKind::Acquire | GapKind::Compose | GapKind::Revise);
        gaps.push(Gap {
            lesson: id,
            kind,
            missing_prerequisites: missing,
            priority: priority(lesson),
            dispatchable,
        });
    }
    gaps.sort_by_key(|g| (std::cmp::Reverse(g.priority), g.lesson));
    let selected = gaps
        .iter()
        .filter(|g| g.dispatchable)
        .take(budget)
        .map(|g| g.lesson)
        .collect();
    if store.snapshot().map_err(|e| e.to_string())? != snapshot {
        return Err("gap planning snapshot changed".into());
    }
    Ok(GapPlan {
        version: snapshot.version,
        gaps,
        selected,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::Domain;
    use crate::lesson::test_spec;

    #[test]
    fn bounded_selection_respects_dependencies_and_missing_payloads() {
        let root = std::env::temp_dir().join(format!("sml-tutor-r7d-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = KnowledgeStore::open(&root).unwrap();
        let mut registry = LessonRegistry::new();
        let (a, _) = registry
            .register(test_spec(Domain::Rust, "parent", vec![]))
            .unwrap();
        let (b, _) = registry
            .register(test_spec(Domain::Rust, "child", vec![a]))
            .unwrap();
        let mut spec = test_spec(Domain::Mathematics, "priority", vec![]);
        spec.user_priority = 100;
        let (c, _) = registry.register(spec).unwrap();
        let before = store.snapshot().unwrap();
        let first = plan(&registry, &store, |id| *id, 1).unwrap();
        assert_eq!(first.selected, vec![c]);
        assert_eq!(first, plan(&registry, &store, |id| *id, 1).unwrap());
        assert!(plan(&registry, &store, |id| *id, 0)
            .unwrap()
            .selected
            .is_empty());
        assert_eq!(
            first.gaps.iter().find(|g| g.lesson == b).unwrap().kind,
            GapKind::Blocked
        );
        registry
            .restore_state(&a, KnowledgeState::Consolidated)
            .unwrap();
        registry
            .restore_state(&c, KnowledgeState::Contradictory)
            .unwrap();
        let next = plan(&registry, &store, |id| *id, 10).unwrap();
        assert!(next.selected.is_empty());
        assert_eq!(
            next.gaps.iter().find(|g| g.lesson == a).unwrap().kind,
            GapKind::MissingPayload
        );
        assert_eq!(
            next.gaps.iter().find(|g| g.lesson == c).unwrap().kind,
            GapKind::Contradiction
        );
        assert_eq!(store.snapshot().unwrap(), before);
        std::fs::remove_dir_all(root).unwrap();
    }
}

//! Diagnostic only: separate exact hypothesis identity from compact geometry.
//! A mask or an encoding may suppress a distinction, never prove equivalence.

use super::SemanticBitField;

/// Comparison is meaningful only on the same goal and schema. An exact key
/// describes the relation, scope and roles, not a hash of the compact vector.
pub struct Projection<'a, K: ?Sized, const BITS: usize> {
    pub exact_key: Option<&'a K>,
    pub schema: u64,
    pub goal: u64,
    pub value: &'a SemanticBitField<BITS>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Distinction {
    IdenticalExactKey,
    Visible,
    HiddenByContext,
    RepresentationCollision,
    MissingHypothesis,
    InsufficientEvidence,
}

#[derive(Debug)]
pub struct ContrastiveEvidence<const BITS: usize> {
    pub kind: Distinction,
    pub raw_difference: Option<SemanticBitField<BITS>>,
    pub relevant_difference: Option<SemanticBitField<BITS>>,
}

/// Describe a discrimination failure, never select a true hypothesis.
/// The same supplied goal mask is used for both alternatives.
pub fn compare<K: Eq + ?Sized, const BITS: usize>(
    left: Option<Projection<'_, K, BITS>>,
    right: Option<Projection<'_, K, BITS>>,
    goal_mask: &SemanticBitField<BITS>,
) -> ContrastiveEvidence<BITS> {
    let empty = |kind| ContrastiveEvidence {
        kind,
        raw_difference: None,
        relevant_difference: None,
    };
    let (Some(left), Some(right)) = (left, right) else {
        return empty(Distinction::MissingHypothesis);
    };
    if left.schema != right.schema || left.goal != right.goal {
        return empty(Distinction::InsufficientEvidence);
    }
    let (Some(a), Some(b)) = (left.exact_key, right.exact_key) else {
        return empty(Distinction::InsufficientEvidence);
    };
    let mut raw = left.value.clone();
    raw.xor_assign(right.value);
    let mut relevant = raw.clone();
    relevant.and_assign(goal_mask);
    let kind = if a == b {
        Distinction::IdenticalExactKey
    } else if raw.count_ones() == 0 {
        Distinction::RepresentationCollision
    } else if relevant.count_ones() == 0 {
        Distinction::HiddenByContext
    } else {
        Distinction::Visible
    };
    ContrastiveEvidence {
        kind,
        raw_difference: Some(raw),
        relevant_difference: Some(relevant),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distinguishes_representation_context_inventory_and_unknown() {
        let f = |indices: &[usize]| SemanticBitField::<8>::from_set_indices(indices).unwrap();
        let a = f(&[0]);
        let b = f(&[1]);
        let all = f(&[0, 1]);
        let mask = f(&[2]);
        let p = |key: Option<&'static str>, value, schema, goal| Projection {
            exact_key: key,
            value,
            schema,
            goal,
        };
        use Distinction::*;
        assert_eq!(
            compare(
                Some(p(Some("a"), &a, 1, 2)),
                Some(p(Some("b"), &b, 1, 2)),
                &all
            )
            .kind,
            Visible
        );
        assert_eq!(
            compare(
                Some(p(Some("a"), &a, 1, 2)),
                Some(p(Some("b"), &b, 1, 2)),
                &mask
            )
            .kind,
            HiddenByContext
        );
        assert_eq!(
            compare(
                Some(p(Some("a"), &a, 1, 2)),
                Some(p(Some("b"), &a, 1, 2)),
                &all
            )
            .kind,
            RepresentationCollision
        );
        assert_eq!(
            compare(Some(p(Some("a"), &a, 1, 2)), None, &all).kind,
            MissingHypothesis
        );
        assert_eq!(
            compare(Some(p(Some("a"), &a, 1, 2)), Some(p(None, &a, 1, 2)), &all).kind,
            InsufficientEvidence
        );
        assert_eq!(
            compare(
                Some(p(Some("a"), &a, 1, 2)),
                Some(p(Some("a"), &a, 2, 2)),
                &all
            )
            .kind,
            InsufficientEvidence
        );
        assert_eq!(
            compare(
                Some(p(Some("a"), &a, 1, 2)),
                Some(p(Some("a"), &a, 1, 3)),
                &all
            )
            .kind,
            InsufficientEvidence
        );
        assert_eq!(
            compare(
                Some(p(Some("a"), &a, 1, 2)),
                Some(p(Some("a"), &a, 1, 2)),
                &all
            )
            .kind,
            IdenticalExactKey
        );
    }
}

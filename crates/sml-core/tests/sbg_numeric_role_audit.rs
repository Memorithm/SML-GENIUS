//! Diagnostic only: fixed-width SBG role information loss on a controlled
//! synthetic panel. Not a language benchmark or a replacement for Witness.
use sml_core::semantic::{compose_relation, SemanticBitField, SemanticPolarity, SemanticRoleSet};
use std::collections::BTreeSet;

#[test]
fn same_payload_budget_preserves_sparse_ordered_roles_without_majority_loss() {
    type Field = SemanticBitField<128>;
    let role = |indices: &[usize]| Field::from_set_indices(indices).unwrap();
    let roles = SemanticRoleSet::new(
        role(&[1, 7, 19, 67]),
        role(&[2, 11, 41, 83]),
        role(&[3, 13, 53, 101]),
        role(&[5, 17, 61, 109]),
    )
    .unwrap();
    let entities: Vec<_> = (0..16).map(|i| role(&[i])).collect();
    let actions: Vec<_> = (0..8).map(|i| role(&[32 + i])).collect();
    let mut baseline = BTreeSet::new();
    let mut ordered = BTreeSet::new();
    let mut reverse_collisions = 0;
    let mut n = 0;
    for (s, subject) in entities.iter().enumerate() {
        for (a, action) in actions.iter().enumerate() {
            for (o, object) in entities.iter().enumerate() {
                if s == o {
                    continue;
                }
                let x =
                    compose_relation(&roles, subject, action, object, SemanticPolarity::Affirmed)
                        .unwrap();
                let reverse =
                    compose_relation(&roles, object, action, subject, SemanticPolarity::Affirmed)
                        .unwrap();
                reverse_collisions += usize::from(x == reverse);
                let mut key = x.content.words().to_vec();
                key.extend(x.relational.words());
                // Both arms have a 256-bit payload plus the same polarity bit.
                baseline.insert(key);
                // Three slots of 85 bits, one reserved. Same original concept
                // fields (already supported below bit 85), no extra identities.
                // Unknown / overflow are outside this diagnostic's domain.
                let mut packed = SemanticBitField::<256>::zeroed().unwrap();
                for (offset, field) in [(0, subject), (85, action), (170, object)] {
                    for i in 0..85 {
                        if field.get(i).unwrap() {
                            packed.set(offset + i, true).unwrap();
                        }
                    }
                    assert!((85..128).all(|i| !field.get(i).unwrap()));
                }
                assert!(
                    packed.get(s).unwrap()
                        && packed.get(85 + 32 + a).unwrap()
                        && packed.get(170 + o).unwrap()
                );
                ordered.insert(packed.words().to_vec());
                n += 1;
            }
        }
    }
    eprintln!("synthetic directed relations={n} baseline_unique={} ordered_unique={} directed_reverse_collisions={reverse_collisions} payload_bits_per_arm=257", baseline.len(), ordered.len());
    assert_eq!(ordered.len(), n);
    assert!(baseline.len() < n);
    assert!(reverse_collisions > 0);
}

#[test]
fn disjoint_keys_do_not_guarantee_role_reversal_distinction() {
    type F = SemanticBitField<5>;
    let f = |indices: &[usize]| F::from_set_indices(indices).unwrap();
    let roles = SemanticRoleSet::new(f(&[0]), f(&[2]), f(&[1]), f(&[3])).unwrap();
    let action = f(&[1, 2, 3]);
    let x = compose_relation(
        &roles,
        &f(&[0]),
        &action,
        &f(&[3]),
        SemanticPolarity::Affirmed,
    )
    .unwrap();
    let y = compose_relation(
        &roles,
        &f(&[3]),
        &action,
        &f(&[0]),
        SemanticPolarity::Affirmed,
    )
    .unwrap();
    assert_eq!(x, y);
    assert_eq!(x.content, f(&[3]));
    assert_eq!(x.relational, f(&[0, 1]));
}

#[test]
fn associative_merge_is_not_evidence_reunion() {
    use sml_core::semantic::structural_learning::{
        SemanticHypothesisPool, SemanticStructuralMutation,
    };
    use sml_core::semantic::SemanticState;
    type F = SemanticBitField<8>;
    let f = |indices: &[usize]| F::from_set_indices(indices).unwrap();
    let mut parent = SemanticState::zeroed().unwrap();
    parent.meaning_mask = f(&[0, 1, 2, 3]);
    parent.ambiguity = f(&[0, 2]);
    let pool = SemanticHypothesisPool::new(vec![parent]).unwrap();
    let split = SemanticStructuralMutation::Split {
        hypothesis: 0,
        left_mask: f(&[0, 1]),
        right_mask: f(&[2, 3]),
    }
    .preview(&pool)
    .unwrap();
    let mut anchor = SemanticState::zeroed().unwrap();
    anchor.meaning_mask = f(&[4, 5, 6, 7]);
    anchor.ambiguity = f(&[4, 6]);
    let merged = SemanticStructuralMutation::Merge {
        left: 0,
        right: 1,
        anchor,
    }
    .preview(&split)
    .unwrap();
    assert_eq!(merged.hypotheses()[0].meaning_mask.count_ones(), 0);
    assert_eq!(merged.hypotheses()[0].ambiguity.count_ones(), 0);
}

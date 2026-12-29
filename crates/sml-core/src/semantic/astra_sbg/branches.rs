//! Reversible research previews rooted in a live R1 target. No writer access.
//! Discard the pair for rollback. Only the original receipt can join siblings.
use super::integrity::{Registry, Target};
use crate::semantic::{
    SemanticBitField as Bits, SemanticHypothesisPool as Pool, SemanticState as State,
    SemanticStructuralMutation as Mutation,
};
use std::{collections::BTreeSet, sync::Arc};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Evidence<const N: usize> {
    pub state: State<N>,
    pub sources: BTreeSet<u64>,
    pub open: BTreeSet<u64>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Value,
    Mask,
    Ambiguity,
    Routing,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Conflict {
    OutsideContext,
    Stale,
    InvalidSplit,
    DifferentSplit,
    SameSide,
    Diverged(Vec<Field>),
}

#[derive(Debug)]
struct Receipt<const N: usize> {
    origin: Target,
    position: usize,
    revision: u64,
    parent: Evidence<N>,
}
#[derive(Debug, Clone)]
pub struct Branch<const N: usize> {
    receipt: Arc<Receipt<N>>,
    right: bool,
    context: Bits<N>,
    // Edits use the full parent frame. The projection is never the merge base.
    working: Evidence<N>,
}

impl<const N: usize> Branch<N> {
    pub fn split(
        registry: &Registry<N>,
        origin: &Target,
        position: usize,
        masks: [Bits<N>; 2],
        sources: BTreeSet<u64>,
        open: BTreeSet<u64>,
    ) -> Result<[Self; 2], Conflict> {
        if registry.targets().get(position) != Some(origin) {
            return Err(Conflict::Stale);
        }
        let [left_mask, right_mask] = masks;
        let split = Mutation::Split {
            hypothesis: position,
            left_mask,
            right_mask,
        }
        .preview(registry.pool())
        .map_err(|_| Conflict::InvalidSplit)?;
        let parent = Evidence {
            state: registry.pool().hypotheses()[position].clone(),
            sources,
            open,
        };
        let receipt = Arc::new(Receipt {
            origin: origin.clone(),
            position,
            revision: registry.revision(),
            parent,
        });
        Ok(std::array::from_fn(|i| Self {
            receipt: receipt.clone(),
            right: i == 1,
            context: split.hypotheses()[position + i].meaning_mask.clone(),
            working: receipt.parent.clone(),
        }))
    }
    pub fn view(&self) -> State<N> {
        let mut s = self.working.state.clone();
        s.meaning_mask.and_assign(&self.context);
        s.ambiguity.and_assign(&s.meaning_mask);
        s
    }
    pub fn full(&self) -> &Evidence<N> {
        &self.working
    }
    /// Pure branch edit. Neither a source nor an obligation can disappear.
    pub fn simulate(
        &self,
        state: State<N>,
        source: Option<u64>,
        obligation: Option<u64>,
    ) -> Result<Self, Conflict> {
        let outside = |before: &Bits<N>, after: &Bits<N>| {
            let mut delta = before.clone();
            delta.xor_assign(after);
            let mut allowed = delta.clone();
            allowed.and_assign(&self.context);
            delta != allowed
        };
        let old = &self.working.state;
        if outside(&old.meaning_mask, &state.meaning_mask)
            || outside(&old.ambiguity, &state.ambiguity)
        {
            return Err(Conflict::OutsideContext);
        }
        let mut branch = self.clone();
        branch.working.state = state;
        branch.working.sources.extend(source);
        branch.working.open.extend(obligation);
        Ok(branch)
    }
}

/// Destructive majority association. Deliberately has no source or vote API.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeSimilarity<const N: usize>(pub State<N>);
impl<const N: usize> MergeSimilarity<N> {
    pub fn preview(a: &Branch<N>, b: &Branch<N>, anchor: State<N>) -> Result<Self, Conflict> {
        let pool = Pool::new(vec![a.view(), b.view()]).map_err(|_| Conflict::InvalidSplit)?;
        let fused = Mutation::Merge {
            left: 0,
            right: 1,
            anchor,
        }
        .preview(&pool)
        .map_err(|_| Conflict::InvalidSplit)?;
        Ok(Self(fused.hypotheses()[0].clone()))
    }
}

pub struct ReuniteEvidence;
impl ReuniteEvidence {
    /// Conservative three-way comparison by field. Two unequal edits to a
    /// field need an independent adjudication, even for disjoint bit changes.
    pub fn preview<const N: usize>(
        registry: &Registry<N>,
        a: &Branch<N>,
        b: &Branch<N>,
    ) -> Result<Evidence<N>, Conflict> {
        if !Arc::ptr_eq(&a.receipt, &b.receipt) {
            return Err(Conflict::DifferentSplit);
        }
        if a.right == b.right {
            return Err(Conflict::SameSide);
        }
        let r = &a.receipt;
        if r.revision != registry.revision()
            || registry.targets().get(r.position) != Some(&r.origin)
        {
            return Err(Conflict::Stale);
        }
        let (old, x, y) = (&r.parent.state, &a.working.state, &b.working.state);
        let mut conflicts = vec![];
        let mut reconcile = |field, base: &Bits<N>, l: &Bits<N>, r: &Bits<N>| {
            if l == base {
                return r.clone();
            }
            if r != base && r != l {
                conflicts.push(field);
            }
            l.clone()
        };
        let state = State {
            value: reconcile(Field::Value, &old.value, &x.value, &y.value),
            meaning_mask: reconcile(
                Field::Mask,
                &old.meaning_mask,
                &x.meaning_mask,
                &y.meaning_mask,
            ),
            ambiguity: reconcile(Field::Ambiguity, &old.ambiguity, &x.ambiguity, &y.ambiguity),
            routing: reconcile(Field::Routing, &old.routing, &x.routing, &y.routing),
        };
        if !conflicts.is_empty() {
            return Err(Conflict::Diverged(conflicts));
        }
        Ok(Evidence {
            state,
            sources: &a.working.sources | &b.working.sources,
            open: &a.working.open | &b.working.open,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn bits(v: &[usize]) -> Bits<8> {
        Bits::from_set_indices(v).unwrap()
    }
    fn fixture() -> Registry<8> {
        let s = State {
            value: bits(&[1]),
            meaning_mask: bits(&[0, 1]),
            ambiguity: bits(&[0, 1, 7]),
            routing: bits(&[6]),
        };
        Registry::new(1, Pool::new(vec![s]).unwrap()).unwrap()
    }
    fn pair(r: &Registry<8>) -> [Branch<8>; 2] {
        Branch::split(
            r,
            &r.targets()[0],
            0,
            [bits(&[0]), bits(&[1])],
            [41].into(),
            [9].into(),
        )
        .unwrap()
    }
    #[test]
    fn unchanged_recovers_even_invisible_ambiguity_and_exactly_one_source() {
        let r = fixture();
        let [l, h] = pair(&r);
        assert_eq!(l.view().ambiguity, bits(&[0]));
        assert_eq!(h.view().ambiguity, bits(&[1]));
        let result = ReuniteEvidence::preview(&r, &h, &l).unwrap();
        assert_eq!(result, *l.full());
        assert_eq!(result.state, r.pool().hypotheses()[0]);
        assert_eq!(result.sources, BTreeSet::from([41]));
        assert_eq!(result.open, BTreeSet::from([9]));
        let lossy = MergeSimilarity::preview(&l, &h, result.state.clone()).unwrap();
        assert_ne!(lossy.0.ambiguity, result.state.ambiguity);
    }
    #[test]
    fn independent_edits_and_concordant_edits_union_provenance() {
        let r = fixture();
        let [l, h] = pair(&r);
        let mut x = l.full().state.clone();
        x.routing = bits(&[3]);
        let mut y = h.full().state.clone();
        y.value = bits(&[2]);
        let a = l.simulate(x.clone(), Some(41), Some(10)).unwrap();
        let b = h.simulate(y.clone(), Some(42), Some(11)).unwrap();
        let result = ReuniteEvidence::preview(&r, &a, &b).unwrap();
        assert_eq!(result.state.value, y.value);
        assert_eq!(result.state.routing, x.routing);
        assert_eq!(result.sources, BTreeSet::from([41, 42]));
        assert_eq!(result.open, BTreeSet::from([9, 10, 11]));
        assert_eq!(
            ReuniteEvidence::preview(&r, &a, &h.simulate(x.clone(), None, None).unwrap())
                .unwrap()
                .state,
            x
        );
        assert_eq!(l.full().state, r.pool().hypotheses()[0]);
    }
    #[test]
    fn conflicts_collect_all_fields_and_rollback_by_discard() {
        let r = fixture();
        let [l, h] = pair(&r);
        let change = |b: &Branch<8>, i| {
            let mut s = b.full().state.clone();
            s.value = bits(&[i]);
            s.routing = bits(&[i]);
            b.simulate(s, None, None).unwrap()
        };
        assert_eq!(
            ReuniteEvidence::preview(&r, &change(&l, 3), &change(&h, 4)),
            Err(Conflict::Diverged(vec![Field::Value, Field::Routing]))
        );
        assert_eq!(ReuniteEvidence::preview(&r, &l, &h).unwrap(), *l.full());
        assert_eq!(r.revision(), 0);
    }
    #[test]
    fn identical_payloads_do_not_prove_kinship_or_survive_restore() {
        let mut r = fixture();
        let [l, h] = pair(&r);
        assert_eq!(
            ReuniteEvidence::preview(&r, &l, &l.clone()),
            Err(Conflict::SameSide)
        );
        assert_eq!(
            ReuniteEvidence::preview(&r, &l, &pair(&r)[1]),
            Err(Conflict::DifferentSplit)
        );
        r.restore(&r.image().unwrap()).unwrap();
        assert_eq!(ReuniteEvidence::preview(&r, &l, &h), Err(Conflict::Stale));
    }

    #[test]
    fn masked_view_cannot_erase_hidden_bits() {
        let r = fixture();
        let [l, h] = pair(&r);
        assert!(matches!(
            l.simulate(l.view(), None, None),
            Err(Conflict::OutsideContext)
        ));
        let mut x = l.full().state.clone();
        x.ambiguity = bits(&[0, 1]);
        assert!(matches!(
            l.simulate(x, None, None),
            Err(Conflict::OutsideContext)
        ));
        let mut y = l.full().state.clone();
        y.ambiguity = bits(&[1, 7]);
        let edited = l.simulate(y, None, None).unwrap();
        assert_eq!(
            ReuniteEvidence::preview(&r, &edited, &h)
                .unwrap()
                .state
                .ambiguity,
            bits(&[1, 7])
        );
    }
}

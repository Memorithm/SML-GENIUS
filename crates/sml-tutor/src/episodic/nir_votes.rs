//! Candidate NIR-03 bridge for the real episodic judge's three integer votes.
//! The caller owns an authenticated model/tenant/memory generation. This is
//! not an ANF program and stores no text, source, answer or episodic evidence.
use super::inference::{Judge, BITS, CLASSES};
use sml_core::tutor::hash::{Canonical, Digest};
use sml_runtime::native_exec::{
    derived::{CacheError, DerivedCache, DerivedId, Rebuild, Recipe, Scope},
    Binding, Fault, OperatorId, Output, OutputSize,
};

const NAME: &str = "a26-episodic-vote-reduction-v1";
const SCORE_BYTES: usize = CLASSES * 4;

#[derive(Debug, PartialEq, Eq)]
pub enum VoteError {
    Identity,
    Features,
    Cache(CacheError),
    Output,
}

impl std::fmt::Display for VoteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "NIR episodic votes refused: {self:?}")
    }
}

impl std::error::Error for VoteError {}

impl From<CacheError> for VoteError {
    fn from(value: CacheError) -> Self {
        Self::Cache(value)
    }
}

/// A verified immutable judge, tied to the exact two input images. Construct
/// once, after both model image pins have been checked by the reader.
pub struct VoteReducer<'a> {
    judge: &'a Judge,
    model: Digest,
    tenant: Digest,
    revision: Digest,
}

impl<'a> VoteReducer<'a> {
    pub fn new(
        judge: &'a Judge,
        a26_pin: Digest,
        episodic_pin: Digest,
        judge_pin: Digest,
        tenant: Digest,
    ) -> Result<Self, VoteError> {
        if [a26_pin, episodic_pin, judge_pin, tenant].contains(&Digest::ZERO)
            || judge_pin != Digest::of(&judge.encode())
        {
            return Err(VoteError::Identity);
        }
        let mut model = Canonical::new("SML_A26_NIR_MODEL_V1");
        model
            .digest(&a26_pin)
            .digest(&episodic_pin)
            .digest(&judge_pin);
        let mut revision = Canonical::new(NAME);
        revision.digest(&judge_pin);
        Ok(Self {
            judge,
            model: model.finish(),
            tenant,
            revision: revision.finish(),
        })
    }

    /// The caller must compute the digest of the *current* authoritative
    /// memory snapshot and explicitly activate its generation. No request
    /// can activate an older generation from inside the reduction.
    pub fn scope(&self, memory: Digest) -> Result<Scope, VoteError> {
        if memory == Digest::ZERO {
            return Err(VoteError::Identity);
        }
        Ok(Scope {
            tenant: self.tenant,
            binding: Binding {
                model: self.model,
                memory,
            },
        })
    }

    pub fn reduce(
        &self,
        cache: &mut DerivedCache,
        scope: Scope,
        features: &[u32],
    ) -> Result<[i32; CLASSES], VoteError> {
        if scope.tenant != self.tenant
            || scope.binding.model != self.model
            || scope.binding.memory == Digest::ZERO
        {
            return Err(VoteError::Identity);
        }
        if features.is_empty()
            || features.last().is_some_and(|&f| f >= 1u32 << BITS)
            || features.windows(2).any(|w| w[0] >= w[1])
        {
            return Err(VoteError::Features);
        }
        let mut input = Canonical::new("SML_A26_NIR_VOTE_FEATURES_V1");
        input.u64(features.len() as u64);
        for &f in features {
            input.u64(u64::from(f));
        }
        let recipe = Recipe {
            scope,
            operator: OperatorId {
                name: NAME,
                revision: self.revision,
            },
            input: input.finish(),
            deps: vec![],
            output: OutputSize::Exact(SCORE_BYTES as u64),
            scratch_bytes: 0,
        };
        let id = recipe.id();
        cache.declare(&[recipe])?;
        let source = VoteSource {
            judge: self.judge,
            id,
            features,
        };
        let bytes = cache.fetch(&scope, id, &source)?;
        let bytes: &[u8; SCORE_BYTES] =
            bytes.as_slice().try_into().map_err(|_| VoteError::Output)?;
        Ok(std::array::from_fn(|i| {
            i32::from_le_bytes(
                bytes[i * 4..i * 4 + 4]
                    .try_into()
                    .expect("fixed score word"),
            )
        }))
    }
}

struct VoteSource<'a> {
    judge: &'a Judge,
    id: DerivedId,
    features: &'a [u32],
}

impl Rebuild for VoteSource<'_> {
    fn rebuild(&self, id: DerivedId, inputs: &[Output]) -> Result<(Vec<u8>, u64), Fault> {
        if id != self.id || !inputs.is_empty() {
            return Err(Fault::Operator("vote dependency identity".into()));
        }
        let votes = self
            .judge
            .votes_for_features(self.features)
            .ok_or_else(|| Fault::Operator("invalid vote features".into()))?;
        let bytes = votes.iter().flat_map(|v| v.to_le_bytes()).collect();
        Ok((bytes, (self.features.len() * CLASSES) as u64))
    }
}

#[cfg(test)]
mod adapter_test {
    use crate::episodic::{
        inference::{Judge, Pair, Verdict, BITS, CLASSES},
        kinds::Kinds,
        nir_votes::{VoteError, VoteReducer},
        signature::Signatures,
        syntax::{Forms, Syntax, Votes, ARC_BITS, ARC_ROW, TAG_BITS, TAG_ROW},
    };
    use sml_core::tutor::hash::Digest;
    use sml_runtime::native_exec::derived::{CacheError, DerivedCache, Limits, Policy};
    use std::cell::Cell;

    fn syntax() -> Syntax {
        let v = Votes {
            tag: vec![0; TAG_ROW << TAG_BITS],
            arc: vec![0; ARC_ROW << ARC_BITS],
        };
        Syntax::new([v.clone(), v], [Forms::default(), Forms::default()]).unwrap()
    }
    fn judge() -> Judge {
        Judge::new(
            (0..CLASSES << BITS)
                .map(|i| ((i * 13 + 19) % 29) as i8 - 14)
                .collect(),
        )
        .unwrap()
    }
    fn cache() -> DerivedCache {
        DerivedCache::new(
            Limits {
                host_bytes: 64,
                storage_bytes: 0,
                max_entries: 8,
                read_work_per_kib: 0,
            },
            Policy::Recency,
        )
    }
    fn inputs(pair: &Pair, senses: &Signatures) -> Vec<u32> {
        let mut f = vec![];
        pair.features(senses, &mut f);
        f
    }

    #[test]
    fn actual_judge_vote_branch_exact_and_scope_isolation() {
        let (judge, syntax, senses, kinds) =
            (judge(), syntax(), Signatures::default(), Kinds::default());
        let pair = Pair::new(
            "The technician checks a pump.",
            "The mechanic repairs a motor.",
            &syntax,
            &senses,
            &kinds,
        );
        let variant = Pair::new(
            "The technician checks a pump.",
            "The operator inspects an electrical relay.",
            &syntax,
            &senses,
            &kinds,
        );
        let (first, second) = (inputs(&pair, &senses), inputs(&variant, &senses));
        assert_ne!(first, second);
        assert!(!first.is_empty());
        assert_eq!(
            judge.votes_for_features(&first),
            Some(judge.votes(&pair, &senses))
        );
        let a26 = Digest::of(b"synthetic A26 reference");
        let sme = Digest::of(b"synthetic episodic reference");
        let pin = Digest::of(&judge.encode());
        let tenant = Digest::of(b"isolated test tenant");
        assert!(VoteReducer::new(&judge, a26, sme, Digest::of(b"wrong judge"), tenant).is_err());
        let reducer = VoteReducer::new(&judge, a26, sme, pin, tenant).unwrap();
        let scope = reducer
            .scope(Digest::of(b"unchanged authoritative memory"))
            .unwrap();
        let mut cache = cache();
        assert_eq!(
            reducer.reduce(&mut cache, scope, &first),
            Err(VoteError::Cache(CacheError::StaleScope))
        );
        cache.activate(scope);
        let n = Cell::new(0);
        let actual = judge
            .judge_with_votes(&pair, &senses, |features| {
                n.set(n.get() + 1);
                let votes = reducer.reduce(&mut cache, scope, features)?;
                assert_eq!(votes, judge.votes(&pair, &senses));
                Ok::<_, VoteError>(votes)
            })
            .unwrap();
        assert_eq!(n.get(), 1);
        assert_eq!(actual, judge.judge(&pair, &senses));
        assert_eq!(cache.counters().rebuilt, 1);
        assert_eq!(
            cache.counters().rebuilt_work,
            (CLASSES * first.len()) as u64
        );
        assert_eq!(cache.held_bytes(), 12);
        let actual = judge
            .judge_with_votes(&pair, &senses, |features| {
                reducer.reduce(&mut cache, scope, features)
            })
            .unwrap();
        assert_eq!(actual, judge.judge(&pair, &senses));
        assert_eq!(cache.counters().rebuilt, 1);
        assert_eq!(cache.counters().hits, 1);
        let v2 = judge
            .judge_with_votes(&variant, &senses, |features| {
                reducer.reduce(&mut cache, scope, features)
            })
            .unwrap();
        assert_eq!(v2, judge.judge(&variant, &senses));
        assert_eq!(cache.counters().rebuilt, 2);
        // Features, not premise text, enter the derived state (at most one
        // 12-byte payload per unique score vector, with dedup possible).
        assert!(cache.held_bytes() <= 24);
        let before = cache.counters();
        assert_eq!(
            reducer.reduce(&mut cache, scope, &[]),
            Err(VoteError::Features)
        );
        assert_eq!(
            reducer.reduce(&mut cache, scope, &[1, 1]),
            Err(VoteError::Features)
        );
        assert_eq!(
            reducer.reduce(&mut cache, scope, &[1 << BITS]),
            Err(VoteError::Features)
        );
        assert_eq!(cache.counters(), before);
        let mut wrong_tenant = scope;
        wrong_tenant.tenant = Digest::of(b"another tenant");
        assert_eq!(
            reducer.reduce(&mut cache, wrong_tenant, &first),
            Err(VoteError::Identity)
        );
        let other_model =
            VoteReducer::new(&judge, Digest::of(b"other A26 image"), sme, pin, tenant).unwrap();
        let other_scope = other_model.scope(scope.binding.memory).unwrap();
        assert_eq!(
            reducer.reduce(&mut cache, other_scope, &first),
            Err(VoteError::Identity)
        );
        let next = reducer
            .scope(Digest::of(b"memory after observation"))
            .unwrap();
        cache.activate(next);
        assert_eq!(
            reducer.reduce(&mut cache, scope, &first),
            Err(VoteError::Cache(CacheError::StaleScope))
        );
        assert_eq!(
            reducer.reduce(&mut cache, next, &first).unwrap(),
            judge.votes(&pair, &senses)
        );
        assert_eq!(cache.counters().rebuilt, 3);
        assert_eq!(
            judge.judge_with_votes(&pair, &senses, |_| Err::<[i32; CLASSES], _>(
                VoteError::Features
            )),
            Err(VoteError::Features)
        );
        // Explicit resource failure must not compute by an uncached fallback.
        let mut tiny = DerivedCache::new(
            Limits {
                host_bytes: 11,
                storage_bytes: 0,
                max_entries: 1,
                read_work_per_kib: 0,
            },
            Policy::Recency,
        );
        tiny.activate(next);
        assert!(matches!(
            reducer.reduce(&mut tiny, next, &first),
            Err(VoteError::Cache(CacheError::NoRoom { .. }))
        ));
        assert_eq!(tiny.counters().rebuilt, 0);
    }

    #[test]
    fn actual_surface_rule_does_not_invoke_reduction() {
        let (judge, syntax, senses, kinds) =
            (judge(), syntax(), Signatures::default(), Kinds::default());
        let q = Pair::new(
            "If the pump works, the light glows.",
            "The light glows.",
            &syntax,
            &senses,
            &kinds,
        );
        assert_eq!(q.surface(), Some(Verdict::Open));
        let got = judge
            .judge_with_votes(&q, &senses, |_| panic!("rule must not invoke votes"))
            .unwrap_or_else(|_: VoteError| panic!("rule failed"));
        assert_eq!(got, Verdict::Open);
        assert_eq!(got, judge.judge(&q, &senses));
    }
}

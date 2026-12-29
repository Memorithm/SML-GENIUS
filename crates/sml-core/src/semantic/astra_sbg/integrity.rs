//! Single-writer overlay for B16. Only values travel through the native store.
//! Handles, trials and tickets are deliberately not deserializable. Restoring
//! values always mints a fresh namespace, including repeated loads of old bytes.
use crate::{
    boolean_hierarchical::{BooleanCommitDecision, BooleanCommitPolicy},
    boolean_integral::{BooleanIntegralPolicy, BOOLEAN_INTEGRAL_SCALE_PPM as SCALE},
    semantic::{
        build_semantic_store, commit_structural_candidate, SemanticHypothesisPool as Pool,
        SemanticStoreError, SemanticStoreView, SemanticStructuralCandidate as Candidate,
        SemanticStructuralError, SemanticStructuralEvidenceLedger as Ledger,
        SemanticStructuralLearningReport as Report, SemanticStructuralMutation as Mutation,
        SemanticStructuralObservation as Observation, SemanticStructuralProposal as Proposal,
    },
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

// A live handle keeps the allocation alive. Address reuse cannot validate
// a surviving handle. No hash, clock or caller-chosen registry identifier.
#[derive(Debug, Clone)]
struct Generation(Arc<()>);
impl PartialEq for Generation {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for Generation {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    generation: Generation,
    serial: u64,
    revision: u64,
}

impl Target {
    pub fn same_identity(&self, other: &Self) -> bool {
        self.generation == other.generation && self.serial == other.serial
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reject {
    Schema,
    Generation,
    StaleRegistry,
    StaleTarget,
    Unknown,
    Duplicate,
    Unqualified,
    DifferentMutation,
    DifferentEvidence,
    RepeatedSource,
    Overflow,
    Image,
    Gate(BooleanCommitDecision),
    Native(SemanticStructuralError<()>),
    Store(SemanticStoreError),
}

/// Synthetic exact-state probe. Source keys must come from the upstream
/// annotation authority. Distinct keys alone cannot attest independence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Probe<const N: usize> {
    pub source: u64,
    pub expected: Pool<N>,
}
impl<const N: usize> Probe<N> {
    fn loss(&self, actual: &Pool<N>) -> u32 {
        u32::from(actual != &self.expected) * SCALE
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Trial<const N: usize> {
    mutation: Mutation<N>,
    targets: Vec<Target>,
    control: Probe<N>,
    train: BTreeMap<u64, Probe<N>>,
    ledger: Ledger<N>,
}

/// Route late observations only to the same registered experiment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Registration {
    generation: Generation,
    revision: u64,
    id: u64,
}

/// Opaque capability. The exact immutable trial is retained even if a new
/// observation leaves the rounded confidence unchanged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prepared<const N: usize> {
    schema: u32,
    generation: Generation,
    revision: u64,
    trial: Arc<Trial<N>>,
    candidate: Candidate<N>,
}

/// Not Clone. There is only one writer per generation.
#[derive(Debug, PartialEq, Eq)]
pub struct Registry<const N: usize> {
    schema: u32,
    generation: Generation,
    revision: u64,
    next: u64,
    pool: Pool<N>,
    targets: Vec<Target>,
    issued: BTreeSet<u64>,
    trials: BTreeMap<u64, Arc<Trial<N>>>,
}

fn inc(n: u64) -> Result<u64, Reject> {
    n.checked_add(1).ok_or(Reject::Overflow)
}

impl<const N: usize> Registry<N> {
    pub fn new(schema: u32, pool: Pool<N>) -> Result<Self, Reject> {
        if schema == 0 {
            return Err(Reject::Schema);
        }
        let generation = Generation(Arc::new(()));
        let next = u64::try_from(pool.len()).map_err(|_| Reject::Overflow)?;
        let targets = (0..next)
            .map(|serial| Target {
                generation: generation.clone(),
                serial,
                revision: 0,
            })
            .collect();
        Ok(Self {
            schema,
            generation,
            revision: 0,
            next,
            pool,
            targets,
            issued: BTreeSet::new(),
            trials: BTreeMap::new(),
        })
    }

    pub fn pool(&self) -> &Pool<N> {
        &self.pool
    }
    pub fn targets(&self) -> &[Target] {
        &self.targets
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }

    fn check(&self, mutation: &Mutation<N>, expected: &[Target]) -> Result<(), Reject> {
        let valid = match *mutation {
            Mutation::Bind { hypothesis, .. } | Mutation::Split { hypothesis, .. } => {
                matches!(expected, [a] if self.targets.get(hypothesis) == Some(a))
            }
            Mutation::Merge { left, right, .. } => {
                matches!(expected, [a, b] if self.targets.get(left) == Some(a) && self.targets.get(right) == Some(b))
            }
        };
        valid.then_some(()).ok_or(Reject::StaleTarget)
    }

    /// Register the actual ordered handles, not just the indices in the B16 operation.
    pub fn register(
        &mut self,
        id: u64,
        mutation: Mutation<N>,
        targets: &[Target],
        control: Probe<N>,
    ) -> Result<Registration, Reject> {
        if self.issued.contains(&id) {
            return Err(Reject::Duplicate);
        }
        self.check(&mutation, targets)?;
        mutation.preview(&self.pool).map_err(Reject::Native)?;
        let ledger = Ledger::new(
            vec![Proposal {
                proposal_id: id,
                mutation: mutation.clone(),
            }],
            BooleanIntegralPolicy::default(),
        )
        .map_err(Reject::Native)?;
        self.trials.insert(
            id,
            Arc::new(Trial {
                mutation,
                targets: targets.to_vec(),
                control,
                train: BTreeMap::new(),
                ledger,
            }),
        );
        self.issued.insert(id);
        Ok(Registration {
            generation: self.generation.clone(),
            revision: self.revision,
            id,
        })
    }

    /// One intervention, one proposal. No grouped or caller-scored credit.
    pub fn observe(&mut self, token: &Registration, probe: Probe<N>) -> Result<(), Reject> {
        if token.generation != self.generation {
            return Err(Reject::Generation);
        }
        if token.revision != self.revision {
            return Err(Reject::StaleRegistry);
        }
        let id = token.id;
        let trial = self.trials.get_mut(&id).ok_or(Reject::Unknown)?;
        if probe.source == trial.control.source || trial.train.contains_key(&probe.source) {
            return Err(Reject::RepeatedSource);
        }
        let preview = trial.mutation.preview(&self.pool).map_err(Reject::Native)?;
        let mut ledger = trial.ledger.clone();
        ledger
            .observe(&Observation {
                proposal_ids: vec![id],
                baseline_loss_ppm: probe.loss(&self.pool),
                perturbed_loss_ppm: probe.loss(&preview),
            })
            .map_err(Reject::Native)?;
        let trial = Arc::make_mut(trial);
        trial.ledger = ledger;
        trial.train.insert(probe.source, probe);
        Ok(())
    }

    pub fn prepare(&self, id: u64) -> Result<Prepared<N>, Reject> {
        let trial = self.trials.get(&id).ok_or(Reject::Unknown)?;
        self.check(&trial.mutation, &trial.targets)?;
        let candidate = trial
            .ledger
            .recommended_candidates(1)
            .map_err(Reject::Native)?
            .pop()
            .filter(|c| c.proposal_id == id && c.confidence_ppm > 0 && c.observations > 0)
            .ok_or(Reject::Unqualified)?;
        if candidate.mutation != trial.mutation {
            return Err(Reject::DifferentMutation);
        }
        Ok(Prepared {
            schema: self.schema,
            generation: self.generation.clone(),
            revision: self.revision,
            trial: trial.clone(),
            candidate,
        })
    }

    pub fn commit(
        &mut self,
        ticket: &Prepared<N>,
        reviewed: &Mutation<N>,
        control: &Probe<N>,
    ) -> Result<Report<N>, Reject> {
        if ticket.schema != self.schema {
            return Err(Reject::Schema);
        }
        if ticket.generation != self.generation {
            return Err(Reject::Generation);
        }
        if reviewed != &ticket.trial.mutation || reviewed != &ticket.candidate.mutation {
            return Err(Reject::DifferentMutation);
        }
        self.check(reviewed, &ticket.trial.targets)?;
        if ticket.revision != self.revision {
            return Err(Reject::StaleRegistry);
        }
        let current = self.prepare(ticket.candidate.proposal_id)?;
        if &current != ticket || control != &current.trial.control {
            return Err(Reject::DifferentEvidence);
        }

        let train = &current.trial.train;
        let mut pool = self.pool.clone();
        let report = commit_structural_candidate(
            &mut pool,
            &current.candidate,
            BooleanCommitPolicy {
                min_holdout_improvement_ppm: 1,
                ..BooleanCommitPolicy::default()
            },
            |p| {
                let total: u128 = train.values().map(|e| u128::from(e.loss(p))).sum();
                Ok((total / train.len() as u128) as u32)
            },
            |p| Ok(control.loss(p)),
        )
        .map_err(Reject::Native)?;
        if !report.committed {
            return Err(Reject::Gate(report.decision));
        }

        let revision = inc(self.revision)?;
        let mut next = self.next;
        let mut fresh = || {
            let serial = next;
            next = inc(next)?;
            Ok(Target {
                generation: self.generation.clone(),
                serial,
                revision: 0,
            })
        };
        let mut targets = self.targets.clone();
        match *reviewed {
            Mutation::Bind { hypothesis, .. } => {
                targets[hypothesis].revision = inc(targets[hypothesis].revision)?;
            }
            Mutation::Split { hypothesis, .. } => {
                targets[hypothesis] = fresh()?;
                targets.insert(hypothesis + 1, fresh()?);
            }
            Mutation::Merge { left, right, .. } => {
                targets[left.min(right)] = fresh()?;
                targets.remove(left.max(right));
            }
        }
        self.pool = pool;
        self.targets = targets;
        self.revision = revision;
        self.next = next;
        self.trials.clear();
        Ok(report)
    }

    // The four-byte schema is the application version. Width, record layout
    // and checksums are checked separately by the native B16 store.
    pub fn image(&self) -> Result<Vec<u8>, Reject> {
        let records: Vec<_> = (0u64..)
            .zip(self.pool.hypotheses().iter().cloned())
            .collect();
        let mut bytes = self.schema.to_le_bytes().to_vec();
        bytes.extend(build_semantic_store(&records).map_err(Reject::Store)?);
        Ok(bytes)
    }

    pub fn reload(schema: u32, bytes: &[u8]) -> Result<Self, Reject> {
        let (header, bytes) = bytes.split_at_checked(4).ok_or(Reject::Image)?;
        if header != schema.to_le_bytes() {
            return Err(Reject::Schema);
        }
        let store = SemanticStoreView::<N>::parse(bytes).map_err(Reject::Store)?;
        let states = (0..store.record_count())
            .map(|i| store.get(i).map_err(Reject::Store)?.ok_or(Reject::Image))
            .collect::<Result<Vec<_>, _>>()?;
        Self::new(schema, Pool::new(states).map_err(Reject::Native)?)
    }

    pub fn restore(&mut self, bytes: &[u8]) -> Result<(), Reject> {
        let mut restored = Self::reload(self.schema, bytes)?;
        restored.revision = inc(self.revision)?;
        *self = restored;
        Ok(())
    }
}

#[cfg(test)]
mod tests;

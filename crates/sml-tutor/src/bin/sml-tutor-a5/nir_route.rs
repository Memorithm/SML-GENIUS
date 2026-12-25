//! Opt-in native NLI vote cache: no persisted data and no semantic authority.
use sml_core::tutor::hash::{Canonical, Digest};
use sml_runtime::native_exec::derived::{DerivedCache, Limits, Policy, Scope};
use sml_tutor::episodic::{
    engine::{Conversation, Engine, NliOutcome},
    nir_votes::VoteReducer,
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub(super) struct NirSession<'a> {
    reducer: VoteReducer<'a>,
    cache: DerivedCache,
    memory: Digest,
    epoch: u64,
    tenant: Digest,
    probe: bool,
    ordinary_nli: u64,
    vote_calls: u64,
    symbolic: u64,
    unknown: u64,
    refused: u64,
}
impl<'a> NirSession<'a> {
    pub(super) fn new(
        engine: &'a Engine,
        image: Digest,
        lessons: Digest,
        tenant: Digest,
        probe: bool,
    ) -> Result<Self> {
        let reducer = VoteReducer::new(
            &engine.judge,
            image,
            lessons,
            Digest::of(&engine.judge.encode()),
            tenant,
        )?;
        let mut s = Self {
            reducer,
            cache: DerivedCache::new(
                Limits {
                    // One derived score triple per NLI conversation; no storage.
                    // This diagnostic is not claiming an optimal retention budget.
                    host_bytes: 12,
                    storage_bytes: 0,
                    max_entries: 1,
                    read_work_per_kib: 0,
                },
                Policy::WorkPerByte,
            ),
            memory: Digest::ZERO,
            epoch: 0,
            tenant,
            probe,
            ordinary_nli: 0,
            vote_calls: 0,
            symbolic: 0,
            unknown: 0,
            refused: 0,
        };
        s.initialize_memory()?;
        Ok(s)
    }
    fn scope(&self) -> Result<Scope> {
        Ok(self.reducer.scope(self.memory)?)
    }
    fn initialize_memory(&mut self) -> Result<()> {
        let mut c = Canonical::new("SML_A26_NIR_JOURNAL_EPOCH_V1");
        c.digest(&self.tenant).u64(self.epoch);
        self.memory = c.finish();
        let scope = self.scope()?;
        self.cache.activate(scope);
        Ok(())
    }
    pub(super) fn observe(&mut self, kind: &str, key: &str, body: &str) -> Result<()> {
        let mut c = Canonical::new("SML_A26_NIR_JOURNAL_STEP_V1");
        c.digest(&self.memory).str(kind).str(key).str(body);
        self.memory = c.finish();
        let scope = self.scope()?;
        self.cache.activate(scope);
        Ok(())
    }
    pub(super) fn reset(&mut self) -> Result<()> {
        self.epoch = self.epoch.checked_add(1).ok_or("NIR epoch overflow")?;
        self.initialize_memory()
    }
    pub(super) fn judge(
        &mut self,
        talk: &Conversation<'_>,
        hypothesis: &str,
    ) -> Result<NliOutcome> {
        self.ordinary_nli = self
            .ordinary_nli
            .checked_add(1)
            .ok_or("NIR count overflow")?;
        let scope = self.scope()?;
        let before = self.vote_calls;
        let outcome = talk.judge_outcome_with_votes(hypothesis, |features| {
            // An error aborts the run; no second vote path may conceal it.
            self.vote_calls = self.vote_calls.checked_add(1).ok_or("NIR count overflow")?;
            self.reducer
                .reduce(&mut self.cache, scope, features)
                .map_err(|e| Box::new(e) as Box<dyn std::error::Error>)
        })?;
        match &outcome {
            NliOutcome::Answer(_) if self.vote_calls == before => self.symbolic += 1,
            NliOutcome::Unknown => self.unknown += 1,
            NliOutcome::Refused => self.refused += 1,
            _ => {}
        }
        Ok(outcome)
    }
    pub(super) fn finish(self) {
        let c = self.cache.counters();
        eprintln!("NIR_A26_VOTE_RECEIPT probe_only={} ordinary_nli={} symbolic={} unknown={} refused={} vote_calls={} rebuilt={} hits={} rebuilt_work={} peak_payload_bytes={} conversation_resets={} persistent_storage=false",
            self.probe,self.ordinary_nli,self.symbolic,self.unknown,self.refused,self.vote_calls,c.rebuilt,c.hits,c.rebuilt_work,c.peak_bytes,self.epoch)
    }
}

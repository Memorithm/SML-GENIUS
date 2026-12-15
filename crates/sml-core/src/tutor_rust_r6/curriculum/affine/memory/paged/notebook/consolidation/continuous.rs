//! R8g. Automatic batch fallback for an examined lesson at saturation.
use super::*;
use batch::Compaction;

#[derive(Debug)]
pub struct Maintenance {
    pub direct: Consolidation,
    /// Present only when direct transfer could not admit the lesson.
    pub batch: Option<Compaction>,
}

impl<'a> Notebook<'a> {
    /// Run one observation. Keep its exact skill across maintenance so
    /// neither screening nor examination needs to be repeated.
    pub fn observe_continuous(
        &mut self,
        key: u64,
        expected_revision: usize,
        reference: &[u8],
    ) -> Result<(Observation<'a>, Maintenance)> {
        let obs = self.observe(key, expected_revision, reference)?;
        self.maintain_observation(key, obs)
    }

    /// Use balanced acquisition, then the existing direct and batch
    /// maintenance on that same examined skill if capacity blocks admission.
    pub fn observe_continuous_balanced(
        &mut self,
        key: u64,
        expected_revision: usize,
        reference: &[u8],
    ) -> Result<(Observation<'a>, Maintenance)> {
        let obs = self.observe_balanced(key, expected_revision, reference)?;
        self.maintain_observation(key, obs)
    }

    /// Keep the bank-aware observation and its single examined skill across
    /// the existing certified direct and batch maintenance paths.
    pub fn observe_continuous_bank_aware(
        &mut self,
        key: u64,
        expected_revision: usize,
        reference: &[u8],
    ) -> Result<(Observation<'a>, Maintenance)> {
        let obs = self.observe_bank_aware(key, expected_revision, reference)?;
        self.maintain_observation(key, obs)
    }

    /// Preserve the dense-guarded observation and its single examined skill
    /// through the existing certified direct and batch maintenance paths.
    pub fn observe_continuous_dense_guarded(
        &mut self,
        key: u64,
        expected_revision: usize,
        reference: &[u8],
    ) -> Result<(Observation<'a>, Maintenance)> {
        let obs = self.observe_dense_guarded(key, expected_revision, reference)?;
        self.maintain_observation(key, obs)
    }

    fn maintain_observation(
        &mut self,
        key: u64,
        obs: Observation<'a>,
    ) -> Result<(Observation<'a>, Maintenance)> {
        let (mut obs, direct) = self.consolidate_observation(key, obs)?;
        let mut work = Maintenance {
            direct,
            batch: None,
        };
        if let (Route::Study(Action::Full), Outcome::Exact(skill)) =
            (&obs.route, &obs.result.outcome)
        {
            // Validate bank identity and prepare the witness before changing
            // any history. Full guarantees the predicate is new.
            let mut staged = Memory::new(self.pages.first.bank);
            staged.remember(skill)?;
            let entry = staged
                .entries
                .pop()
                .expect("new staging page accepted skill");
            let stats = self.compact();
            if stats.freed > 0 {
                let ordinal = self.rule_count();
                let page = if ordinal < CAPACITY {
                    &mut self.pages.first
                } else {
                    &mut self.pages.second
                };
                page.entries.push(entry);
                self.history
                    .entry(key)
                    .or_default()
                    .push(Binding::encode(ordinal, skill.leaves));
                self.revisions += 1;
                obs.route = Route::Study(Action::Learned);
            }
            work.batch = Some(stats);
        }
        Ok((obs, work))
    }
}

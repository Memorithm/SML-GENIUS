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
        let (mut obs, direct) = self.observe_consolidating(key, expected_revision, reference)?;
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

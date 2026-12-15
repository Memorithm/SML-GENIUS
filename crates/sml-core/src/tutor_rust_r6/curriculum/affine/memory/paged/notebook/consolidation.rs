//! R8e. Opt-in replacement at saturation. Only the newly examined
//! predicate may take over an occupied slot, after exhaustive replay.
use super::*;
use automatic::{Observation, Route};
pub mod batch;
pub mod continuous;
pub mod shared;

#[derive(Default, Debug)]
pub struct Consolidation {
    /// Historical revisions transferred to the new predicate.
    pub moved: usize,
    /// Internal coordinates checked, separate from the teacher budget.
    pub comparisons: usize,
}

// Intersect operation choices independently in each region. Checking
// outputs instead of region IDs also handles collisions between operations.
fn transfer(old: &Skill<'_>, next: Predicate, work: &mut usize) -> Option<[usize; 3]> {
    let mut choices = [0b1111u8; 3];
    for n in 0..=u16::MAX {
        // Odd multiplication permutes the domain and spreads early probes.
        let p = n.wrapping_mul(40503);
        let [a, b] = p.to_be_bytes();
        let wanted = old.predict(a, b);
        let mask = &mut choices[next.region(a, b)];
        *work += 1;
        for (i, table) in old.bank.tables.iter().enumerate() {
            if table[usize::from(p)] != wanted {
                *mask &= !(1 << i);
            }
        }
        if *mask == 0 {
            return None;
        }
    }
    let [x, y, z] = choices;
    for i in 0..TASKS {
        let other = y & !(1 << i);
        if x & (1 << i) != 0 && other != 0 {
            return Some([
                i,
                other.trailing_zeros() as usize,
                z.trailing_zeros() as usize,
            ]);
        }
    }
    None
}

impl<'a> Notebook<'a> {
    /// Same screening and single exam as observe. At capacity, try to
    /// preserve every indexed function, not every future transfer option.
    pub fn observe_consolidating(
        &mut self,
        key: u64,
        expected_revision: usize,
        reference: &[u8],
    ) -> Result<(Observation<'a>, Consolidation)> {
        let obs = self.observe(key, expected_revision, reference)?;
        self.consolidate_observation(key, obs)
    }

    // Both observation policies reach maintenance with the same examined
    // skill. Never repeat screening or the independent exam here.
    fn consolidate_observation(
        &mut self,
        key: u64,
        mut obs: Observation<'a>,
    ) -> Result<(Observation<'a>, Consolidation)> {
        let mut stats = Consolidation::default();
        if let (Route::Study(Action::Full), Outcome::Exact(skill)) =
            (&obs.route, &obs.result.outcome)
        {
            if self.replace_slot(key, skill, &mut stats)? {
                obs.route = Route::Study(Action::Learned);
            }
        }
        Ok((obs, stats))
    }

    fn replace_slot(
        &mut self,
        key: u64,
        skill: &Skill<'a>,
        stats: &mut Consolidation,
    ) -> Result<bool> {
        let mut used = vec![std::collections::BTreeSet::new(); self.rule_count()];
        for b in self.history.values().flatten() {
            used[b.ordinal()].insert(b.operations());
        }
        let pages = &self.pages;
        let entries = pages.first.entries.iter().chain(&pages.second.entries);
        'slot: for (ordinal, entry) in entries.enumerate() {
            // An imported witness without an archived version is pinned.
            if !used[ordinal].contains(&entry.leaves) {
                continue;
            }
            let mut plan = BTreeMap::new();
            for &leaves in &used[ordinal] {
                let old = Skill {
                    bank: pages.first.bank,
                    predicate: entry.predicate,
                    leaves,
                };
                let Some(ops) = transfer(&old, skill.predicate, &mut stats.comparisons) else {
                    continue 'slot;
                };
                plan.insert(leaves, Binding::encode(ordinal, ops));
            }

            self.publish(key, skill, ordinal, plan, stats)?;
            return Ok(true);
        }
        Ok(false)
    }

    fn publish(
        &mut self,
        key: u64,
        skill: &Skill<'a>,
        ordinal: usize,
        plan: BTreeMap<[usize; 3], Binding>,
        stats: &mut Consolidation,
    ) -> Result<()> {
        // Complete all fallible work before publishing this generation.
        let mut staged = Memory::new(self.pages.first.bank);
        staged.remember(skill)?;
        let replacement = staged
            .entries
            .pop()
            .expect("empty staging page accepted skill");
        for b in self.history.values_mut().flatten() {
            if b.ordinal() == ordinal {
                *b = plan[&b.operations()];
                stats.moved += 1;
            }
        }
        if ordinal < CAPACITY {
            self.pages.first.entries[ordinal] = replacement;
        } else {
            self.pages.second.entries[ordinal - CAPACITY] = replacement;
        }
        self.history
            .entry(key)
            .or_default()
            .push(Binding::encode(ordinal, skill.leaves));
        self.revisions += 1;
        Ok(())
    }
}

#[cfg(test)]
mod tests;

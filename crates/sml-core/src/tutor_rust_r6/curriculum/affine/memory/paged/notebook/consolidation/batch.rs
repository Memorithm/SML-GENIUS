//! R8f. Compact several archived slots together without another exam.
use super::*;
use std::collections::BTreeSet;

#[derive(Default, Debug)]
pub struct Compaction {
    pub freed: usize,
    /// Revisions transferred to another predicate, excluding renumbering.
    pub moved: usize,
    pub comparisons: usize,
    /// Further search was cut short. Only complete plans are applied.
    pub limited: bool,
}

type Plan = Option<(usize, BTreeMap<[usize; 3], [usize; 3]>)>;

impl Notebook<'_> {
    /// Explicit maintenance pass. Preserve indexed playback and unindexed
    /// witnesses. Future transfer opportunities can change.
    pub fn compact(&mut self) -> Compaction {
        self.compact_with_budget(256 * DOMAIN)
    }

    pub(super) fn compact_with_budget(&mut self, budget: usize) -> Compaction {
        let mut stats = Compaction::default();
        let entries: Vec<_> = self
            .pages
            .first
            .entries
            .iter()
            .chain(&self.pages.second.entries)
            .collect();
        let n = entries.len();
        let mut used = vec![BTreeSet::new(); n];
        for b in self.history.values().flatten() {
            used[b.ordinal()].insert(b.operations());
        }
        let mut pinned = vec![false; n];
        let mut plans = vec![None; n];
        'source: for (i, source) in entries.iter().enumerate() {
            if pinned[i] || !used[i].contains(&source.leaves) {
                continue;
            }
            'destination: for (j, dest) in entries.iter().enumerate() {
                if i == j || plans[j].is_some() {
                    continue;
                }
                let mut assignments = BTreeMap::new();
                for &leaves in &used[i] {
                    // Reserve a full proof even if an early mismatch is likely.
                    if budget - stats.comparisons < DOMAIN {
                        stats.limited = true;
                        break 'source;
                    }
                    let old = Skill {
                        bank: self.pages.first.bank,
                        predicate: source.predicate,
                        leaves,
                    };
                    let Some(ops) = transfer(&old, dest.predicate, &mut stats.comparisons) else {
                        continue 'destination;
                    };
                    assignments.insert(leaves, ops);
                }
                pinned[j] = true;
                plans[i] = Some((j, assignments));
                stats.freed += 1;
                continue 'source;
            }
        }
        if stats.freed == 0 {
            return stats;
        }

        self.pack(&plans, &mut stats);
        stats
    }

    pub(super) fn pack(&mut self, plans: &[Plan], stats: &mut Compaction) {
        let n = plans.len();
        // Compute final ordinals before moving either page. A destination
        // is always retained, so there are no chains to resolve.
        let mut next = 0;
        let mut slots = vec![0; n];
        for (i, plan) in plans.iter().enumerate() {
            if plan.is_none() {
                slots[i] = next;
                next += 1;
            }
        }
        for b in self.history.values_mut().flatten() {
            let i = b.ordinal();
            *b = if let Some((j, map)) = &plans[i] {
                stats.moved += 1;
                Binding::encode(slots[*j], map[&b.operations()])
            } else {
                Binding::encode(slots[i], b.operations())
            };
        }
        let first = &mut self.pages.first.entries;
        let second = &mut self.pages.second.entries;
        first.append(second);
        let mut iter = plans.iter();
        first.retain(|_| iter.next().unwrap().is_none());
        if first.len() > CAPACITY {
            *second = first.split_off(CAPACITY);
        }
    }
}

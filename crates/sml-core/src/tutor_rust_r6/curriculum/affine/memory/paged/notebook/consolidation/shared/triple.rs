//! R8i. Search for one common quadratic predicate for three affine slots.
use super::*;
use batch::Compaction;
use std::collections::BTreeSet;

impl Notebook<'_> {
    /// Explicit maintenance. Stop at the first proven triple or the work
    /// limit. No partial replacements are published on search failure.
    pub fn compact_three(&mut self) -> Compaction {
        self.triple_search(256 * DOMAIN)
    }

    pub(in super::super) fn triple_search(&mut self, budget: usize) -> Compaction {
        let mut stats = Compaction::default();
        let pages = &self.pages;
        let entries: Vec<_> = pages
            .first
            .entries
            .iter()
            .chain(&pages.second.entries)
            .collect();
        let mut used = vec![BTreeSet::new(); entries.len()];
        for b in self.history.values().flatten() {
            used[b.ordinal()].insert(b.operations());
        }
        let eligible: Vec<_> = entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| (affine(e.predicate) && used[i].contains(&e.leaves)).then_some(i))
            .collect();
        let mut attempts = 0;
        for &i in &eligible {
            let x = entries[i].predicate;
            for &j in &eligible {
                let y = entries[j].predicate;
                if j == i || y.guard != x.guard {
                    continue;
                }
                for &k in &eligible {
                    let z = entries[k].predicate;
                    if k <= j || k == i || z.guard != x.guard {
                        continue;
                    }
                    for a in (0..16).rev() {
                        let s = 1u16 << a;
                        if s == x.guard.bit {
                            continue;
                        }
                        'candidate: for b in (0..16).rev() {
                            let t = 1u16 << b;
                            if t == s || t == x.guard.bit {
                                continue;
                            }
                            if attempts == 4096 {
                                stats.limited = true;
                                return stats;
                            }
                            attempts += 1;
                            // x + s(x+y) + t(x+z) over GF(2). When both
                            // selectors are set the route is x+y+z, so
                            // all four regions must pass exhaustive replay.
                            let weights =
                                switch(x, y, s).weights ^ switch(x, z, t).weights ^ x.weights;
                            let route = Predicate { weights, ..x };
                            if pages.first.contains(route) || pages.second.contains(route) {
                                continue;
                            }
                            let mut maps = [BTreeMap::new(), BTreeMap::new(), BTreeMap::new()];
                            for (slot, map) in [i, j, k].into_iter().zip(&mut maps) {
                                for &leaves in &used[slot] {
                                    if budget - stats.comparisons < DOMAIN {
                                        stats.limited = true;
                                        return stats;
                                    }
                                    let old = Skill {
                                        bank: pages.first.bank,
                                        predicate: entries[slot].predicate,
                                        leaves,
                                    };
                                    let Some(ops) = transfer(&old, route, &mut stats.comparisons)
                                    else {
                                        continue 'candidate;
                                    };
                                    map.insert(leaves, ops);
                                }
                            }
                            let [first, second, third] = maps;
                            let mut plans = vec![None; entries.len()];
                            plans[j] = Some((i, second));
                            plans[k] = Some((i, third));
                            // The retained witness has identical outputs,
                            // so its digest remains valid.
                            let retained = if i < CAPACITY {
                                &mut self.pages.first.entries[i]
                            } else {
                                &mut self.pages.second.entries[i - CAPACITY]
                            };
                            retained.predicate = route;
                            retained.leaves = first[&retained.leaves];
                            for binding in self.history.values_mut().flatten() {
                                if binding.ordinal() == i {
                                    *binding = Binding::encode(i, first[&binding.operations()]);
                                    stats.moved += 1;
                                }
                            }
                            stats.freed = 2;
                            self.pack(&plans, &mut stats);
                            return stats;
                        }
                    }
                }
            }
        }
        stats
    }
}

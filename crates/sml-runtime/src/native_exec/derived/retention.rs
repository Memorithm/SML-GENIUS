//! Which payloads to release. Only payloads whose bytes really come back are
//! candidates. All arithmetic is on integers, so a trace always gives the
//! same decisions.

use std::collections::BTreeSet;

use super::cache::{DerivedCache, DerivedId, Payload};
use super::storage::PayloadKey;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Policy {
    /// Control: least recently used first.
    Recency,
    /// Least expected rebuild work per released byte first. The work counts
    /// every entry that the release makes more expensive, weighted by its
    /// past uses. A rising floor lets unused entries age.
    WorkPerByte,
}

/// Fixed point of the work per byte.
const SCALE: u128 = 1 << 20;

pub(super) type Rank = (u128, u64, PayloadKey);

impl DerivedCache {
    /// Payloads whose release frees at least `missing` bytes, with the floor
    /// to apply, or the bytes that could be freed at most. The set is judged
    /// jointly: each choice takes the previous ones into account, and choices
    /// that turn out to be superfluous are given up.
    pub(super) fn release_plan(&self, missing: u64) -> Result<Vec<(PayloadKey, u128)>, u64> {
        // Empty payloads free nothing. A payload with a reader frees nothing.
        let mut candidates: BTreeSet<PayloadKey> = self
            .payloads
            .iter()
            .filter(|(_, p)| p.len() > 0 && p.is_free_of_readers())
            .map(|(k, _)| *k)
            .collect();
        let bytes = |k: &PayloadKey| self.payloads[k].len();
        let reclaimable = candidates.iter().map(bytes).sum();
        if reclaimable < missing {
            return Err(reclaimable);
        }
        let mut absent = BTreeSet::new();
        let mut chosen: Vec<(PayloadKey, u128)> = Vec::new();
        let mut freed = 0;
        while freed < missing {
            let ranks = candidates.iter().map(|k| self.rank(*k, &absent));
            let (value, _, key) = ranks.min().expect("enough bytes are reclaimable");
            candidates.remove(&key);
            absent.insert(key);
            freed += bytes(&key);
            chosen.push((key, value));
        }
        // The most valuable was chosen last.
        for i in (0..chosen.len()).rev() {
            let len = bytes(&chosen[i].0);
            if freed - len >= missing {
                freed -= len;
                chosen.remove(i);
            }
        }
        Ok(chosen)
    }

    pub(super) fn replaceable(&self, keep: &BTreeSet<DerivedId>) -> Vec<(Rank, DerivedId)> {
        let absent = BTreeSet::new();
        self.entries
            .iter()
            .filter_map(|(&id, e)| {
                if e.tickets != 0
                    || !e.children.is_empty()
                    || keep.contains(&id)
                    || self.stored_len(id).is_some()
                {
                    return None;
                }
                let key = self.payload_key(id)?;
                let p = self.payloads.get(&key)?;
                if !p.is_free_of_readers() {
                    return None;
                }
                // Empty and shared payloads can free metadata independently.
                let rank = if p.len() == 0 || p.owners.len() > 1 {
                    (0, p.last_use, key)
                } else {
                    self.rank(key, &absent)
                };
                Some((rank, id))
            })
            .collect()
    }

    /// Lowest first. Ties go to the least recent, then to the lowest digest.
    fn rank(&self, key: PayloadKey, absent: &BTreeSet<PayloadKey>) -> Rank {
        let p = &self.payloads[&key];
        let value = match self.policy {
            Policy::Recency => 0,
            Policy::WorkPerByte => {
                let loss = self.loss(key, p, absent);
                let per_byte = loss.saturating_mul(SCALE) / u128::from(p.len());
                p.floor.saturating_add(per_byte)
            }
        };
        (value, p.last_use, key)
    }

    /// Extra rebuild work, over all entries, if `key` also became absent.
    pub(super) fn loss(
        &self,
        key: PayloadKey,
        payload: &Payload,
        absent: &BTreeSet<PayloadKey>,
    ) -> u128 {
        let mut without = absent.clone();
        without.insert(key);
        // Only owners, and entries that reach them through absent ones, can
        // become more expensive.
        let mut affected = BTreeSet::new();
        let mut stack: Vec<DerivedId> = payload.owners.iter().copied().collect();
        while let Some(id) = stack.pop() {
            if affected.insert(id) {
                let children = self.entries[&id].children.iter().copied();
                stack.extend(children.filter(|c| !self.present(*c, &without)));
            }
        }
        affected.iter().fold(0, |sum, id| {
            let after = self.rebuild_work(*id, &without, true);
            let before = self.rebuild_work(*id, absent, true);
            let uses = u128::from(self.entries[id].uses);
            sum.saturating_add((after - before).saturating_mul(uses))
        })
    }

    fn present(&self, id: DerivedId, absent: &BTreeSet<PayloadKey>) -> bool {
        self.payload_key(id)
            .is_some_and(|k| !absent.contains(&k) && self.payloads.contains_key(&k))
    }

    /// Work to obtain `id` without the `absent` payloads. Each missing entry
    /// counts once. Entries never computed have no measured work and count
    /// for zero. `stored` allows reading local copies.
    pub(super) fn rebuild_work(
        &self,
        id: DerivedId,
        absent: &BTreeSet<PayloadKey>,
        stored: bool,
    ) -> u128 {
        let mut seen = BTreeSet::new();
        let mut stack = vec![id];
        let mut work = 0u128;
        while let Some(next) = stack.pop() {
            if self.present(next, absent) || !seen.insert(next) {
                continue;
            }
            if let Some(len) = self.stored_len(next).filter(|_| stored) {
                work += u128::from(self.read_work(len));
                continue;
            }
            let e = &self.entries[&next];
            work += u128::from(e.work);
            stack.extend(&e.recipe.deps);
        }
        work
    }
}

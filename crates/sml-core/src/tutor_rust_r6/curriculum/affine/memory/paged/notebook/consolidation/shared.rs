//! R8h. Combine two affine routes under a single input bit.
use super::*;
use continuous::Maintenance;

pub mod triple;

#[derive(Debug)]
pub struct Sharing {
    pub maintenance: Maintenance,
    pub synthesis: Consolidation,
    pub limited: bool,
}

// Over GF(2), select x + selector * (x + y). A repeated variable
// squares to itself. Pack products using the guard's existing layout.
fn switch(x: Predicate, y: Predicate, selector: u16) -> Predicate {
    let delta = x.weights ^ y.weights;
    let mut weights = x.weights;
    if delta & BIAS != 0 {
        weights ^= u128::from(selector);
    }
    for index in 0..16 {
        let bit = 1u16 << index;
        if delta & u128::from(bit) != 0 {
            weights ^= if bit == selector {
                u128::from(bit)
            } else {
                x.guard.products(bit | selector)
            };
        }
    }
    Predicate { weights, ..x }
}

fn affine(p: Predicate) -> bool {
    p.product == 0 && p.weights >> LINEAR == 0
}

impl<'a> Notebook<'a> {
    /// Try synthesis only after both direct and batch transfer have failed.
    pub fn observe_sharing(
        &mut self,
        key: u64,
        expected_revision: usize,
        reference: &[u8],
    ) -> Result<(Observation<'a>, Sharing)> {
        let (obs, maintenance) = self.observe_continuous(key, expected_revision, reference)?;
        self.share_observation(key, obs, maintenance)
    }

    /// Use balanced acquisition and the same certified maintenance and
    /// synthesis as observe_sharing, without another target exam.
    pub fn observe_sharing_balanced(
        &mut self,
        key: u64,
        expected_revision: usize,
        reference: &[u8],
    ) -> Result<(Observation<'a>, Sharing)> {
        let (obs, maintenance) =
            self.observe_continuous_balanced(key, expected_revision, reference)?;
        self.share_observation(key, obs, maintenance)
    }

    /// Bank-aware recognition with balanced acquisition and the same
    /// certified maintenance and sharing, without another target exam.
    pub fn observe_sharing_bank_aware(
        &mut self,
        key: u64,
        expected_revision: usize,
        reference: &[u8],
    ) -> Result<(Observation<'a>, Sharing)> {
        let (obs, maintenance) =
            self.observe_continuous_bank_aware(key, expected_revision, reference)?;
        self.share_observation(key, obs, maintenance)
    }

    /// Dense-guarded recognition with Balanced acquisition and certified
    /// sharing of the same examined skill, without another target exam.
    pub fn observe_sharing_dense_guarded(
        &mut self,
        key: u64,
        expected_revision: usize,
        reference: &[u8],
    ) -> Result<(Observation<'a>, Sharing)> {
        let (obs, maintenance) =
            self.observe_continuous_dense_guarded(key, expected_revision, reference)?;
        self.share_observation(key, obs, maintenance)
    }

    fn share_observation(
        &mut self,
        key: u64,
        mut obs: Observation<'a>,
        maintenance: Maintenance,
    ) -> Result<(Observation<'a>, Sharing)> {
        let mut work = Sharing {
            maintenance,
            synthesis: Consolidation::default(),
            limited: false,
        };
        if let (Route::Study(Action::Full), Outcome::Exact(skill)) =
            (&obs.route, &obs.result.outcome)
        {
            if affine(skill.predicate) && self.synthesize(key, skill, &mut work)? {
                obs.route = Route::Study(Action::Learned);
            }
        }
        Ok((obs, work))
    }

    fn synthesize(&mut self, key: u64, skill: &Skill<'a>, work: &mut Sharing) -> Result<bool> {
        const LIMIT: usize = 256 * DOMAIN;
        let mut used = vec![std::collections::BTreeSet::new(); self.rule_count()];
        for b in self.history.values().flatten() {
            used[b.ordinal()].insert(b.operations());
        }
        let pages = &self.pages;
        let stats = &mut work.synthesis;
        for (ordinal, entry) in pages
            .first
            .entries
            .iter()
            .chain(&pages.second.entries)
            .enumerate()
        {
            let x = entry.predicate;
            let y = skill.predicate;
            if !affine(x) || x.guard != y.guard || !used[ordinal].contains(&entry.leaves) {
                continue;
            }
            for index in 0..16 {
                let selector = 1u16 << index;
                if selector == x.guard.bit {
                    continue;
                }
                'candidate: for predicate in [switch(x, y, selector), switch(y, x, selector)] {
                    if predicate == y
                        || pages.first.contains(predicate)
                        || pages.second.contains(predicate)
                    {
                        continue;
                    }
                    // Charge actual comparisons, reserving room for a
                    // complete proof before starting each assignment.
                    let mut plan = BTreeMap::new();
                    for &leaves in &used[ordinal] {
                        if LIMIT - stats.comparisons < DOMAIN {
                            work.limited = true;
                            return Ok(false);
                        }
                        let old = Skill {
                            bank: skill.bank,
                            predicate: x,
                            leaves,
                        };
                        let Some(ops) = transfer(&old, predicate, &mut stats.comparisons) else {
                            continue 'candidate;
                        };
                        plan.insert(leaves, Binding::encode(ordinal, ops));
                    }
                    if LIMIT - stats.comparisons < DOMAIN {
                        work.limited = true;
                        return Ok(false);
                    }
                    let Some(leaves) = transfer(skill, predicate, &mut stats.comparisons) else {
                        continue;
                    };
                    let shared = Skill {
                        bank: skill.bank,
                        predicate,
                        leaves,
                    };
                    self.publish(key, &shared, ordinal, plan, stats)?;
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_route_selector_with_bias_and_repeated_term() {
        let x = Predicate {
            guard: Guard { bit: 8, set: false },
            weights: BIAS | 0x8001,
            product: 0,
        };
        let y = Predicate {
            weights: 0x102,
            ..x
        };
        for selector in [1u16, 2, 16, 0x8000] {
            let combined = switch(x, y, selector);
            assert_eq!(
                Predicate::from_record(&combined.to_record()).unwrap(),
                combined
            );
            for p in 0..=u16::MAX {
                let [a, b] = p.to_be_bytes();
                let expected = if p & selector == 0 { x } else { y };
                assert_eq!(combined.region(a, b), expected.region(a, b));
            }
        }
    }
}

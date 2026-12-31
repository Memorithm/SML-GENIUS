//! Reversible lookup over an exact, finite fibre partition.
//!
//! Inspired by ForMathlib/Probability/FibreResampling.lean, lines 12,
//! 34–48, at Memorithm/Langlands 9924a353b78b2920c20fdf585ae0e302d6206451.
//! This is an independently implemented finite computational specialization.
//! Exact byte/state recovery is not a claim of semantic equivalence.

use std::mem::size_of;

/// Fail-closed errors; no operation changes its input on refusal.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FibreError {
    EmptyPartition,
    InvalidPartition,
    InvalidTable,
    InvalidEntry,
    RevisionOverflow,
    SizeOverflow,
    BudgetExceeded,
    AllocationFailed,
    MissingJournal,
    StaleJournal,
    StateMismatch,
    RoundTripMismatch,
}

/// Upper bound on logical payload bytes of newly allocated fibre tables.
/// Includes both representative and lookup arrays, not allocator overhead,
/// caller-owned inputs, or stack metadata. No hardcoded size limit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FibreBudget {
    pub max_payload_bytes: usize,
}

impl FibreBudget {
    fn check(self, len: usize, state_copies: usize) -> Result<(), FibreError> {
        let bytes = len
            .checked_mul(size_of::<usize>())
            .and_then(|n| n.checked_mul(2))
            .and_then(|n| n.checked_mul(state_copies))
            .ok_or(FibreError::SizeOverflow)?;
        if bytes > self.max_payload_bytes || bytes > isize::MAX as usize {
            return Err(FibreError::BudgetExceeded);
        }
        Ok(())
    }
}

fn copy_slice(src: &[usize]) -> Result<Vec<usize>, FibreError> {
    let mut dst = Vec::new();
    dst.try_reserve_exact(src.len())
        .map_err(|_| FibreError::AllocationFailed)?;
    dst.extend_from_slice(src);
    Ok(dst)
}

/// A fibre is identified by its least member. The exact representative map
/// must satisfy r(i) <= i and r(r(i)) = r(i). The table may be non-injective,
/// but must preserve every fibre: r(table[i]) = r(i).
#[derive(Debug, Eq, PartialEq)]
pub struct FibreState {
    representatives: Vec<usize>,
    table: Vec<usize>,
    revision: u64,
}

impl FibreState {
    /// Build from a canonical, exact representative map and preserving table.
    /// The caller's class labels can first be canonicalized to the least member.
    pub fn new(
        representatives: &[usize],
        table: &[usize],
        revision: u64,
        budget: FibreBudget,
    ) -> Result<Self, FibreError> {
        let n = representatives.len();
        if n == 0 {
            return Err(FibreError::EmptyPartition);
        }
        if table.len() != n {
            return Err(FibreError::InvalidTable);
        }
        budget.check(n, 1)?;
        for (i, &r) in representatives.iter().enumerate() {
            if r > i || representatives[r] != r {
                return Err(FibreError::InvalidPartition);
            }
        }
        for (i, &v) in table.iter().enumerate() {
            if v >= n || representatives[v] != representatives[i] {
                return Err(FibreError::InvalidTable);
            }
        }
        Ok(Self {
            representatives: copy_slice(representatives)?,
            table: copy_slice(table)?,
            revision,
        })
    }

    pub fn representatives(&self) -> &[usize] {
        &self.representatives
    }

    pub fn table(&self) -> &[usize] {
        &self.table
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    fn copy_checked(&self, budget: FibreBudget) -> Result<Self, FibreError> {
        Self::new(&self.representatives, &self.table, self.revision, budget)
    }

    /// The joint map is (e,f) -> (f(e), f[e := f(r), r := e]).
    /// The returned exact post-state journal is separate from the inverse
    /// itself: it authenticates the supplied state against this in-process
    /// receipt by exact equality (not a hash or semantic proof).
    pub fn look_up(
        &self,
        entry: usize,
        budget: FibreBudget,
    ) -> Result<FibreTransition, FibreError> {
        let r = *self
            .representatives
            .get(entry)
            .ok_or(FibreError::InvalidEntry)?;
        let revision = self
            .revision
            .checked_add(1)
            .ok_or(FibreError::RevisionOverflow)?;
        // Both independently owned state copies are included in preflight.
        budget.check(self.table.len(), 2)?;
        let output = self.table[entry];
        let representative_value = self.table[r];
        let mut after = self.copy_checked(budget)?;
        after.table[entry] = representative_value;
        after.table[r] = entry;
        after.revision = revision;
        let journal = FibreJournal {
            previous_revision: self.revision,
            output,
            expected_after: after.copy_checked(budget)?,
        };
        Ok(FibreTransition {
            output,
            after,
            journal,
        })
    }

    /// Recover from actual post-state, not from a stored original input.
    /// The journal is an exact immutable in-process receipt; persisting or
    /// authenticating it across a trust boundary is the caller's responsibility.
    pub fn recover(
        &self,
        output: usize,
        journal: Option<&FibreJournal>,
        budget: FibreBudget,
    ) -> Result<(usize, Self), FibreError> {
        let journal = journal.ok_or(FibreError::MissingJournal)?;
        if self.revision != journal.expected_after.revision
            || journal.previous_revision.checked_add(1) != Some(self.revision)
        {
            return Err(FibreError::StaleJournal);
        }
        if output != journal.output || self != &journal.expected_after {
            return Err(FibreError::StateMismatch);
        }
        let r = *self
            .representatives
            .get(output)
            .ok_or(FibreError::InvalidEntry)?;
        let entry = self.table[r];
        // f′ preserves the same fibre; changing only these two values also
        // preserves it. Handle the r == e overlap explicitly.
        budget.check(self.table.len(), 1)?;
        let mut before = self.copy_checked(budget)?;
        if entry != r {
            before.table[r] = self.table[entry];
        }
        before.table[entry] = output;
        before.revision = journal.previous_revision;
        Ok((entry, before))
    }
}

/// The receipt binds the exact post-state and the transformed entry, never
/// a separately saved raw original entry. Private fields prevent accidental
/// mutation through the public API. Not a cryptographic attestation.
#[derive(Debug, Eq, PartialEq)]
pub struct FibreJournal {
    previous_revision: u64,
    output: usize,
    expected_after: FibreState,
}

#[derive(Debug, Eq, PartialEq)]
pub struct FibreTransition {
    pub output: usize,
    pub after: FibreState,
    pub journal: FibreJournal,
}

/// Exact independently replayed result. The before entry/table are supplied
/// by the verifier, not stored by the receipt, and both are compared.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FibreRoundTrip {
    pub previous_revision: u64,
    pub next_revision: u64,
    pub compared_entries: usize,
}

impl FibreTransition {
    /// Verify the forward equation independently against all exact cells,
    /// then replay the algebraic inverse and compare the entire pair.
    pub fn verify_round_trip(
        &self,
        entry: usize,
        before: &FibreState,
        budget: FibreBudget,
    ) -> Result<FibreRoundTrip, FibreError> {
        let r = *before
            .representatives
            .get(entry)
            .ok_or(FibreError::InvalidEntry)?;
        let next = before
            .revision
            .checked_add(1)
            .ok_or(FibreError::RevisionOverflow)?;
        budget.check(before.table.len(), 1)?;
        if self.output != before.table[entry]
            || self.after.revision != next
            || self.after.representatives != before.representatives
            || self.after.table.len() != before.table.len()
        {
            return Err(FibreError::RoundTripMismatch);
        }
        // Unlike the forward code's sequential assignments, this is a
        // pointwise evaluation of the mathematical update formula.
        for (i, &actual) in self.after.table.iter().enumerate() {
            let expected = if i == r {
                entry
            } else if i == entry {
                before.table[r]
            } else {
                before.table[i]
            };
            if actual != expected {
                return Err(FibreError::RoundTripMismatch);
            }
        }
        let (recovered_entry, recovered) =
            self.after
                .recover(self.output, Some(&self.journal), budget)?;
        if recovered_entry != entry || &recovered != before {
            return Err(FibreError::RoundTripMismatch);
        }
        Ok(FibreRoundTrip {
            previous_revision: before.revision,
            next_revision: next,
            compared_entries: before.table.len(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UNLIMITED: FibreBudget = FibreBudget {
        max_payload_bytes: usize::MAX,
    };

    fn sample() -> FibreState {
        FibreState::new(&[0, 0, 2, 0], &[1, 3, 2, 1], 7, UNLIMITED).unwrap()
    }

    #[test]
    fn exact_inverse_recovers_duplicate_table_and_overlapping_representative() {
        let before = sample();
        for e in 0..4 {
            let t = before.look_up(e, UNLIMITED).unwrap();
            assert_eq!(t.output, before.table()[e]);
            let (entry, recovered) = t
                .after
                .recover(t.output, Some(&t.journal), UNLIMITED)
                .unwrap();
            assert_eq!((entry, &recovered), (e, &before));
            assert_eq!(
                t.verify_round_trip(e, &before, UNLIMITED)
                    .unwrap()
                    .compared_entries,
                4
            );
        }
    }

    #[test]
    fn sequence_requires_matching_exact_state_and_version() {
        let before = sample();
        let first = before.look_up(3, UNLIMITED).unwrap();
        let second = first.after.look_up(0, UNLIMITED).unwrap();
        assert_eq!(
            second
                .after
                .recover(second.output, Some(&first.journal), UNLIMITED),
            Err(FibreError::StaleJournal)
        );
        let (_, restored_first) = second
            .after
            .recover(second.output, Some(&second.journal), UNLIMITED)
            .unwrap();
        let (_, restored_before) = restored_first
            .recover(first.output, Some(&first.journal), UNLIMITED)
            .unwrap();
        assert_eq!(restored_before, before);
    }

    #[test]
    fn rejects_missing_or_tampered_poststate_and_output() {
        let before = sample();
        let mut t = before.look_up(3, UNLIMITED).unwrap();
        assert_eq!(
            t.after.recover(t.output, None, UNLIMITED),
            Err(FibreError::MissingJournal)
        );
        assert_eq!(
            t.after.recover(2, Some(&t.journal), UNLIMITED),
            Err(FibreError::StateMismatch)
        );
        // This unrelated cell is changed to another member of the same
        // fibre. It is still a valid table and has the same revision.
        t.after.table[1] = 0;
        assert_eq!(
            t.after.recover(t.output, Some(&t.journal), UNLIMITED),
            Err(FibreError::StateMismatch)
        );
        assert_eq!(
            t.verify_round_trip(3, &before, UNLIMITED),
            Err(FibreError::RoundTripMismatch)
        );
    }

    #[test]
    fn rejects_invalid_construction_and_entry() {
        assert_eq!(
            FibreState::new(&[], &[], 0, UNLIMITED),
            Err(FibreError::EmptyPartition)
        );
        assert_eq!(
            FibreState::new(&[0, 1], &[0], 0, UNLIMITED),
            Err(FibreError::InvalidTable)
        );
        assert_eq!(
            FibreState::new(&[1, 1], &[0, 1], 0, UNLIMITED),
            Err(FibreError::InvalidPartition)
        );
        assert_eq!(
            FibreState::new(&[0, 0, 1], &[0, 1, 2], 0, UNLIMITED),
            Err(FibreError::InvalidPartition)
        );
        assert_eq!(
            FibreState::new(&[0, 1], &[0, 2], 0, UNLIMITED),
            Err(FibreError::InvalidTable)
        );
        assert_eq!(
            FibreState::new(&[0, 1], &[1, 0], 0, UNLIMITED),
            Err(FibreError::InvalidTable)
        );
        assert_eq!(
            sample().look_up(4, UNLIMITED),
            Err(FibreError::InvalidEntry)
        );
    }

    #[test]
    fn exact_budget_boundary_and_overflow_do_not_change_input() {
        let before = sample();
        let state_bytes = 4 * 2 * size_of::<usize>();
        assert_eq!(
            before.look_up(
                0,
                FibreBudget {
                    max_payload_bytes: 2 * state_bytes - 1
                }
            ),
            Err(FibreError::BudgetExceeded)
        );
        let t = before
            .look_up(
                0,
                FibreBudget {
                    max_payload_bytes: 2 * state_bytes,
                },
            )
            .unwrap();
        assert_eq!(
            t.after.recover(
                t.output,
                Some(&t.journal),
                FibreBudget {
                    max_payload_bytes: state_bytes - 1
                }
            ),
            Err(FibreError::BudgetExceeded)
        );
        assert!(t
            .after
            .recover(
                t.output,
                Some(&t.journal),
                FibreBudget {
                    max_payload_bytes: state_bytes
                }
            )
            .is_ok());
        assert_eq!(before, sample());
        assert_eq!(
            UNLIMITED.check(usize::MAX, 2),
            Err(FibreError::SizeOverflow)
        );
        let final_state = FibreState::new(&[0], &[0], u64::MAX, UNLIMITED).unwrap();
        assert_eq!(
            final_state.look_up(0, UNLIMITED),
            Err(FibreError::RevisionOverflow)
        );
        assert_eq!(final_state.table(), &[0]);
    }

    #[test]
    fn exhaustive_all_four_member_partitions_and_preserving_maps() {
        let n = 4usize;
        let bound = n.pow(n as u32);
        let mut count = 0;
        for rp in 0..bound {
            let reps: Vec<usize> = (0..n).map(|i| (rp / n.pow(i as u32)) % n).collect();
            for tp in 0..bound {
                let table: Vec<usize> = (0..n).map(|i| (tp / n.pow(i as u32)) % n).collect();
                let Ok(before) = FibreState::new(&reps, &table, 0, UNLIMITED) else {
                    continue;
                };
                for e in 0..n {
                    let t = before.look_up(e, UNLIMITED).unwrap();
                    t.verify_round_trip(e, &before, UNLIMITED).unwrap();
                    count += 1;
                }
            }
        }
        // Bell partitions by block-size type:
        // 1*4^4 + 4*3^3 + 3*2^4 + 6*2^2 + 1 = 437 maps.
        assert_eq!(count, 437 * n);
    }
}

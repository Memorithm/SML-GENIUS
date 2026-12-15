//! R7y. Automatic family selection on a single query transcript.
use super::*;

pub struct LessonReport<'a> {
    pub decision: Decision<'a>,
    /// Selection labels consumed before adaptive selection, including probes.
    pub prefix_labels: usize,
    /// True if conjunction selection needed a new label beyond its prefix cap.
    /// This does not establish that the conjunction family is inconsistent.
    pub prefix_budget_exhausted: bool,
    /// Present after contradiction or an opt-in prefix budget handoff.
    pub expansion: Option<adaptive::Trace>,
}

struct Proposal {
    choice: Selection,
    counts: Counts,
    recall_labels: usize,
    prefix_labels: usize,
    prefix_budget_exhausted: bool,
    expansion: Option<adaptive::Trace>,
}

// A conjunction differs from every strict subproduct on at least
// one deletion of a required bit. Skip collisions and hidden inputs.
// The minimal positive point additionally tests sufficiency.
fn boundary_probes(
    minimal: bool,
    bank: &Bank,
    c: &Candidate,
    history: &[(u16, u8)],
    counts: &mut Counts,
) -> Vec<u16> {
    let pred = c.predicate();
    let mask = pred.product;
    let mut hints = Vec::new();
    if mask == 0 || pred.weights != 0 {
        return hints;
    }
    let inner = if c.guard.set { 0 } else { c.guard.bit };
    if minimal {
        hints.push(inner | mask);
    }
    let free = !(mask | c.guard.bit);
    let [i, j, _] = c.leaves;
    let distinct = |p: u16| bank.tables[i][usize::from(p)] != bank.tables[j][usize::from(p)];
    for bit in 0..16 {
        let flag = 1u16 << bit;
        let rest = mask & !flag;
        if rest == mask
            || history
                .iter()
                .any(|&(p, _)| !c.guard.outer(p) && p & mask == rest && distinct(p))
        {
            continue;
        }
        let mut extra = 0u16;
        loop {
            let p = inner | rest | extra;
            let [a, b] = p.to_be_bytes();
            counts.coordinates_inspected += 1;
            if !TRAIN.contains(&(a, b)) && !DEV.contains(&(a, b)) && distinct(p) {
                hints.push(p);
                break;
            }
            if extra == free {
                break;
            }
            extra = extra.wrapping_sub(free) & free;
        }
    }
    hints
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hints {
    None,
    #[cfg(test)]
    Deletions,
    Boundary,
    Affine,
    Balanced,
}

#[derive(Clone, Copy)]
struct Probing {
    limit: usize,
    hints: Hints,
}
const DEFAULT: Probing = Probing {
    limit: 8,
    hints: Hints::Boundary,
};
// Reserve the existing affine selection and challenge envelopes, without
// increasing the total label budget or tuning a new threshold on test seeds.
const BALANCED_PREFIX: usize = adaptive::TOTAL_LIMIT - LIMIT - adaptive::CHALLENGES;

impl<'a> Memory<'a> {
    fn contradicted(
        &self,
        c: &Candidate,
        history: &mut Vec<(u16, u8)>,
        counts: &mut Counts,
        mut label: impl FnMut(u16) -> u8,
        probing: Probing,
    ) -> bool {
        if probing.limit == 0 {
            return false;
        }
        let mut pool = candidates(None);
        counts.initial_systems += pool.len();
        let row_at = |p: u16| std::array::from_fn(|i| self.bank.tables[i][usize::from(p)]);
        for &(p, y) in history.iter() {
            let row = row_at(p);
            pool.retain(|other| other.leaf_outputs(p, &row).contains(&y));
        }
        let predicate = c.predicate();
        let end = adaptive::TOTAL_LIMIT.min(counts.labels + probing.limit);
        let hints = if probing.hints != Hints::None {
            boundary_probes(
                matches!(
                    probing.hints,
                    Hints::Boundary | Hints::Affine | Hints::Balanced
                ),
                self.bank,
                c,
                history,
                counts,
            )
        } else {
            Vec::new()
        };
        let permutation = (0..=u16::MAX).map(|n| n.wrapping_mul(22933).wrapping_add(0x05a3));
        for p in hints.into_iter().chain(permutation) {
            if counts.labels == end {
                break;
            }

            let [a, b] = p.to_be_bytes();
            if TRAIN.contains(&(a, b))
                || DEV.contains(&(a, b))
                || history.iter().any(|&(old, _)| old == p)
            {
                continue;
            }
            counts.coordinates_inspected += 1;
            let row = row_at(p);
            let predicted = row[c.leaves[predicate.region(a, b)]];
            if pool
                .iter()
                .all(|other| other.leaf_outputs(p, &row) == [predicted; 2])
            {
                continue;
            }
            let y = label(p);
            history.push((p, y));
            counts.labels += 1;
            if y != predicted {
                return true;
            }
            pool.retain(|other| other.leaf_outputs(p, &row).contains(&y));
        }
        if matches!(probing.hints, Hints::Affine | Hints::Balanced) && !pool.is_empty() {
            // Reconstruct affine equations from the transcript. A leaf
            // collision imposes no equation. Probe only real disagreements.
            for &(p, y) in history.iter() {
                let row = row_at(p);
                pool.retain_mut(|other| other.update(p, &row, y));
            }
            let end = adaptive::TOTAL_LIMIT.min(counts.labels + 16);
            for n in 0u16..4096 {
                if pool.is_empty() || counts.labels == end {
                    break;
                }
                let p = n.wrapping_mul(40503).wrapping_add(0x1234);
                let [a, b] = p.to_be_bytes();
                if TRAIN.contains(&(a, b))
                    || DEV.contains(&(a, b))
                    || history.iter().any(|&(old, _)| old == p)
                {
                    continue;
                }
                counts.coordinates_inspected += 1;
                let row = row_at(p);
                let predicted = row[c.leaves[predicate.region(a, b)]];
                if pool
                    .iter()
                    .all(|other| other.outputs(p, &row) == [predicted; 2])
                {
                    continue;
                }
                let y = label(p);
                history.push((p, y));
                counts.labels += 1;
                if y != predicted {
                    return true;
                }
                pool.retain_mut(|other| other.update(p, &row, y));
            }
        }
        false
    }

    pub(in super::super) fn study_discriminating(
        &mut self,
        overflow: &mut Self,
        reference: &[u8],
    ) -> Result<LessonReport<'a>> {
        self.run_mixed(
            Some(overflow),
            reference,
            Probing {
                hints: Hints::Affine,
                ..DEFAULT
            },
        )
    }

    pub(in super::super) fn study_balanced(
        &mut self,
        overflow: &mut Self,
        reference: &[u8],
    ) -> Result<LessonReport<'a>> {
        self.run_mixed(
            Some(overflow),
            reference,
            Probing {
                hints: Hints::Balanced,
                ..DEFAULT
            },
        )
    }

    fn propose_mixed(
        &self,
        seed: &[(u16, u8)],
        overflow: Option<&Self>,
        mut label: impl FnMut(u16) -> u8,
        probing: Probing,
    ) -> Proposal {
        let mut history = Vec::with_capacity(adaptive::TOTAL_LIMIT);
        history.extend_from_slice(seed);
        let mut counts = Counts {
            labels: seed.len(),
            coordinates_inspected: seed.len(),
            ..Counts::default()
        };
        let balanced = probing.hints == Hints::Balanced;
        let (mut choice, recall_labels, prefix_budget_exhausted) = self.propose(
            overflow,
            seed,
            |p| {
                let y = label(p);
                history.push((p, y));
                y
            },
            &mut counts,
            true,
            if balanced {
                BALANCED_PREFIX
            } else {
                adaptive::TOTAL_LIMIT
            },
        );
        if let Selection::Nominated(ref c) = choice {
            if self.contradicted(c, &mut history, &mut counts, &mut label, probing) {
                choice = Selection::Outside
            }
        }
        let prefix_labels = counts.labels;
        let handoff = balanced && prefix_budget_exhausted;
        let (choice, expansion, counts) = if matches!(choice, Selection::Outside) || handoff {
            let (mut choice, trace, counts) = adaptive::resume(self.bank, label, history, counts);
            // Exhausting the conjunction budget is not a refutation. Failure
            // in the adaptive family leaves that earlier uncertainty open.
            if handoff && matches!(choice, Selection::Outside) {
                choice = Selection::Unresolved;
            }
            (choice, Some(trace), counts)
        } else {
            (choice, None, counts)
        };
        Proposal {
            choice,
            counts,
            recall_labels,
            prefix_labels,
            prefix_budget_exhausted,
            expansion,
        }
    }

    /// Prefer a remembered rule or a new conjunction. On contradiction
    /// try affine, sparse pair/triple and full quadratic predicates.
    /// No task hint, retries after an exam, or implicit disk writes.
    pub fn study_mixed(&mut self, reference: &[u8]) -> Result<LessonReport<'a>> {
        self.run_mixed(None, reference, DEFAULT)
    }
    pub(in super::super) fn study_across(
        &mut self,
        overflow: &mut Self,
        reference: &[u8],
    ) -> Result<LessonReport<'a>> {
        self.run_mixed(Some(overflow), reference, DEFAULT)
    }

    fn run_mixed(
        &mut self,
        overflow: Option<&mut Self>,
        reference: &[u8],
        probing: Probing,
    ) -> Result<LessonReport<'a>> {
        if reference.len() != DOMAIN {
            return Err("R7y needs a complete byte-pair reference".into());
        }
        let p = self.propose_mixed(
            &[],
            overflow.as_deref(),
            |at| reference[usize::from(at)],
            probing,
        );
        self.complete_mixed(overflow, reference, p)
    }

    pub(in super::super) fn resume_mixed(
        &mut self,
        overflow: &mut Self,
        reference: &[u8],
        seed: &[(u16, u8)],
        label: impl FnMut(u16) -> u8,
    ) -> Result<LessonReport<'a>> {
        let p = self.propose_mixed(seed, Some(overflow), label, DEFAULT);
        self.complete_mixed(Some(overflow), reference, p)
    }

    /// Continue after novelty screening without requesting its answers again.
    /// The seed is included in the balanced prefix and total label budgets.
    pub(in super::super) fn resume_balanced(
        &mut self,
        overflow: &mut Self,
        reference: &[u8],
        seed: &[(u16, u8)],
        label: impl FnMut(u16) -> u8,
    ) -> Result<LessonReport<'a>> {
        let p = self.propose_mixed(
            seed,
            Some(overflow),
            label,
            Probing {
                hints: Hints::Balanced,
                ..DEFAULT
            },
        );
        self.complete_mixed(Some(overflow), reference, p)
    }

    fn complete_mixed(
        &mut self,
        overflow: Option<&mut Self>,
        reference: &[u8],
        p: Proposal,
    ) -> Result<LessonReport<'a>> {
        let decision = self.finish(overflow, reference, p.choice, p.counts, p.recall_labels)?;
        Ok(LessonReport {
            decision,
            prefix_labels: p.prefix_labels,
            prefix_budget_exhausted: p.prefix_budget_exhausted,
            expansion: p.expansion,
        })
    }
}

#[cfg(test)]
#[test]
fn affine_probe_transcript() {
    let bank = Bank {
        tables: (0u8..4)
            .map(|op| {
                (0..=u16::MAX)
                    .map(|p| {
                        if p >> 14 == u16::from(op.wrapping_sub(1)) {
                            op
                        } else {
                            0
                        }
                    })
                    .collect()
            })
            .collect(),
    };
    let mem = Memory::new(&bank);
    let mut seen = std::collections::BTreeSet::new();
    let report = mem.propose_mixed(
        &[],
        None,
        |p| {
            let [a, b] = p.to_be_bytes();
            assert!(!TRAIN.contains(&(a, b)) && !DEV.contains(&(a, b)));
            assert!(seen.insert(p));
            u8::from(a < 64 && b & 1 == 0 && (a & 27).count_ones() % 2 == 1)
        },
        Probing {
            hints: Hints::Affine,
            ..DEFAULT
        },
    );
    assert_eq!(report.counts.labels, seen.len());
    assert!(report.expansion.is_some());
    assert!(matches!(report.choice, Selection::Nominated(_)));
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod replay_tests;

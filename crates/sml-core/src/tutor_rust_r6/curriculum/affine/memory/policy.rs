//! R7x. One decision, one exam, no learning from examiner feedback.
use super::*;

pub mod mixed;

#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    Reused,
    Learned,
    Full,
    Outside,
    Unresolved,
    Refuted,
}

pub struct Decision<'a> {
    pub action: Action,
    pub recall_labels: usize,
    pub result: Report<'a>,
}

impl<'a> Memory<'a> {
    fn propose(
        &self,
        overflow: Option<&Self>,
        seed: &[(u16, u8)],
        mut label: impl FnMut(u16) -> u8,
        counts: &mut Counts,
        targeted: bool,
        conjunction_limit: usize,
    ) -> (Selection, usize, bool) {
        debug_assert!(seed.len() <= LIMIT);
        let mut history = seed.to_vec();
        let mut pool = self.pool(overflow);
        let initial = pool.len();
        for &(p, y) in seed {
            let row = std::array::from_fn(|i| self.bank.tables[i][usize::from(p)]);
            pool.retain_mut(|c| c.update(p, &row, y));
        }
        let prior = select(
            &self.bank.tables,
            pool,
            LIMIT,
            |p| {
                let y = label(p);
                history.push((p, y));
                y
            },
            counts,
        );
        counts.initial_systems = initial;
        let candidate = match prior {
            Selection::Unresolved => return (Selection::Unresolved, history.len(), false),
            Selection::Outside => None,
            Selection::Nominated(c) => Some(c),
        };
        let (choice, exhausted) = self.bank.challenge(
            candidate,
            &history,
            label,
            counts,
            targeted,
            conjunction_limit,
        );
        (choice, history.len(), exhausted)
    }

    /// Recall any stored predicate, or learn a new guarded conjunction.
    /// Full means a valid result could not be stored. No entry is evicted.
    pub fn study(&mut self, reference: &[u8]) -> Result<Decision<'a>> {
        self.run_lesson(reference, true)
    }

    fn run_lesson(&mut self, reference: &[u8], targeted: bool) -> Result<Decision<'a>> {
        if reference.len() != DOMAIN {
            return Err("R7x needs a complete byte-pair reference".into());
        }
        let mut counts = Counts::default();
        let (choice, recall_labels, _) = self.propose(
            None,
            &[],
            |p| reference[usize::from(p)],
            &mut counts,
            targeted,
            192,
        );
        self.finish(None, reference, choice, counts, recall_labels)
    }

    fn finish(
        &mut self,
        overflow: Option<&mut Self>,
        reference: &[u8],
        choice: Selection,
        counts: Counts,
        recall_labels: usize,
    ) -> Result<Decision<'a>> {
        let result = self.bank.examine(reference, choice, None, counts);
        let action = match &result.outcome {
            Outcome::Exact(skill)
                if self.contains(skill.predicate())
                    || overflow
                        .as_ref()
                        .is_some_and(|p| p.contains(skill.predicate())) =>
            {
                Action::Reused
            }
            Outcome::Exact(skill) => {
                let destination = if self.rule_count() < CAPACITY {
                    Some(self)
                } else {
                    overflow.filter(|p| p.rule_count() < CAPACITY)
                };
                if let Some(page) = destination {
                    page.remember(skill)?;
                    Action::Learned
                } else {
                    Action::Full
                }
            }
            Outcome::Outside => Action::Outside,
            Outcome::Unresolved => Action::Unresolved,
            Outcome::Refuted => Action::Refuted,
        };
        Ok(Decision {
            action,
            recall_labels,
            result,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::tests::{branches, verified_fixture};
    use super::*;

    #[test]
    fn stream() {
        let bank = verified_fixture();
        for shifted in [false, true] {
            let masks = if shifted {
                [0x8011u16, 0x3535, 0xc80f, 0x03b8, 0x7f37]
            } else {
                [0x0700u16, 0x0f00, 0x5554, 0xabfe, 0xfffe]
            };
            let lessons = masks.map(|mask| {
                branches(
                    |a, b| u16::from_be_bytes([a, b]) & mask == mask,
                    |_, b| if shifted { b & 64 == 0 } else { b & 1 != 0 },
                )
            });
            let mut memories = [Memory::new(&bank), Memory::new(&bank)];
            let mut stats = [[0usize; 7]; 2];
            let mut cold = 0;
            let order: Vec<_> = if shifted {
                (0..5)
                    .flat_map(|block| {
                        (0..6).flat_map(move |i| {
                            (0..=block).map(move |k| (k, ((block - k) * 6 + i) * 17 % 36))
                        })
                    })
                    .chain((0..5).flat_map(|k| ((5 - k) * 6..36).map(move |i| (k, i * 17 % 36))))
                    .collect()
            } else {
                (0..36).flat_map(|i| (0..5).map(move |k| (k, i))).collect()
            };
            assert_eq!(order.len(), 180);
            assert_eq!(
                order
                    .iter()
                    .collect::<std::collections::BTreeSet<_>>()
                    .len(),
                180
            );
            let mut added = [Vec::new(), Vec::new()];
            for (step, (k, i)) in order.into_iter().enumerate() {
                let t = &lessons[k][i];
                let fresh = bank.learn_conjunction(t).unwrap();
                assert!(matches!(fresh.outcome, Outcome::Exact(_)));
                cold += fresh.counts.labels;

                for (n, memory) in memories.iter_mut().enumerate() {
                    let r = memory.run_lesson(t, n == 1).unwrap();
                    let c = r.result.counts;
                    assert!(c.labels <= 192 && r.recall_labels <= LIMIT);
                    assert!(matches!(r.action, Action::Learned | Action::Reused));
                    let learned = r.action == Action::Learned;
                    if learned {
                        added[n].push(step);
                    }
                    if !shifted && step == 4 {
                        // Different generating masks can agree on every output.
                        let Outcome::Exact(skill) = &r.result.outcome else {
                            panic!()
                        };
                        assert_ne!(skill.predicate().product_mask(), masks[k]);
                    }
                    assert_eq!(c.exam_comparisons, DOMAIN);
                    let s = &mut stats[n];
                    s[usize::from(!learned)] += 1;
                    s[2] += c.labels;
                    s[3] = s[3].max(c.labels);
                    s[4] += r.recall_labels;
                    s[5] += c.exam_comparisons;
                    s[6] += usize::from(learned) * c.labels;
                    if step % 24 == 23 {
                        let (data, pin) = memory.snapshot();
                        *memory = Memory::restore(&bank, &data, pin).unwrap();
                    }
                }
            }
            println!("shifted={shifted} cold={cold} {stats:?}");
            let expected = if shifted {
                vec![0, 7, 20, 39, 64]
            } else {
                vec![0, 1, 2, 3, 19]
            };
            assert_eq!(added[0], expected);
            assert_eq!(added[1], expected);
            if shifted {
                assert_eq!(cold, 5502);
                assert_eq!(
                    stats,
                    [
                        [5, 175, 4485, 80, 887, 180 * DOMAIN, 152],
                        [5, 175, 3188, 44, 887, 180 * DOMAIN, 152]
                    ]
                );
            } else {
                assert_eq!(cold, 7131);
                assert_eq!(
                    stats,
                    [
                        [5, 175, 5441, 83, 997, 180 * DOMAIN, 163],
                        [5, 175, 4128, 83, 997, 180 * DOMAIN, 162]
                    ]
                );
            }
            assert_eq!(memories[0].snapshot(), memories[1].snapshot());
        }
    }

    #[test]
    fn no_retries_or_unverified_insertions() {
        use super::super::super::tests::domain;
        let bank = Bank {
            tables: (0..4).map(|i| vec![i; DOMAIN]).collect(),
        };
        let mut memory = Memory::new(&bank);
        let known = domain(|a, b| if b & 1 != 0 { 3 } else { u8::from(a & 7 == 7) });
        assert_eq!(memory.study(&known).unwrap().action, Action::Learned);
        let before = memory.snapshot();
        assert!(memory.study(&known[1..]).is_err());
        let outside = memory.study(&vec![255; DOMAIN]).unwrap();
        assert_eq!(outside.action, Action::Outside);
        assert_eq!(outside.result.counts.exam_comparisons, 0);
        let novel = domain(|a, b| {
            if b & 1 != 0 {
                3
            } else {
                u8::from(a & 15 == 15)
            }
        });
        for original in [&known, &novel] {
            let mut seen = std::collections::BTreeSet::new();
            let mut counts = Counts::default();
            let (choice, _, _) = memory.propose(
                None,
                &[],
                |p| {
                    let [a, b] = p.to_be_bytes();
                    assert!(!TRAIN.contains(&(a, b)) && !DEV.contains(&(a, b)));
                    assert!(seen.insert(p));
                    original[usize::from(p)]
                },
                &mut counts,
                true,
                192,
            );
            assert!(matches!(choice, Selection::Nominated(_)));
            assert_eq!(counts.labels, seen.len());
            assert_eq!(counts.exam_comparisons, 0);
            let mut corrupt = original.clone();
            corrupt[0] = 255;
            let bad = memory.study(&corrupt).unwrap();
            assert_eq!(bad.action, Action::Refuted);
            assert_eq!(bad.result.counts.labels, seen.len());
            assert_eq!(bad.result.counts.exam_comparisons, 1);
            assert_eq!(memory.snapshot(), before);
        }
        assert_eq!(memory.study(&novel).unwrap().action, Action::Learned);
        assert_eq!(memory.study(&known).unwrap().action, Action::Reused);
        assert_eq!(memory.rule_count(), 2);
    }

    #[test]
    fn ambiguity_and_full_memory_preserve_prior_rules() {
        use super::super::super::tests::domain;
        let mut tables = vec![vec![0; DOMAIN]; TASKS];
        tables[1][0] = 1;
        let ambiguous = Bank { tables };
        let mut empty = Memory::new(&ambiguous);
        let r = empty.study(&vec![0; DOMAIN]).unwrap();
        assert_eq!(r.action, Action::Unresolved);
        assert_eq!(r.result.counts.exam_comparisons, 0);
        assert_eq!(empty.rule_count(), 0);

        let bank = Bank {
            tables: (0..4).map(|i| vec![i; DOMAIN]).collect(),
        };
        let mut memory = Memory::new(&bank);
        let target = |mask| {
            domain(|a, b| {
                if b & 1 != 0 {
                    3
                } else {
                    u8::from(a & mask == mask)
                }
            })
        };
        for mask in (0u8..=255).filter(|m| m.count_ones() >= 3).take(CAPACITY) {
            let Outcome::Exact(skill) = bank.learn_conjunction(&target(mask)).unwrap().outcome
            else {
                panic!()
            };
            memory.remember(&skill).unwrap();
        }
        let before = memory.snapshot();
        let full = memory.study(&target(255)).unwrap();
        assert_eq!(full.action, Action::Full);
        assert!(matches!(full.result.outcome, Outcome::Exact(_)));
        assert_eq!(memory.study(&target(7)).unwrap().action, Action::Reused);
        assert_eq!(memory.snapshot(), before);
    }
}

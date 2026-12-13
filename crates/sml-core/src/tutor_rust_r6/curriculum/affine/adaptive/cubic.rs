//! R7u. After affine failure, compete one triple against one pair.
//! No feedback from the final exam. No full cubic feature matrix.
use super::*;

const MAX_ASSIGNMENTS: usize = 32;

impl<Q: FnMut(u16) -> u8> Lesson<'_, Q> {
    pub(super) fn add_triples(&mut self, pool: &mut Vec<Candidate>) -> bool {
        // Quadratic consistency is not a necessary condition for a cubic
        // target. Screen only by guard and possible operation outputs.
        let mut assignments = candidates(None);
        self.counts.initial_systems += assignments.len();
        assignments.retain(|c| {
            let [i, j, k] = c.leaves;
            self.history.iter().all(|&(p, y)| {
                let at = usize::from(p);
                if c.guard.outer(p) {
                    self.bank.tables[k][at] == y
                } else {
                    self.bank.tables[i][at] == y || self.bank.tables[j][at] == y
                }
            })
        });
        if assignments.len() > MAX_ASSIGNMENTS {
            return false;
        }
        for c in assignments {
            for high in 2..16 {
                for mid in 1..high {
                    for low in 0..mid {
                        let product = (1 << high) | (1 << mid) | (1 << low);
                        if product & c.guard.bit != 0 {
                            continue;
                        }
                        self.counts.initial_systems += 1;
                        let mut trial = Candidate {
                            guard: c.guard,
                            leaves: c.leaves,
                            product,
                            system: System::default(),
                        };
                        if self.consistent(&mut trial) {
                            pool.push(trial);
                        }
                    }
                }
            }
        }
        true
    }
}

impl Bank {
    /// Allow a single cubic product on an affine background in the sparse
    /// stage. The full fallback remains quadratic. A missing single stage
    /// after affine failure indicates the assignment cap was exceeded.
    pub fn learn_sparse_cubic(&self, reference: &[u8]) -> Result<AdaptiveReport<'_>> {
        if reference.len() != DOMAIN {
            return Err("R7u needs a complete byte-pair reference".into());
        }
        let mut lesson = Lesson::new(self, |p| reference[usize::from(p)]);
        lesson.cubic = true;
        let (choice, trace, counts) = lesson.choose();
        Ok(AdaptiveReport {
            trace,
            result: self.examine(reference, choice, None, counts),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::tests::{branches, domain, verified_fixture};
    use super::*;

    #[test]
    fn cubic_panels() {
        let bank = verified_fixture();
        for (name, targets, mask) in [
            (
                "original",
                branches(|a, _| a & 7 == 7, |_, b| b & 1 != 0),
                0x0700,
            ),
            (
                "shifted",
                branches(
                    |a, b| (a & 0x81 == 0x81 && b & 4 != 0) ^ ((a ^ b) & 16 != 0),
                    |_, b| b & 64 == 0,
                ),
                0x8104,
            ),
            ("pair", branches(|a, _| a & 3 == 3, |_, b| b & 1 != 0), 0),
            (
                "mixed",
                branches(
                    |a, b| ((a & 8 != 0) && (b & 2 != 0)) ^ (a & 0x81 == 0x81) ^ (b & 32 != 0),
                    |_, b| b & 64 == 0,
                ),
                0,
            ),
            (
                "quartic",
                branches(|a, _| a & 15 == 15, |_, b| b & 1 != 0),
                0,
            ),
        ] {
            let mut stats = [0usize; 7];
            let mut prior = None;
            for t in targets {
                let r = bank.learn_sparse_cubic(&t).unwrap();
                let c = r.result.counts;
                stats[3] += c.labels;
                stats[4] = stats[4].max(c.labels);
                stats[5] = stats[5].max(c.initial_systems);
                assert!(c.labels <= TOTAL_LIMIT);
                match r.result.outcome {
                    Outcome::Exact(skill) => {
                        assert_eq!(skill.predicate().triple_mask(), mask);
                        assert_eq!(c.exam_comparisons, DOMAIN);
                        stats[0] += 1;
                        if let Some(cache) = &prior {
                            let bound = bank.rebind(cache, &t).unwrap();
                            let Outcome::Exact(skill) = bound.outcome else {
                                panic!("transfer")
                            };
                            assert_eq!(domain(|a, b| skill.predict(a, b)), t);
                            stats[6] += bound.counts.labels;
                        } else {
                            prior = Some(skill.predicate().prepare());
                        }
                    }
                    Outcome::Refuted => stats[1] += 1,
                    _ => stats[2] += 1,
                }
            }
            println!("{name} {stats:?}");
            let expected = match name {
                "original" => [36, 0, 0, 1680, 52, 2864, 117],
                "shifted" => [36, 0, 0, 1624, 50, 2864, 105],
                "pair" => [36, 0, 0, 1508, 43, 2864, 105],
                "mixed" => [36, 0, 0, 4560, 137, 3984, 105],
                "quartic" => [0, 36, 0, 5040, 143, 3844, 0],
                _ => unreachable!(),
            };
            assert_eq!(stats, expected);
        }
    }

    fn toy() -> Bank {
        Bank {
            tables: (0..4).map(|i| vec![i; DOMAIN]).collect(),
        }
    }

    #[test]
    fn limited_search_and_blind_exam() {
        let bank = toy();
        let mut empty = Lesson::new(&bank, |_| panic!());
        let mut pool = Vec::new();
        assert!(!empty.add_triples(&mut pool));
        assert!(pool.is_empty());
        assert_eq!(empty.counts.initial_systems, 768);
        assert!(bank.learn_sparse_cubic(&[]).is_err());
        let mut target = domain(|a, b| if b & 1 != 0 { 3 } else { u8::from(a & 7 == 7) });
        let mut seen = std::collections::BTreeSet::new();
        let mut lesson = Lesson::new(&bank, |p| {
            let [a, b] = p.to_be_bytes();
            assert!(!TRAIN.contains(&(a, b)) && !DEV.contains(&(a, b)));
            assert!(seen.insert(p));
            target[usize::from(p)]
        });
        lesson.cubic = true;
        let (choice, _, counts) = lesson.choose();
        assert_eq!(counts.labels, seen.len());
        assert_eq!(counts.exam_comparisons, 0);
        assert!(matches!(
            bank.examine(&target, choice, None, counts).outcome,
            Outcome::Exact(_)
        ));
        let (a, b) = TRAIN[0];
        let at = usize::from(u16::from_be_bytes([a, b]));
        target[at] = 255;
        let result = bank.learn_sparse_cubic(&target).unwrap().result;
        assert!(matches!(result.outcome, Outcome::Refuted));
        assert_eq!(result.counts.exam_comparisons, at + 1);
        assert_eq!(result.counts.labels, seen.len());
    }

    #[test]
    #[ignore = "R7u all triple positions, constant leaves and fixed guard"]
    fn triple_positions() {
        let bank = toy();
        for (guard, outer) in [(1u16, true), (0x4000, false)] {
            let mut stats = [0usize; 5];
            let mut control = [0usize; 3];
            for triple in (1u16..=u16::MAX).filter(|x| x & guard == 0 && x.count_ones() == 3) {
                let t = domain(|a, b| {
                    let p = u16::from_be_bytes([a, b]);
                    if (p & guard != 0) == outer {
                        3
                    } else {
                        u8::from(p & triple == triple)
                    }
                });
                if outer {
                    let mut lesson = Lesson::new(&bank, |p| t[usize::from(p)]);
                    lesson.cubic = true;
                    lesson.dense_checks = false;
                    let (choice, _, counts) = lesson.choose();
                    let baseline = bank.examine(&t, choice, None, counts);
                    control[0] += usize::from(matches!(baseline.outcome, Outcome::Exact(_)));
                    control[1] += usize::from(matches!(baseline.outcome, Outcome::Refuted));
                    control[2] += baseline.counts.labels;
                }
                let r = bank.learn_sparse_cubic(&t).unwrap();
                stats[3] += r.result.counts.labels;
                stats[4] = stats[4].max(r.result.counts.labels);
                match r.result.outcome {
                    Outcome::Exact(skill) => {
                        assert_eq!(skill.predicate().triple_mask(), triple);
                        stats[0] += 1;
                    }
                    Outcome::Refuted => stats[1] += 1,
                    _ => stats[2] += 1,
                }
            }
            println!("positions {guard} {stats:?}");
            if outer {
                assert_eq!(control, [436, 19, 21622]);
                assert_eq!(stats, [455, 0, 0, 21563, 68]);
            } else {
                assert_eq!(stats, [455, 0, 0, 20955, 63]);
            }
        }
    }
}

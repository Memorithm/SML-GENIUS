//! R7v. Infer one positive conjunction of unknown degree (3..=15).
use super::*;

struct Family {
    guard: Guard,
    leaves: [usize; 3],
    upper: u16,
    negatives: Vec<u16>,
}

impl Family {
    // All feasible masks are subsets of upper. A negative p excludes
    // every subset of p. Feasibility is monotone under adding bits.
    fn feasible(&self, mask: u16) -> bool {
        mask.count_ones() >= 3 && self.negatives.iter().all(|n| mask & !n != 0)
    }
    fn votes(&self, p: u16, row: &[u8; TASKS]) -> [u8; 2] {
        let [i, j, k] = self.leaves;
        if self.guard.outer(p) {
            return [row[k]; 2];
        }
        if self.upper & !p == 0 {
            return [row[j]; 2];
        }
        if row[i] != row[j] && self.feasible(self.upper & p) {
            [row[i], row[j]]
        } else {
            [row[i]; 2]
        }
    }
    fn observe(&mut self, p: u16, row: &[u8; TASKS], y: u8) -> bool {
        let [i, j, k] = self.leaves;
        if self.guard.outer(p) {
            return row[k] == y;
        }
        match (row[i] == y, row[j] == y) {
            (false, false) => false,
            (true, true) => true,
            (false, true) => {
                self.upper &= p;
                self.feasible(self.upper)
            }
            (true, false) => {
                self.negatives.push(p);
                self.upper & !p != 0
            }
        }
    }
}

fn families() -> Vec<Family> {
    let mut pool = Vec::new();
    for bit in 0..16 {
        for set in [false, true] {
            let guard = Guard { bit: 1 << bit, set };
            for i in 0..TASKS {
                for j in 0..TASKS {
                    if i == j {
                        continue;
                    }
                    for k in 0..TASKS {
                        pool.push(Family {
                            guard,
                            leaves: [i, j, k],
                            upper: !guard.bit,
                            negatives: Vec::new(),
                        });
                    }
                }
            }
        }
    }
    pool
}

fn coordinates() -> impl Iterator<Item = u16> {
    let singles = (0..16).map(|i| !(1u16 << i));
    let pairs = (1..16).flat_map(|i| (0..i).map(move |j| !((1u16 << i) | (1 << j))));
    let rest = (0..=u16::MAX)
        .map(|n| n.wrapping_mul(40503).wrapping_add(0x1234))
        .filter(|p| p.count_zeros() > 2);
    rest.clone()
        .take(16)
        .chain(std::iter::once(u16::MAX))
        .chain(singles)
        .chain(pairs)
        .chain(rest.skip(16))
}

impl Predicate {
    /// Mask of the single product of degree at least three, if present.
    pub fn product_mask(self) -> u16 {
        self.product
    }
}

fn unanimous(pool: &[Family], prior: Option<&Candidate>, p: u16, row: &[u8; TASKS]) -> bool {
    let first = pool[0].votes(p, row)[0];
    prior.is_none_or(|c| c.outputs(p, row) == [first; 2])
        && pool.iter().all(|f| f.votes(p, row) == [first; 2])
}

// For a single AND, a positive at its mask excludes extra terms.
// A negative with only bit i missing proves i necessary. These are
// ordering hints only: collisions and alternate guards still compete.
fn probes(candidate: Option<&Candidate>) -> Vec<u16> {
    let Some(c) = candidate else {
        return Vec::new();
    };
    let pred = c.predicate();
    if pred.product == 0 || pred.weights != 0 {
        return Vec::new();
    }
    let inner = if pred.guard.set { 0 } else { pred.guard.bit };
    let mut points = vec![pred.product | inner];
    for bit in 0..16 {
        let flag = 1u16 << bit;
        if pred.product & flag != 0 {
            points.push((!pred.guard.bit & !flag) | inner);
        }
    }
    points
}

impl Bank {
    fn select_conjunction(
        &self,
        mut label: impl FnMut(u16) -> u8,
        counts: &mut Counts,
    ) -> Selection {
        self.challenge(None, &[], &mut label, counts, false, 192).0
    }

    // R7x. A remembered nomination is a fixed function. Reopen the
    // conjunction family using the same transcript and remaining budget.
    // The boolean is true only when a new permitted query exceeds `limit`,
    // not when disagreement is confined to the withheld points.
    pub(super) fn challenge(
        &self,
        mut prior: Option<Candidate>,
        history: &[(u16, u8)],
        mut label: impl FnMut(u16) -> u8,
        counts: &mut Counts,
        targeted: bool,
        limit: usize,
    ) -> (Selection, bool) {
        let mut pool = families();
        counts.initial_systems += pool.len();
        for &(p, y) in history {
            let row = std::array::from_fn(|i| self.tables[i][usize::from(p)]);
            pool.retain_mut(|f| f.observe(p, &row, y));
        }
        if pool.is_empty() {
            return (
                prior.map_or(Selection::Outside, Selection::Nominated),
                false,
            );
        }

        let mut withheld = Vec::new();
        let hints = if targeted {
            probes(prior.as_ref())
        } else {
            Vec::new()
        };
        for p in hints
            .iter()
            .copied()
            .chain(coordinates().filter(|p| !hints.contains(p)))
        {
            let [a, b] = p.to_be_bytes();
            if TRAIN.contains(&(a, b)) || DEV.contains(&(a, b)) {
                withheld.push(p);
                continue;
            }
            counts.coordinates_inspected += 1;
            let row = std::array::from_fn(|i| self.tables[i][usize::from(p)]);
            if row == [row[0]; TASKS] {
                continue;
            }
            if unanimous(&pool, prior.as_ref(), p, &row) {
                continue;
            }
            if counts.labels >= limit {
                return (Selection::Unresolved, true);
            }
            counts.labels += 1;
            let y = label(p);
            if prior.as_ref().is_some_and(|c| c.outputs(p, &row) != [y; 2]) {
                prior = None
            }
            pool.retain_mut(|f| f.observe(p, &row, y));
            // The mask is unique when every one-bit removal fails.
            if let [f] = pool.as_slice() {
                if prior.as_ref().is_none_or(|c| {
                    c.guard == f.guard
                        && c.leaves == f.leaves
                        && c.product == f.upper
                        && c.predicate().weights == 0
                }) && (0..16)
                    .all(|i| f.upper & (1 << i) == 0 || !f.feasible(f.upper & !(1 << i)))
                {
                    break;
                }
            }
            if pool.is_empty() {
                return (
                    prior.map_or(Selection::Outside, Selection::Nominated),
                    false,
                );
            }
        }
        for p in withheld {
            counts.coordinates_inspected += 1;
            let row = std::array::from_fn(|i| self.tables[i][usize::from(p)]);
            if row == [row[0]; TASKS] {
                continue;
            }
            if !unanimous(&pool, prior.as_ref(), p, &row) {
                return (Selection::Unresolved, false);
            }
        }
        if let Some(c) = prior {
            return (Selection::Nominated(c), false);
        }
        let f = &pool[0];
        (
            Selection::Nominated(Candidate {
                guard: f.guard,
                leaves: f.leaves,
                product: f.upper,
                system: System::default(),
            }),
            false,
        )
    }
    /// Search only the guarded conjunction family. No affine background.
    pub fn learn_conjunction(&self, reference: &[u8]) -> Result<Report<'_>> {
        if reference.len() != DOMAIN {
            return Err("R7v needs a complete byte-pair reference".into());
        }
        let mut counts = Counts::default();
        let choice = self.select_conjunction(|p| reference[usize::from(p)], &mut counts);
        Ok(self.examine(reference, choice, None, counts))
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{branches, verified_fixture};
    use super::*;
    #[test]
    fn degrees() {
        let bank = verified_fixture();
        for mask in [0xf00u16, 0x5554, 0xabfe, 0xfffe, 0x700] {
            let mut stats = [0usize; 6];
            let mut prior = None;
            for t in branches(
                |a, b| u16::from_be_bytes([a, b]) & mask == mask,
                |_, b| b & 1 != 0,
            ) {
                let r = bank.learn_conjunction(&t).unwrap();
                stats[3] += r.counts.labels;
                stats[4] = stats[4].max(r.counts.labels);
                match r.outcome {
                    Outcome::Exact(skill) => {
                        stats[0] += 1;
                        if let Some(cache) = &prior {
                            let bound = bank.rebind(cache, &t).unwrap();
                            if matches!(bound.outcome, Outcome::Exact(_)) {
                                stats[5] += 1
                            }
                        } else {
                            let predicate = skill.predicate();
                            let decoded = Predicate::from_record(&predicate.to_record()).unwrap();
                            assert_eq!(decoded, predicate);
                            prior = Some(decoded.prepare());
                        }
                    }
                    Outcome::Unresolved => stats[1] += 1,
                    _ => stats[2] += 1,
                }
            }
            println!("{mask:x} {stats:?}");
            let (total, peak) = match mask {
                0xf00 => (1398, 52),
                0x5554 => (1326, 50),
                0xabfe => (1584, 68),
                0xfffe => (1788, 81),
                0x700 => (1035, 45),
                _ => unreachable!(),
            };
            assert_eq!(stats, [36, 0, 0, total, peak, 35]);
        }
    }
    #[test]
    fn symbolic_votes_match_enumeration() {
        let row = [0, 1, 2, 3];
        let masks: Vec<_> = (0u16..64).filter(|m| m.count_ones() >= 3).collect();
        for &hidden in &masks {
            let mut possible = masks.clone();
            let mut f = Family {
                guard: Guard { bit: 64, set: true },
                leaves: [0, 1, 2],
                upper: 63,
                negatives: Vec::new(),
            };
            for n in 0..64 {
                for p in 0..64 {
                    let votes = f.votes(p, &row);
                    for y in [0, 1] {
                        assert_eq!(
                            votes.contains(&y),
                            possible.iter().any(|m| u8::from(m & p == *m) == y)
                        );
                    }
                }
                let p = (n * 29 + 17) % 64;
                let y = u8::from(hidden & p == hidden);
                assert!(f.observe(p, &row, y));
                possible.retain(|m| u8::from(m & p == *m) == y);
            }
            assert_eq!(possible, [hidden]);
            assert_eq!(f.upper, hidden);
        }
    }

    #[test]
    fn reversed_guard_all_degrees_and_hidden_error() {
        use super::super::tests::domain;
        let bank = Bank {
            tables: (0..4).map(|i| vec![i; DOMAIN]).collect(),
        };
        assert!(bank.learn_conjunction(&[]).is_err());
        let mut order: Vec<_> = coordinates().collect();
        order.sort_unstable();
        assert!(order.into_iter().eq(0..=u16::MAX));
        for degree in 3..=15 {
            let mask = (1u16 << degree) - 1;
            let mut t = domain(|a, b| {
                if a & 128 == 0 {
                    3
                } else {
                    u8::from(u16::from_be_bytes([a, b]) & mask == mask)
                }
            });
            let mut seen = std::collections::BTreeSet::new();
            let mut counts = Counts::default();
            let choice = bank.select_conjunction(
                |p| {
                    let [a, b] = p.to_be_bytes();
                    assert!(!TRAIN.contains(&(a, b)) && !DEV.contains(&(a, b)));
                    assert!(seen.insert(p));
                    t[usize::from(p)]
                },
                &mut counts,
            );
            assert_eq!(counts.labels, seen.len());
            assert!(counts.labels <= 192);
            let Outcome::Exact(skill) = bank.examine(&t, choice, None, counts).outcome else {
                panic!("degree {degree}")
            };
            assert_eq!(skill.predicate().product_mask(), mask);
            t[0] = 255;
            let bad = bank.learn_conjunction(&t).unwrap();
            assert!(matches!(bad.outcome, Outcome::Refuted));
            assert_eq!(bad.counts.labels, seen.len());
            assert_eq!(bad.counts.exam_comparisons, 1);
        }
        let no = bank.learn_conjunction(&vec![255; DOMAIN]).unwrap();
        assert!(matches!(no.outcome, Outcome::Outside));
        assert_eq!(no.counts.exam_comparisons, 0);
    }

    #[test]
    fn ambiguity_only_on_hidden_point_abstains() {
        let mut tables = vec![vec![0; DOMAIN]; TASKS];
        tables[1][0] = 1;
        let bank = Bank { tables };
        let r = bank.learn_conjunction(&vec![0; DOMAIN]).unwrap();
        assert!(matches!(r.outcome, Outcome::Unresolved));
        assert_eq!((r.counts.labels, r.counts.exam_comparisons), (0, 0));
    }
}

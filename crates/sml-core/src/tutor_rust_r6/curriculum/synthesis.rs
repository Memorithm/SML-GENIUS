//! R7q: bounded counterexample-guided synthesis over verified R6 operations.
//! Offline, full-reference diagnostic. No update to any admitted memory.
use super::{observation_coordinates, verified_tables, Result, TASKS};

const DOMAIN: usize = 1 << 16;
const SEEDS: usize = 8;
const TESTS: usize = 17;

// Tests 0..15 read one bit of the packed input (b first), 16 compares a and b.
fn test(index: usize, p: usize) -> bool {
    if index == 16 {
        (p >> 8) < (p & 255)
    } else {
        p & (1 << index) != 0
    }
}

const MAX_NODES: usize = 4;

#[derive(Debug)]
enum Tree {
    Leaf(usize),
    Split(usize, Box<[Tree; 2]>),
}

impl Tree {
    fn select(&self, p: usize) -> usize {
        match self {
            Self::Leaf(i) => *i,
            Self::Split(i, children) => children[usize::from(test(*i, p))].select(p),
        }
    }

    fn nodes(&self) -> usize {
        match self {
            Self::Leaf(_) => 0,
            Self::Split(_, children) => 1 + children[0].nodes() + children[1].nodes(),
        }
    }
}

/// Each bit is one observation. The learner sees compatible leaves and input
/// predicates only. A compatible leaf need not be unique.
#[derive(Default)]
struct Evidence {
    used: u64,
    matches: [u64; TASKS],
    truth: [u64; TESTS],
}

impl Evidence {
    fn add(&mut self, p: usize, label: u8, bank: &Bank) {
        let bit = 1u64 << self.used.count_ones();
        self.used |= bit;
        for (i, mask) in self.matches.iter_mut().enumerate() {
            if bank.tables[i][p] == label {
                *mask |= bit;
            }
        }
        for (i, mask) in self.truth.iter_mut().enumerate() {
            if test(i, p) {
                *mask |= bit;
            }
        }
    }

    fn fit(&self, nodes: usize) -> Option<Tree> {
        if self.matches.iter().fold(0, |acc, &m| acc | m) != self.used {
            return None;
        }
        let mut failed = std::collections::BTreeMap::new();
        (0..=nodes).find_map(|n| self.solve(self.used, n, &mut failed))
    }

    // Children receive disjoint examples. Enumerate every split and division
    // of the remaining budget. A failure at n excludes every smaller budget
    // for this subset, but the cache expires as soon as evidence changes.
    fn solve(
        &self,
        subset: u64,
        budget: usize,
        failed: &mut std::collections::BTreeMap<u64, usize>,
    ) -> Option<Tree> {
        if let Some(i) = self.matches.iter().position(|m| subset & !m == 0) {
            return Some(Tree::Leaf(i));
        }
        if budget == 0 || failed.get(&subset).is_some_and(|&n| n >= budget) {
            return None;
        }
        for (index, &mask) in self.truth.iter().enumerate() {
            let yes = subset & mask;
            let no = subset & !mask;
            if yes == 0 || no == 0 {
                continue;
            }
            for left in 0..budget {
                if let Some(a) = self.solve(no, left, failed) {
                    if let Some(b) = self.solve(yes, budget - left - 1, failed) {
                        return Some(Tree::Split(index, Box::new([a, b])));
                    }
                }
            }
        }
        failed.insert(subset, budget);
        None
    }
}

/// Immutable tables restored and checked by the existing R7g verifier.
pub struct Bank {
    tables: Vec<Vec<u8>>,
}

/// A routing program tied to the bank against which it was examined.
pub struct Router<'a> {
    bank: &'a Bank,
    tree: Tree,
}

impl Router<'_> {
    fn at(&self, p: usize) -> u8 {
        self.bank.tables[self.tree.select(p)][p]
    }

    /// Total number of internal tests, counting both sides of each split.
    pub fn nodes(&self) -> usize {
        self.tree.nodes()
    }

    pub fn predict(&self, a: u8, b: u8) -> u8 {
        self.at(usize::from(u16::from_be_bytes([a, b])))
    }
}

pub enum Outcome<'a> {
    /// Equality on every byte pair, relative to the supplied reference.
    Exact(Router<'a>),
    /// No tree in the specified grammar agrees with the accumulated labels.
    Inconsistent,
    /// The last candidate failed when all available evidence slots were occupied.
    Limit,
}

pub struct Report<'a> {
    pub outcome: Outcome<'a>,
    /// Includes the eight seeds. Counts only labels forwarded to the learner.
    pub labels: usize,
    /// All reference comparisons, including failed exams and the last pass.
    pub comparisons: usize,
}

impl Bank {
    pub fn restore(r2: &str, r3: &str, r6: &str, banks: [&str; 3]) -> Result<Self> {
        let mut tables = verified_tables(r2, r3, r6, banks)?;
        tables.truncate(TASKS);
        Ok(Self { tables })
    }

    /// Synthesize a tree with at most four internal nodes. The independent
    /// examiner needs a complete reference indexed by (a << 8) | b.
    pub fn reconstruct(&self, reference: &[u8]) -> Result<Report<'_>> {
        self.run(reference, MAX_NODES, u64::BITS as usize)
    }

    fn run(&self, reference: &[u8], nodes: usize, limit: usize) -> Result<Report<'_>> {
        if reference.len() != DOMAIN {
            return Err("R7q requires exactly 65536 reference bytes".into());
        }
        assert!((SEEDS..=64).contains(&limit));
        let mut evidence = Evidence::default();
        for p in observation_coordinates().into_iter().take(SEEDS) {
            evidence.add(p, reference[p], self);
        }
        let mut comparisons = 0;
        let outcome = loop {
            let Some(tree) = evidence.fit(nodes) else {
                break Outcome::Inconsistent;
            };
            let candidate = Router { bank: self, tree };
            let mismatch = reference.iter().enumerate().find(|&(p, &y)| {
                comparisons += 1;
                candidate.at(p) != y
            });
            let Some((p, &label)) = mismatch else {
                break Outcome::Exact(candidate);
            };
            if evidence.used.count_ones() as usize == limit {
                break Outcome::Limit;
            }
            evidence.add(p, label, self);
        };
        Ok(Report {
            outcome,
            labels: evidence.used.count_ones() as usize,
            comparisons,
        })
    }
}

#[cfg(test)]
mod tests;

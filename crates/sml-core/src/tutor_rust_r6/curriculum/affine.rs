//! R7s. Learn a guarded affine predicate with membership queries only.
//! R7t adds an opt-in quadratic extension in the adaptive module.
//! The selector never receives the final examiner's table or counterexamples.
use super::{verified_tables, Result, DEV, TASKS, TRAIN};

pub mod adaptive;
mod conjunction;
pub mod memory;
mod record;

const DOMAIN: usize = 1 << 16;
const LIMIT: usize = 64;
const BIAS: u128 = 1 << 16;
const LINEAR: usize = 17;
const QUADRATIC: usize = LINEAR + 15 * 14 / 2;
const RHS: u128 = 1 << 127;

struct System {
    // Each nonzero row has its lowest set coefficient at its array index.
    rows: Vec<u128>,
    rank: usize,
}

impl Default for System {
    fn default() -> Self {
        Self::new(LINEAR)
    }
}

impl System {
    fn new(width: usize) -> Self {
        Self {
            rows: vec![0; width],
            rank: 0,
        }
    }

    fn complete(&self) -> bool {
        // The guard coefficient stays zero in both feature spaces.
        self.rank + 1 == self.rows.len()
    }

    fn reduce(&self, mut row: u128) -> u128 {
        while row & (RHS - 1) != 0 {
            let pivot = self.rows[row.trailing_zeros() as usize];
            if pivot == 0 {
                break;
            }
            row ^= pivot;
        }
        row
    }

    fn observe(&mut self, features: u128, yes: bool) -> bool {
        let row = self.reduce(features | if yes { RHS } else { 0 });
        if row & (RHS - 1) == 0 {
            return row == 0;
        }
        self.rows[row.trailing_zeros() as usize] = row;
        self.rank += 1;
        true
    }

    // A nonzero residual has a free variable, so both answers are possible.
    fn forced(&self, features: u128) -> Option<bool> {
        match self.reduce(features) {
            0 => Some(false),
            RHS => Some(true),
            _ => None,
        }
    }

    fn solution(&self) -> u128 {
        let mut bits = 0u128;
        for (i, &row) in self.rows.iter().enumerate().rev() {
            if (row & bits).count_ones() % 2 != u32::from(row & RHS != 0) {
                bits |= 1 << i;
            }
        }
        bits
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Guard {
    bit: u16,
    set: bool,
}

impl Guard {
    fn outer(self, p: u16) -> bool {
        (p & self.bit != 0) == self.set
    }

    // The guard bit is constant within the inner branch. Absorb it into bias.
    fn features(self, p: u16, quadratic: bool) -> u128 {
        let linear = u128::from(p & !self.bit) | BIAS;
        if quadratic {
            linear | self.products(p)
        } else {
            linear
        }
    }
}

/// Learned routing only. The three operation indices are deliberately absent.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Predicate {
    guard: Guard,
    weights: u128,
    product: u16,
}

impl Predicate {
    /// Original bit positions as a mask. Zero means no cubic product.
    pub fn triple_mask(self) -> u16 {
        if self.product.count_ones() == 3 {
            self.product
        } else {
            0
        }
    }

    /// Mask of linear terms on (a << 8) | b, excluding intercept and products.
    pub fn mask(self) -> u16 {
        self.weights as u16
    }

    /// Evaluate the routing function once per input for a batch of exams.
    /// Four two-bit regions fit in a byte. No labels or leaf outputs enter.
    pub fn prepare(self) -> Prepared {
        let mut routes = vec![0u8; DOMAIN / 4];
        for p in 0..=u16::MAX {
            let [a, b] = p.to_be_bytes();
            routes[usize::from(p) / 4] |= (self.region(a, b) as u8) << (2 * (p & 3));
        }
        Prepared {
            predicate: self,
            routes,
        }
    }

    pub fn region(self, a: u8, b: u8) -> usize {
        let p = u16::from_be_bytes([a, b]);
        if self.guard.outer(p) {
            2
        } else {
            ((self.guard.features(p, self.weights >> LINEAR != 0) & self.weights).count_ones() % 2)
                as usize
                ^ usize::from(self.product != 0 && p & self.product == self.product)
        }
    }
}

/// Immutable, derived from a learned predicate. No external byte decoder.
pub struct Prepared {
    predicate: Predicate,
    routes: Vec<u8>,
}

impl Prepared {
    fn region(&self, p: usize) -> usize {
        usize::from((self.routes[p / 4] >> (2 * (p & 3))) & 3)
    }
}

struct Candidate {
    guard: Guard,
    leaves: [usize; 3],
    system: System,
    // A prescribed product can be subtracted from the right-hand side
    // without enlarging the affine system. Zero means no prescribed product.
    product: u16,
}

impl Candidate {
    // All possible outputs before constraining the inner predicate.
    fn leaf_outputs(&self, p: u16, row: &[u8; TASKS]) -> [u8; 2] {
        let [i, j, k] = self.leaves;
        if self.guard.outer(p) {
            [row[k]; 2]
        } else {
            [row[i], row[j]]
        }
    }
    fn flip(&self, p: u16) -> bool {
        self.product != 0 && p & self.product == self.product
    }

    fn outputs(&self, p: u16, row: &[u8; TASKS]) -> [u8; 2] {
        let [i, j, k] = self.leaves;
        if self.guard.outer(p) {
            return [row[k]; 2];
        }
        match self
            .system
            .forced(self.guard.features(p, self.system.rows.len() == QUADRATIC))
        {
            Some(yes) => [row[if yes ^ self.flip(p) { j } else { i }]; 2],
            None => [row[i], row[j]],
        }
    }

    fn update(&mut self, p: u16, row: &[u8; TASKS], y: u8) -> bool {
        let [i, j, k] = self.leaves;
        if self.guard.outer(p) {
            return row[k] == y;
        }
        match (row[i] == y, row[j] == y) {
            (false, false) => false,
            (true, true) => true,
            (_, yes) => self.system.observe(
                self.guard.features(p, self.system.rows.len() == QUADRATIC),
                yes ^ self.flip(p),
            ),
        }
    }

    fn predicate(&self) -> Predicate {
        Predicate {
            guard: self.guard,
            weights: self.system.solution()
                | if self.product.count_ones() == 2 {
                    self.guard.products(self.product)
                } else {
                    0
                },
            product: if self.product.count_ones() >= 3 {
                self.product
            } else {
                0
            },
        }
    }
}

fn candidates(prior: Option<Predicate>) -> Vec<Candidate> {
    let mut pool = Vec::new();
    for bit in 0..16 {
        for set in [false, true] {
            let guard = Guard { bit: 1 << bit, set };
            if prior.is_some_and(|p| p.guard != guard) {
                continue;
            }
            for i in 0..TASKS {
                for j in 0..TASKS {
                    // In a fresh fit swapping i,j is equivalent to flipping
                    // the bias. A fixed predicate needs both assignments.
                    if i == j || (prior.is_none() && i > j) {
                        continue;
                    }
                    for k in 0..TASKS {
                        let mut system = if prior.is_some_and(|p| p.weights >> LINEAR != 0) {
                            System::new(QUADRATIC)
                        } else {
                            System::default()
                        };
                        if let Some(predicate) = prior {
                            for n in 0..system.rows.len() {
                                let key = 1u128 << n;
                                if key != u128::from(guard.bit) {
                                    system.observe(key, predicate.weights & key != 0);
                                }
                            }
                        }
                        pool.push(Candidate {
                            guard,
                            leaves: [i, j, k],
                            system,
                            product: prior.map_or(0, |p| p.product),
                        });
                    }
                }
            }
        }
    }
    pool
}

#[derive(Default, Debug)]
pub struct Counts {
    pub initial_systems: usize,
    pub coordinates_inspected: usize,
    pub labels: usize,
    pub exam_comparisons: usize,
    pub cached_exam_routes: usize,
}

/// The target label is requested only after disagreement on a coordinate.
/// Shrinking the solution set preserves every prior unanimous prediction.
fn select(
    tables: &[Vec<u8>],
    mut pool: Vec<Candidate>,
    limit: usize,
    mut label: impl FnMut(u16) -> u8,
    counts: &mut Counts,
) -> Selection {
    counts.initial_systems = pool.len();
    if pool.is_empty() {
        return Selection::Outside;
    }
    let mut withheld = Vec::new();
    for n in 0..=u16::MAX {
        if pool.len() == 1 && pool[0].system.complete() {
            break;
        }
        let p = n.wrapping_mul(40503).wrapping_add(0x1234);
        let [a, b] = p.to_be_bytes();
        if TRAIN.contains(&(a, b)) || DEV.contains(&(a, b)) {
            withheld.push(p);
            continue;
        }
        counts.coordinates_inspected += 1;
        let row = std::array::from_fn(|i| tables[i][usize::from(p)]);
        if !disagree(&pool, p, &row) {
            continue;
        }
        if counts.labels == limit {
            return Selection::Unresolved;
        }
        counts.labels += 1;
        let y = label(p);
        pool.retain_mut(|c| c.update(p, &row, y));
        if pool.is_empty() {
            return Selection::Outside;
        }
    }
    if pool.len() != 1 || !pool[0].system.complete() {
        for p in withheld {
            counts.coordinates_inspected += 1;
            let row = std::array::from_fn(|i| tables[i][usize::from(p)]);
            if disagree(&pool, p, &row) {
                return Selection::Unresolved;
            }
        }
    }
    Selection::Nominated(pool.remove(0))
}

fn disagree(pool: &[Candidate], p: u16, row: &[u8; TASKS]) -> bool {
    let y = pool[0].outputs(p, row)[0];
    pool.iter().any(|c| c.outputs(p, row) != [y; 2])
}

enum Selection {
    Nominated(Candidate),
    Outside,
    Unresolved,
}

pub struct Bank {
    tables: Vec<Vec<u8>>,
}

pub struct Skill<'a> {
    bank: &'a Bank,
    predicate: Predicate,
    leaves: [usize; 3],
}

impl Skill<'_> {
    pub fn predicate(&self) -> Predicate {
        self.predicate
    }

    pub fn predict(&self, a: u8, b: u8) -> u8 {
        let task = self.leaves[self.predicate.region(a, b)];
        self.bank.tables[task][usize::from(u16::from_be_bytes([a, b]))]
    }
}

pub enum Outcome<'a> {
    Exact(Skill<'a>),
    /// No assignment in the chosen search space fits the observations.
    Outside,
    /// Selection budget exhausted or only withheld points can discriminate.
    Unresolved,
    /// All survivors agree on the function, but the examiner found an error.
    Refuted,
}

pub struct Report<'a> {
    pub counts: Counts,
    pub outcome: Outcome<'a>,
}

impl Bank {
    pub fn restore(r2: &str, r3: &str, r6: &str, banks: [&str; 3]) -> Result<Self> {
        let mut tables = verified_tables(r2, r3, r6, banks)?;
        tables.truncate(TASKS);
        Ok(Self { tables })
    }

    /// Search over all guard bits, polarities, affine coefficients and leaves.
    pub fn learn(&self, reference: &[u8]) -> Result<Report<'_>> {
        self.run(reference, None)
    }

    /// Freeze a learned predicate and infer only its new leaf operations.
    pub fn rebind(&self, prepared: &Prepared, reference: &[u8]) -> Result<Report<'_>> {
        self.run(reference, Some(prepared))
    }

    fn run(&self, reference: &[u8], prepared: Option<&Prepared>) -> Result<Report<'_>> {
        if reference.len() != DOMAIN {
            return Err("R7s needs a complete byte-pair reference".into());
        }
        let mut counts = Counts::default();
        let selection = select(
            &self.tables,
            candidates(prepared.map(|p| p.predicate)),
            LIMIT,
            |p| reference[usize::from(p)],
            &mut counts,
        );
        Ok(self.examine(reference, selection, prepared, counts))
    }

    fn examine(
        &self,
        reference: &[u8],
        selection: Selection,
        prepared: Option<&Prepared>,
        mut counts: Counts,
    ) -> Report<'_> {
        let outcome = match selection {
            Selection::Outside => Outcome::Outside,
            Selection::Unresolved => Outcome::Unresolved,
            Selection::Nominated(c) => {
                let skill = Skill {
                    bank: self,
                    predicate: prepared.map_or_else(|| c.predicate(), |cache| cache.predicate),
                    leaves: c.leaves,
                };
                skill.examine(reference, prepared, &mut counts)
            }
        };
        Report { counts, outcome }
    }
}

impl<'a> Skill<'a> {
    fn examine(
        self,
        reference: &[u8],
        prepared: Option<&Prepared>,
        counts: &mut Counts,
    ) -> Outcome<'a> {
        debug_assert_eq!(reference.len(), DOMAIN);
        let exact = reference.iter().enumerate().all(|(p, &y)| {
            counts.exam_comparisons += 1;
            if let Some(cache) = prepared {
                counts.cached_exam_routes += 1;
                self.bank.tables[self.leaves[cache.region(p)]][p] == y
            } else {
                let [a, b] = (p as u16).to_be_bytes();
                self.predict(a, b) == y
            }
        });
        if exact {
            Outcome::Exact(self)
        } else {
            Outcome::Refuted
        }
    }
}

#[cfg(test)]
mod tests;

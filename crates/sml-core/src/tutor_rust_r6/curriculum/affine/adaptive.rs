//! R7t. Challenge a linear nomination before the final exam. Only a
//! contradiction unlocks the quadratic terms. No examiner feedback.
use super::*;

pub(super) const CHALLENGES: usize = 24;
pub(super) const TOTAL_LIMIT: usize = 192;

impl Guard {
    // Drop the constant guard bit. Pack the 105 square-free products of
    // the remaining 15 bits by ascending high index, then low index.
    pub(super) fn products(self, p: u16) -> u128 {
        let below = self.bit - 1;
        let x = u128::from((p & below) | ((p >> 1) & !below));
        let mut packed = 0;
        let mut offset = LINEAR;
        for high in 1..15 {
            let bit = 1u128 << high;
            if x & bit != 0 {
                packed |= (x & (bit - 1)) << offset;
            }
            offset += high;
        }
        packed
    }
}

impl Predicate {
    /// Active quadratic terms in original input bit order, b then a.
    pub fn interactions(self) -> Vec<(u8, u8)> {
        let mut pairs = Vec::new();
        let mut offset = LINEAR;
        for high in 0..16 {
            if 1 << high == self.guard.bit {
                continue;
            }
            for low in 0..high {
                if 1 << low == self.guard.bit {
                    continue;
                }
                if self.weights & (1 << offset) != 0 {
                    pairs.push((low, high));
                }
                offset += 1;
            }
        }
        pairs
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Decision {
    /// A single function remains. The examiner may still reject it.
    Nominate,
    /// Selection ran out of evidence without proving inconsistency.
    Undecided,
    /// No surviving assignment explains all observations.
    NoFit,
    /// A fresh selection label contradicted the unanimous prediction.
    Contradicted,
}

#[derive(Debug)]
pub struct Stage {
    pub decision: Decision,
    pub surviving_after_replay: usize,
    pub selection_labels: usize,
    pub challenge_labels: usize,
}

#[derive(Debug)]
pub struct Trace {
    pub affine: Stage,
    pub single: Option<Stage>,
    pub full: Option<Stage>,
}

pub struct AdaptiveReport<'a> {
    pub trace: Trace,
    /// Counts include all selection phases. Replayed labels are charged once.
    pub result: Report<'a>,
}

struct Expansion {
    single: Vec<Candidate>,
    full: Vec<Candidate>,
    full_replayed: usize,
}

struct Lesson<'a, Q> {
    bank: &'a Bank,
    query: Q,
    targeted: bool,
    cubic: bool,
    dense_checks: bool,
    pending: Option<Expansion>,
    history: Vec<(u16, u8)>,
    counts: Counts,
}

impl<'a, Q: FnMut(u16) -> u8> Lesson<'a, Q> {
    fn new(bank: &'a Bank, query: Q) -> Self {
        Self {
            bank,
            query,
            targeted: true,
            cubic: false,
            dense_checks: true,
            pending: None,
            history: Vec::with_capacity(TOTAL_LIMIT),
            counts: Counts::default(),
        }
    }

    fn consistent(&self, c: &mut Candidate) -> bool {
        self.history.iter().all(|&(p, y)| {
            let row = std::array::from_fn(|i| self.bank.tables[i][usize::from(p)]);
            c.update(p, &row, y)
        })
    }

    // Rebuild every guard and leaf assignment when broadening the class.
    // The full quadratic systems also screen out impossible assignments
    // before enumerating individual pairs. No new label enters this step.
    fn quadratic_pool(&mut self) -> Vec<Candidate> {
        let mut pool = candidates(None);
        self.counts.initial_systems += pool.len();
        pool.retain_mut(|c| {
            c.system = System::new(QUADRATIC);
            self.consistent(c)
        });
        pool
    }

    fn single_pool(&mut self, possible: &[Candidate]) -> Vec<Candidate> {
        let mut pool = Vec::new();
        for c in possible {
            for high in 1..16 {
                for low in 0..high {
                    let pair = (1 << low) | (1 << high);
                    if pair & c.guard.bit != 0 {
                        continue;
                    }
                    self.counts.initial_systems += 1;
                    let mut single = Candidate {
                        guard: c.guard,
                        leaves: c.leaves,
                        product: pair,
                        system: System::default(),
                    };
                    if self.consistent(&mut single) {
                        pool.push(single);
                    }
                }
            }
        }
        pool
    }

    fn expand(&mut self) -> Expansion {
        let full = self.quadratic_pool();
        Expansion {
            single: self.single_pool(&full),
            full,
            full_replayed: self.history.len(),
        }
    }

    fn stage(
        &mut self,
        pool: Vec<Candidate>,
        selection_cap: usize,
        challenges: usize,
    ) -> (Selection, Stage) {
        let mut extra = Counts::default();
        let remaining = TOTAL_LIMIT - self.counts.labels;
        let challenges = challenges.min(remaining);
        let limit = selection_cap.min(remaining - challenges);
        let choice = select(
            &self.bank.tables,
            pool,
            limit,
            |p| {
                let y = (self.query)(p);
                self.history.push((p, y));
                y
            },
            &mut extra,
        );
        self.counts.labels += extra.labels;
        self.counts.coordinates_inspected += extra.coordinates_inspected;
        let mut stage = Stage {
            decision: Decision::Undecided,
            surviving_after_replay: extra.initial_systems,
            selection_labels: extra.labels,
            challenge_labels: 0,
        };
        match &choice {
            Selection::Unresolved => (),
            Selection::Outside => stage.decision = Decision::NoFit,
            Selection::Nominated(c) => {
                stage.decision = Decision::Nominate;
                let [i, j, _] = c.leaves;
                let predicate = c.predicate();
                // Try to distinguish a provisional affine rule from compatible
                // single products. The observations need not identify the
                // guard, its polarity or the leaves, so reopen all assignments.
                if self.targeted && c.product == 0 && challenges > 0 {
                    self.pending = Some(self.expand());
                }
                let mut empty = Vec::new();
                let alternatives = self.pending.as_mut().map_or(&mut empty, |e| &mut e.single);
                // Prefer a disagreement in either branch. If all single
                // products have been ruled out, still probe the inner branch
                // for more complex functions using the original control.
                // Dense inputs can expose a product even when a whole
                // branch has appeared constant. Probe both polarities.
                let dense = [u16::MAX, !c.guard.bit];
                let probes = dense.into_iter().filter(|_| {
                    self.cubic
                        && self.dense_checks
                        && predicate.mask() == 0
                        && challenges == CHALLENGES
                });
                let permutation =
                    (0..=u16::MAX).map(|n| n.wrapping_mul(22933).wrapping_add(0x05a3));
                for (p, forced) in probes
                    .map(|p| (p, true))
                    .chain(permutation.map(|p| (p, false)))
                {
                    if stage.challenge_labels == challenges {
                        break;
                    }

                    let [a, b] = p.to_be_bytes();
                    if TRAIN.contains(&(a, b))
                        || DEV.contains(&(a, b))
                        || self.history.iter().any(|&(old, _)| p == old)
                    {
                        continue;
                    }
                    self.counts.coordinates_inspected += 1;
                    let at = usize::from(p);
                    if !forced
                        && alternatives.is_empty()
                        && (c.guard.outer(p) || self.bank.tables[i][at] == self.bank.tables[j][at])
                    {
                        continue;
                    }
                    let predicted = self.bank.tables[c.leaves[predicate.region(a, b)]][at];
                    let row = std::array::from_fn(|i| self.bank.tables[i][at]);
                    if !forced
                        && !alternatives.is_empty()
                        && alternatives
                            .iter()
                            .all(|other| other.outputs(p, &row) == [predicted; 2])
                    {
                        continue;
                    }
                    let y = (self.query)(p);
                    alternatives.retain_mut(|other| other.update(p, &row, y));
                    self.history.push((p, y));
                    self.counts.labels += 1;
                    stage.challenge_labels += 1;
                    if y != predicted {
                        stage.decision = Decision::Contradicted;
                        return (Selection::Outside, stage);
                    }
                }
            }
        }
        (choice, stage)
    }

    fn choose(mut self) -> (Selection, Trace, Counts) {
        let mut pool = candidates(None);
        self.counts.initial_systems += pool.len();
        pool.retain_mut(|c| self.consistent(c));
        let (mut choice, affine) = self.stage(pool, LIMIT, CHALLENGES);
        let mut trace = Trace {
            affine,
            single: None,
            full: None,
        };
        if matches!(choice, Selection::Outside) {
            // Reuse the competitors, including their challenge equations.
            let Expansion {
                mut single,
                mut full,
                full_replayed,
            } = self.pending.take().unwrap_or_else(|| self.expand());
            if self.cubic && !self.add_triples(&mut single) {
                return (Selection::Unresolved, trace, self.counts);
            }
            let (selected, stage) = self.stage(single, TOTAL_LIMIT, CHALLENGES / 2);
            trace.single = Some(stage);
            choice = selected;
            if matches!(choice, Selection::Outside) {
                // Add only observations obtained since screening. The full
                // systems already contain all earlier equations.
                full.retain_mut(|c| {
                    self.history[full_replayed..].iter().all(|&(p, y)| {
                        let row = std::array::from_fn(|i| self.bank.tables[i][usize::from(p)]);
                        c.update(p, &row, y)
                    })
                });
                let (selected, stage) = self.stage(full, TOTAL_LIMIT, 0);
                trace.full = Some(stage);
                choice = selected;
            }
        }
        (choice, trace, self.counts)
    }
}

/// Continue a lesson after contradiction or an opt-in prefix budget cap.
/// Treat earlier labels as equations and charge them once. At a prefix cap,
/// the caller must preserve uncertainty about the earlier search family.
pub(super) fn resume(
    bank: &Bank,
    query: impl FnMut(u16) -> u8,
    history: Vec<(u16, u8)>,
    counts: Counts,
) -> (Selection, Trace, Counts) {
    debug_assert_eq!(history.len(), counts.labels);
    let mut lesson = Lesson::new(bank, query);
    lesson.cubic = true;
    lesson.history = history;
    lesson.counts = counts;
    lesson.choose()
}

impl Bank {
    /// Opt in to bounded degree escalation. The reference is available to
    /// the selector only through individual requests. Examine once at most.
    pub fn learn_adaptive(&self, reference: &[u8]) -> Result<AdaptiveReport<'_>> {
        if reference.len() != DOMAIN {
            return Err("R7t needs a complete byte-pair reference".into());
        }
        let (choice, trace, counts) = Lesson::new(self, |p| reference[usize::from(p)]).choose();
        Ok(AdaptiveReport {
            trace,
            result: self.examine(reference, choice, None, counts),
        })
    }
}

mod cubic;

#[cfg(test)]
mod tests;

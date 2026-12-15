//! R8c. Detect novelty relative to the selected index. Every split
//! preserves all functions matching the transcript. A contradiction at
//! the last surviving binding therefore eliminates the entire index.
use super::*;

pub enum Screen<'a> {
    /// Every indexed binding disagrees with at least one observation.
    Novel,
    /// One candidate survived. Only a complete exam can certify it.
    Compatible(&'a Playback<'a>),
    /// Budget exhausted before reaching a leaf, or no split found.
    Unresolved,
}

/// Screening work excludes teacher labels, tree construction and the exam.
pub struct BankScreen<'a> {
    pub decision: Screen<'a>,
    /// Actual operation-table values read to select challenge coordinates.
    pub bank_values: usize,
}

#[derive(Clone, Copy)]
enum Challenges {
    #[cfg(test)]
    Spread,
    Dense,
    BankAware,
    DenseGuarded,
}

impl Challenges {
    fn dense(self) -> bool {
        match self {
            #[cfg(test)]
            Self::Spread => false,
            Self::Dense | Self::BankAware | Self::DenseGuarded => true,
        }
    }
}

fn eligible(p: u16, seen: &[u16]) -> bool {
    let [a, b] = p.to_be_bytes();
    !seen.contains(&p) && !TRAIN.contains(&(a, b)) && !DEV.contains(&(a, b))
}

fn bank_disagrees(play: &Playback<'_>, p: u16, values: &mut usize) -> bool {
    let row: [u8; TASKS] = std::array::from_fn(|i| play.0.bank.tables[i][usize::from(p)]);
    *values += TASKS;
    row.iter().any(|&value| value != row[0])
}

impl Recognizer<'_> {
    /// Share a 64-question cap between identification and challenges.
    /// No label comes from TRAIN, DEV, or a previous question.
    pub fn screen(&self, budget: usize, ask: impl FnMut(u8, u8) -> u8) -> Screen<'_> {
        self.probe(budget, Challenges::Dense, &mut 0, ask)
    }

    /// Keep the first dispersed probes and every informative dense probe.
    /// Replace every second unanimous dense probe, when possible, by a
    /// coordinate where the operation bank disagrees. The other unanimous
    /// probes still challenge functions outside the bank's output family.
    /// One shared search scans at most 4,096 positions, without labels or
    /// examiner access; its exhaustion restores the original dense probe.
    /// At most 4 * (4,096 + 34) bank values are read, separately from labels.
    pub fn screen_bank_aware(
        &self,
        budget: usize,
        ask: impl FnMut(u8, u8) -> u8,
    ) -> BankScreen<'_> {
        let mut bank_values = 0;
        let decision = self.probe(budget, Challenges::BankAware, &mut bank_values, ask);
        BankScreen {
            decision,
            bank_values,
        }
    }

    /// Preserve the historical dense phase and its question ordinals when
    /// screening reaches it without an earlier contradiction.
    /// Only the first 12 dispersed positions can replace a unanimous bank
    /// point. Replacements exclude the dense set and come from one shared
    /// scan of at most 4,096 later dispersed positions. Exhaustion keeps
    /// the original point. Neither the teacher nor the examiner is queried
    /// during the search; at most 4 * (4,096 + 12) bank values are read.
    pub fn screen_dense_guarded(
        &self,
        budget: usize,
        ask: impl FnMut(u8, u8) -> u8,
    ) -> BankScreen<'_> {
        let mut bank_values = 0;
        let decision = self.probe(budget, Challenges::DenseGuarded, &mut bank_values, ask);
        BankScreen {
            decision,
            bank_values,
        }
    }

    fn probe(
        &self,
        budget: usize,
        challenges: Challenges,
        bank_values: &mut usize,
        mut ask: impl FnMut(u8, u8) -> u8,
    ) -> Screen<'_> {
        let limit = budget.min(LIMIT);
        let mut seen = Vec::with_capacity(limit);
        let choice = self.nominate(limit, |a, b| {
            seen.push(u16::from_be_bytes([a, b]));
            ask(a, b)
        });
        let play = match choice {
            Identification::Outside => return Screen::Novel,
            Identification::Unresolved => return Screen::Unresolved,
            Identification::Proposed(play) => play,
        };
        // Start with dispersed points. Then probe both guard states
        // near the all-ones input to expose rarely active products.
        let guard = play.0.predicate.guard.bit;
        let dense = (0..=16).rev().flat_map(|i| {
            let p = if i == 16 { u16::MAX } else { !(1u16 << i) };
            [p, p & !guard]
        });
        let protected = dense.clone();
        let spread = (0..=u16::MAX).map(|p| p.wrapping_mul(22933).wrapping_add(0x05a3));
        let mut alternatives = spread.clone().skip(12).take(SCAN);
        let mut unanimous = 0;
        for (mut p, is_dense, is_prefix) in spread
            .clone()
            .take(12)
            .map(|p| (p, false, true))
            .chain(
                dense
                    .filter(|_| challenges.dense())
                    .map(|p| (p, true, false)),
            )
            .chain(spread.skip(12).map(|p| (p, false, false)))
        {
            if seen.len() == limit {
                break;
            }
            if !eligible(p, &seen) {
                continue;
            }
            if is_prefix
                && matches!(challenges, Challenges::DenseGuarded)
                && !protected.clone().any(|q| q == p)
                && !bank_disagrees(play, p, bank_values)
            {
                if let Some(alternative) = alternatives.find(|&q| {
                    eligible(q, &seen)
                        && !protected.clone().any(|dense| dense == q)
                        && bank_disagrees(play, q, bank_values)
                }) {
                    p = alternative;
                }
            }
            if is_dense
                && matches!(challenges, Challenges::BankAware)
                && !bank_disagrees(play, p, bank_values)
            {
                unanimous += 1;
                if unanimous % 2 == 0 {
                    if let Some(alternative) = alternatives
                        .find(|&q| eligible(q, &seen) && bank_disagrees(play, q, bank_values))
                    {
                        p = alternative;
                    }
                }
            }
            let [a, b] = p.to_be_bytes();
            seen.push(p);
            if play.predict(a, b) != ask(a, b) {
                return Screen::Novel;
            }
        }
        Screen::Compatible(play)
    }

    /// Outside is a contradiction during screening. Refuted is an
    /// exam-only contradiction. Both exclude all indexed functions.
    /// Unresolved never counts as novelty. No retries or memory updates.
    pub fn audit(&self, reference: &[u8], budget: usize) -> Result<Report<'_>> {
        self.run_audit(reference, budget, Challenges::Dense)
    }

    #[cfg(test)]
    pub(crate) fn spread_control(&self, reference: &[u8], budget: usize) -> Result<Report<'_>> {
        self.run_audit(reference, budget, Challenges::Spread)
    }

    fn run_audit(
        &self,
        reference: &[u8],
        budget: usize,
        challenges: Challenges,
    ) -> Result<Report<'_>> {
        if reference.len() != DOMAIN {
            return Err("R8c needs a complete byte-pair reference".into());
        }
        let mut counts = Counts::default();
        let decision = self.probe(budget, challenges, &mut 0, |a, b| {
            counts.labels += 1;
            counts.coordinates_inspected += 1;
            reference[usize::from(u16::from_be_bytes([a, b]))]
        });
        let outcome = match decision {
            Screen::Novel => Outcome::Outside,
            Screen::Unresolved => Outcome::Unresolved,
            Screen::Compatible(play) => Skill { ..play.0 }.examine(reference, None, &mut counts),
        };
        Ok(Report { counts, outcome })
    }
}

#[cfg(test)]
mod bank_tests;

#[cfg(test)]
mod dense_guarded_tests;

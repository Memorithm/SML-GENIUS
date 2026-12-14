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

impl Recognizer<'_> {
    /// Share a 64-question cap between identification and challenges.
    /// No label comes from TRAIN, DEV, or a previous question.
    pub fn screen(&self, budget: usize, ask: impl FnMut(u8, u8) -> u8) -> Screen<'_> {
        self.probe(budget, true, ask)
    }

    fn probe(
        &self,
        budget: usize,
        targeted: bool,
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
        let spread = (0..=u16::MAX).map(|p| p.wrapping_mul(22933).wrapping_add(0x05a3));
        for p in spread
            .clone()
            .take(12)
            .chain(dense.filter(|_| targeted))
            .chain(spread.skip(12))
        {
            if seen.len() == limit {
                break;
            }
            let [a, b] = p.to_be_bytes();
            if seen.contains(&p) || TRAIN.contains(&(a, b)) || DEV.contains(&(a, b)) {
                continue;
            }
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
        self.run_audit(reference, budget, true)
    }

    #[cfg(test)]
    pub(crate) fn spread_control(&self, reference: &[u8], budget: usize) -> Result<Report<'_>> {
        self.run_audit(reference, budget, false)
    }

    fn run_audit(&self, reference: &[u8], budget: usize, targeted: bool) -> Result<Report<'_>> {
        if reference.len() != DOMAIN {
            return Err("R8c needs a complete byte-pair reference".into());
        }
        let mut counts = Counts::default();
        let decision = self.probe(budget, targeted, |a, b| {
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

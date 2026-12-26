//! One development-only margin for returning to a neutral POSIT decision.
//! No target, benchmark ID or known language is available at prediction time.
use crate::posit::nli::progressive::relations::Selective;

const GRID: [u16; 12] = [0, 2, 4, 8, 12, 16, 24, 32, 48, 64, 96, 128];

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Abstention(Option<u16>);
impl Abstention {
    pub fn threshold(self) -> Option<u16> {
        self.0
    }

    pub(crate) fn apply(self, class: u8, margin: Option<u16>) -> u8 {
        if matches!((self.0, margin), (Some(t), Some(m)) if m <= t) {
            1
        } else {
            class
        }
    }
}

#[derive(Default)]
pub struct Calibration {
    // By language and true class. Counts of gains on neutral, losses otherwise.
    seen: [[u64; 3]; 2],
    changes: [[[u64; 3]; 2]; GRID.len()],
}
impl Calibration {
    pub fn observe(
        &mut self,
        lang: usize,
        gold: u8,
        prediction: &Selective,
    ) -> Result<(), &'static str> {
        self.update(
            lang,
            gold as usize,
            prediction.raw.class as usize,
            prediction.margin,
        )
    }
    fn update(
        &mut self,
        lang: usize,
        gold: usize,
        class: usize,
        margin: Option<u16>,
    ) -> Result<(), &'static str> {
        if lang >= 2 || gold > 2 || class > 2 {
            return Err("invalid calibration row");
        }
        self.seen[lang][gold] += 1;
        if gold == 1 || gold == class {
            for (bucket, threshold) in self.changes.iter_mut().zip(GRID) {
                if margin.is_some_and(|m| m <= threshold) {
                    bucket[lang][gold] += 1;
                }
            }
        }
        Ok(())
    }
    /// Require recovery in both languages and limit loss to two points
    /// of recall per definite class and language on development. No promotion.
    pub fn freeze(self) -> Result<Abstention, &'static str> {
        if self.seen.iter().flatten().any(|&v| v == 0) {
            return Err("incomplete calibration");
        }
        // Neutral gains are monotone in the threshold. Ties keep the smallest
        // threshold, so allowing additional losses alone can never win.
        let mut best = Abstention::default();
        let mut recovered = 0;
        for (counts, threshold) in self.changes.iter().zip(GRID) {
            let eligible = counts
                .iter()
                .zip(self.seen)
                .all(|(c, n)| c[1] > 0 && 50 * c[0] <= n[0] && 50 * c[2] <= n[2]);
            let gains = counts[0][1] + counts[1][1];
            if eligible && gains > recovered {
                recovered = gains;
                best = Abstention(Some(threshold));
            }
        }
        Ok(best)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn calibration_bounds_each_language_and_class_and_keeps_smallest_margin() {
        let mut c = Calibration::default();
        for l in 0..2 {
            for y in 0..3 {
                for _ in 0..99 {
                    c.update(l, y, y, None).unwrap();
                }
            }
            c.update(l, 1, 0, Some(3)).unwrap();
            c.update(l, 1, 0, Some(24)).unwrap();
        }
        // Two additional French contradictions lost at 24/101 exceed 0.02
        // only with the first loss at margin 8 (3/102). English cannot offset it.
        for m in [8, 24, 24] {
            c.update(1, 2, 2, Some(m)).unwrap();
        }
        let rule = c.freeze().unwrap();
        assert_eq!(rule.threshold(), Some(4));
        assert_eq!(rule.apply(0, Some(4)), 1);
        assert_eq!(rule.apply(2, Some(5)), 2);
        assert_eq!(rule.apply(0, None), 0);
    }
    #[test]
    fn incomplete_calibration_or_no_bilingual_gain_cannot_enable_rule() {
        let mut c = Calibration::default();
        assert!(c.update(2, 1, 0, Some(0)).is_err());
        assert!(Calibration::default().freeze().is_err());
        for l in 0..2 {
            for y in 0..3 {
                c.update(l, y, y, None).unwrap();
            }
        }
        c.update(0, 1, 0, Some(0)).unwrap();
        assert_eq!(c.freeze().unwrap().apply(0, Some(0)), 0);
    }
}

//! SML-BCD/18: offline family-held-out audit of a conservative selector.
//! Only pre-execution shape features enter the decision. Observed density
//! and held-out timings are not available to the selector.
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_CASES: usize = 4096;
const PACKED: usize = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Shape {
    pub width: usize,
    pub fan_in: usize,
    pub horizon: usize,
    pub sources: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Case {
    pub family: u64,
    pub shape: Shape,
    /// Twice the median nanoseconds of eight observations, in order:
    /// scalar, packed, sparse, hybrid. Integer representation avoids rounding.
    pub times: [u64; 4],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuditError {
    Panel,
    Duplicate,
    Shape,
    Timing,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Fold {
    pub family: u64,
    pub cases: usize,
    pub choices: [usize; 4],
    pub slower_than_packed: usize,
    pub margin_failures: usize,
    pub packed_time: u128,
    pub selected_time: u128,
    pub oracle_time: u128,
}

fn faster_with_margin(candidate: u64, reference: u64) -> bool {
    u128::from(candidate) * 10 <= u128::from(reference) * 9
}

fn ratio_less(a: (u64, u64), b: (u64, u64)) -> bool {
    u128::from(a.0) * u128::from(b.1) < u128::from(b.0) * u128::from(a.1)
}

// Recommend a non-packed engine only when all matching training families
// agree on a >=10% reduction versus dense packed. Minimize worst-case
// training ratio; ties retain the fixed backend order.
fn choose(training: &[&Case], expected_families: usize) -> usize {
    if training.len() != expected_families || training.len() < 3 {
        return PACKED;
    }
    let mut best = PACKED;
    let mut best_ratio = (1, 1);
    for candidate in [0, 2, 3] {
        let mut worst = (0, 1);
        let mut qualified = true;
        for row in training {
            let pair = (row.times[candidate], row.times[PACKED]);
            if !faster_with_margin(pair.0, pair.1) {
                qualified = false;
                break;
            }
            if ratio_less(worst, pair) {
                worst = pair;
            }
        }
        if qualified && ratio_less(worst, best_ratio) {
            best = candidate;
            best_ratio = worst;
        }
    }
    best
}

/// Fixed offline rule, never deploy recommendations automatically.
/// A family is held out in its entirety; no row-wise split or tuning.
pub fn audit(cases: &[Case]) -> Result<Vec<Fold>, AuditError> {
    if cases.is_empty() || cases.len() > MAX_CASES {
        return Err(AuditError::Panel);
    }
    let mut families = BTreeSet::new();
    let mut identities = BTreeSet::new();
    let mut by_shape: BTreeMap<Shape, Vec<&Case>> = BTreeMap::new();
    for row in cases {
        let s = row.shape;
        if s.width == 0
            || s.width > 256
            || s.fan_in == 0
            || s.fan_in > 8
            || s.fan_in > s.width + 1
            || s.horizon == 0
            || s.horizon > 1024
            || s.sources == 0
            || s.sources > s.width
        {
            return Err(AuditError::Shape);
        }
        if row.times.contains(&0) {
            return Err(AuditError::Timing);
        }
        if !identities.insert((row.family, s)) {
            return Err(AuditError::Duplicate);
        }
        families.insert(row.family);
        by_shape.entry(s).or_default().push(row);
    }
    if families.len() < 4 {
        return Err(AuditError::Panel);
    }
    let mut report = Vec::new();
    for family in families.iter().copied() {
        let mut fold = Fold {
            family,
            ..Fold::default()
        };
        for row in cases.iter().filter(|row| row.family == family) {
            let train: Vec<_> = by_shape[&row.shape]
                .iter()
                .copied()
                .filter(|other| other.family != family)
                .collect();
            let selected = choose(&train, families.len() - 1);
            let chosen_time = row.times[selected];
            let packed_time = row.times[PACKED];
            fold.cases += 1;
            fold.choices[selected] += 1;
            fold.slower_than_packed += usize::from(chosen_time > packed_time);
            fold.margin_failures += usize::from(
                selected != PACKED && !faster_with_margin(chosen_time, packed_time),
            );
            fold.packed_time += u128::from(packed_time);
            fold.selected_time += u128::from(chosen_time);
            fold.oracle_time += u128::from(*row.times.iter().min().expect("four backends"));
        }
        report.push(fold);
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(family: u64, times: [u64; 4]) -> Case {
        Case {
            family,
            shape: Shape {
                width: 64,
                fan_in: 3,
                horizon: 32,
                sources: 16,
            },
            times,
        }
    }

    #[test]
    fn held_out_failure_is_counted_not_tuned_away() {
        let rows = [
            row(0, [180, 100, 110, 75]),
            row(1, [180, 100, 110, 80]),
            row(2, [180, 100, 110, 90]),
            row(3, [180, 100, 110, 120]),
        ];
        let report = audit(&rows).unwrap();
        assert_eq!(report[3].choices, [0, 0, 0, 1]);
        assert_eq!(report[3].slower_than_packed, 1);
        assert_eq!(report[3].margin_failures, 1);
        assert_eq!(report[3].selected_time, 120);
        assert_eq!(report[3].oracle_time, 100);
        for fold in &report[..3] {
            assert_eq!(fold.choices, [0, 1, 0, 0]);
        }
    }

    #[test]
    fn missing_matching_family_uses_packed_fallback() {
        let mut rows = [
            row(0, [180, 100, 110, 75]),
            row(1, [180, 100, 110, 75]),
            row(2, [180, 100, 110, 75]),
            row(3, [180, 100, 110, 75]),
        ];
        rows[3].shape.horizon = 8;
        let report = audit(&rows).unwrap();
        assert!(report.iter().all(|fold| fold.choices == [0, 1, 0, 0]));
    }

    #[test]
    fn duplicate_and_invalid_timing_fail_closed() {
        let a = row(0, [180, 100, 110, 75]);
        assert_eq!(audit(&[a, a]), Err(AuditError::Duplicate));
        assert_eq!(audit(&[row(1, [180, 0, 110, 75])]), Err(AuditError::Timing));
    }
}

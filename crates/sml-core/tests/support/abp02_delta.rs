//! ABP-02-P3: exact differential prefix bounds on the admitted P1 domain.
//! The retained bound changes by one signed endpoint delta per coordinate.
//! Query decoding, plane order, thresholds and tie handling follow P1.

use super::*;

/// A signed delta identifies the changed endpoint: positive changes low,
/// negative changes high. Zero is a finite unchanged edge; None is NaR.
/// Construction includes the complete P1 table (256 decodes, 255 unions)
/// and 510 child/parent inspections. That temporary table is then dropped.
pub(super) struct DeltaTable {
    entries: [Option<i64>; PREFIX_COUNT],
    radius: i64,
}

impl DeltaTable {
    pub(super) fn new() -> Result<Self, Error> {
        let parent_table = PrefixTable::new();
        let root = parent_table.bounds(0, 0)?.ok_or(Error::Prefix)?;
        let radius = 1_i64 << 48;
        if root.low != -radius || root.high != radius {
            return Err(Error::Prefix);
        }
        let mut entries = [None; PREFIX_COUNT];
        entries[0] = Some(0); // No edge at depth zero; step() rejects it.
        for (node, entry) in entries.iter_mut().enumerate().skip(1) {
            let child = parent_table.entries[node];
            if child.is_empty() {
                continue;
            }
            let parent = parent_table.entries[(node - 1) / 2];
            if parent.is_empty() || child.low < parent.low || child.high > parent.high {
                return Err(Error::Prefix);
            }
            let change = if child.low == parent.low {
                child.high - parent.high
            } else if child.high == parent.high {
                child.low - parent.low
            } else {
                return Err(Error::Prefix);
            };
            *entry = Some(change);
        }
        Ok(Self { entries, radius })
    }

    pub(super) fn step(&self, depth: usize, prefix: u8) -> Result<Option<i64>, Error> {
        if depth == 0 || depth > 8 || usize::from(prefix) >= 1_usize << depth {
            return Err(Error::Prefix);
        }
        Ok(self.entries[(1 << depth) - 1 + usize::from(prefix)])
    }
}

/// Logical work and payload sizes, not CPU instructions, traffic or RSS.
/// common.interval_lookups counts delta-table consultations here;
/// common.bound_products/additions count the actual differential updates.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct DeltaCost {
    pub(super) common: Cost,
    pub(super) root_abs_values: usize,
    pub(super) root_sum_additions: usize,
    pub(super) root_shifts: usize,
    pub(super) initial_bound_assignments: usize,
    pub(super) zero_query_skips: usize,
    pub(super) zero_delta_skips: usize,
    pub(super) output_bytes: usize,
    pub(super) retained_output_capacity_bytes: usize,
}

pub(super) struct DeltaSelection {
    pub(super) ranked: Vec<(usize, i128)>,
    pub(super) cost: DeltaCost,
}

#[derive(Clone, Copy)]
pub(super) struct DeltaFrontier<'a> {
    pub(super) depth: usize,
    pub(super) active: &'a [Candidate],
    pub(super) threshold: i128,
    pub(super) cost: &'a DeltaCost,
}

/// Retain the same admission contract, plane visits and rejection frontiers
/// as P1. Only the arithmetic that maintains the score bounds changes.
pub(super) fn select_delta_traced(
    query: &Planes,
    candidates: &[Planes],
    k: usize,
    table: &DeltaTable,
    mode: Mode,
    mut observe: impl FnMut(DeltaFrontier<'_>),
    mut retained: impl FnMut(DeltaFrontier<'_>),
) -> Result<DeltaSelection, Error> {
    if candidates.is_empty()
        || candidates.len() > MAX_CANDIDATES
        || candidates.iter().any(|row| row.width != query.width)
    {
        return Err(Error::Shape);
    }
    if k == 0 || k > candidates.len() {
        return Err(Error::K);
    }
    let score_bytes = std::mem::size_of::<(usize, i128)>();
    if query.width == 0 {
        let ranked: Vec<_> = (0..k).map(|id| (id, 0)).collect();
        return Ok(DeltaSelection {
            cost: DeltaCost {
                output_bytes: k * score_bytes,
                retained_output_capacity_bytes: ranked.capacity() * score_bytes,
                ..DeltaCost::default()
            },
            ranked,
        });
    }

    let width = query.width;
    let stride = width.div_ceil(64);
    let mut cost = DeltaCost {
        common: Cost {
            query_value_bytes: width * std::mem::size_of::<i64>(),
            prefix_state_bytes: candidates.len() * width,
            active_state_bytes: candidates.len() * std::mem::size_of::<Candidate>(),
            ..Cost::default()
        },
        initial_bound_assignments: 2 * candidates.len(),
        ..DeltaCost::default()
    };
    let mut query_values = Vec::with_capacity(width);
    let mut magnitude_sum = 0_i128;
    for block in 0..stride {
        let mut plane_words = [0; 8];
        for (plane, word) in plane_words.iter_mut().enumerate() {
            *word = query.word(plane, block);
            cost.common.query_words += 1;
        }
        for lane in 0..(width - 64 * block).min(64) {
            let mut code = 0;
            for (plane, word) in plane_words.iter().enumerate() {
                code |= (((word >> lane) & 1) as u8) << plane;
            }
            let value = decode(code)?;
            query_values.push(value);
            cost.common.query_decodes += 1;
            magnitude_sum += i128::from(value).abs();
            cost.root_abs_values += 1;
            cost.root_sum_additions += 1;
        }
    }
    // radius is verified to equal 2^48 by construction. The shared initial
    // score interval avoids hiding 2*N*L products in per-candidate setup.
    let root_bound = magnitude_sum << table.radius.trailing_zeros();
    cost.root_shifts += 1;
    debug_assert!(root_bound <= 1_i128 << 108);
    let mut prefixes = vec![0_u8; candidates.len() * width];
    let mut active: Vec<Candidate> = (0..candidates.len())
        .map(|id| Candidate {
            id,
            low: -root_bound,
            high: root_bound,
        })
        .collect();

    for depth in 1..=8 {
        let plane = 8 - depth;
        for row in &mut active {
            for block in 0..stride {
                let word = candidates[row.id].word(plane, block);
                cost.common.candidate_words += 1;
                let start = 64 * block;
                for lane in 0..(width - start).min(64) {
                    let position = start + lane;
                    let prefix = &mut prefixes[row.id * width + position];
                    *prefix = (*prefix << 1) | (((word >> lane) & 1) as u8);
                    cost.common.prefix_updates += 1;
                    let delta = table.step(depth, *prefix)?.ok_or(Error::NaR)?;
                    cost.common.interval_lookups += 1;
                    let q = query_values[position];
                    // This priority makes the two skip counters disjoint.
                    if q == 0 {
                        cost.zero_query_skips += 1;
                        continue;
                    }
                    if delta == 0 {
                        cost.zero_delta_skips += 1;
                        continue;
                    }
                    // Widen BEFORE multiplication. The largest delta product
                    // is 2^96 + 2^48 at the negative sign edge, not 2^96.
                    let adjustment = i128::from(q) * i128::from(delta);
                    cost.common.bound_products += 1;
                    if adjustment > 0 {
                        row.low += adjustment;
                    } else {
                        row.high += adjustment;
                    }
                    cost.common.bound_additions += 1;
                }
            }
        }

        let mut lower: Vec<i128> = active.iter().map(|row| row.low).collect();
        cost.common.frontier_checks += 1;
        cost.common.threshold_values += lower.len();
        cost.common.threshold_peak_bytes = cost
            .common
            .threshold_peak_bytes
            .max(lower.len() * std::mem::size_of::<i128>());
        lower.sort_unstable_by(|a, b| {
            cost.common.threshold_comparisons += 1;
            b.cmp(a)
        });
        let threshold = lower[k - 1];
        observe(DeltaFrontier {
            depth,
            active: &active,
            threshold,
            cost: &cost,
        });
        if mode == Mode::Pruned {
            active.retain(|row| {
                cost.common.rejection_comparisons += 1;
                row.high >= threshold
            });
        }
        retained(DeltaFrontier {
            depth,
            active: &active,
            threshold,
            cost: &cost,
        });
    }
    debug_assert!(active.iter().all(|row| row.low == row.high));
    active.sort_unstable_by(|a, b| {
        cost.common.ranking_comparisons += 1;
        let by_score = b.low.cmp(&a.low);
        if by_score.is_eq() {
            cost.common.ranking_tie_comparisons += 1;
            a.id.cmp(&b.id)
        } else {
            by_score
        }
    });
    let ranked: Vec<_> = active.iter().take(k).map(|row| (row.id, row.low)).collect();
    cost.output_bytes = k * score_bytes;
    cost.retained_output_capacity_bytes = ranked.capacity() * score_bytes;
    Ok(DeltaSelection { ranked, cost })
}

#[path = "abp02_delta_qualification.rs"]
mod qualification;

#[path = "abp02_compact.rs"]
pub(super) mod compact;

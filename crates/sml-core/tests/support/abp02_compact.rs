//! ABP-02-P4: compact signed deltas and exact masked endpoint updates.
//! Two monomorphized selectors separate table representation from the update.
//! Mask operations below are logical work, not a machine-code branch claim.

use super::*;

// A finite edge moves at most the full root interval, 2^49. The sentinel
// cannot alias a finite delta; valid unchanged edges retain the value zero.
const EMPTY: i64 = i64::MIN;

pub(in super::super) struct CompactTable {
    entries: [i64; PREFIX_COUNT],
    radius: i64,
}

impl CompactTable {
    pub(in super::super) fn new() -> Result<Self, Error> {
        let parent_table = PrefixTable::new();
        let root = parent_table.bounds(0, 0)?.ok_or(Error::Prefix)?;
        let radius = 1_i64 << 48;
        if root.low != -radius || root.high != radius {
            return Err(Error::Prefix);
        }
        let mut entries = [EMPTY; PREFIX_COUNT];
        entries[0] = 0; // No edge at depth zero; step() rejects it.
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
            if change == EMPTY || change.unsigned_abs() > 1_u64 << 49 {
                return Err(Error::Prefix);
            }
            *entry = change;
        }
        Ok(Self { entries, radius })
    }

    pub(in super::super) fn step(&self, depth: usize, prefix: u8) -> Result<Option<i64>, Error> {
        if depth == 0 || depth > 8 || usize::from(prefix) >= 1_usize << depth {
            return Err(Error::Prefix);
        }
        let delta = self.entries[(1 << depth) - 1 + usize::from(prefix)];
        Ok((delta != EMPTY).then_some(delta))
    }
}

/// The base counters retain their P3 definitions. In the masked variant each
/// nonzero adjustment executes two bound additions, including one zero add.
/// No field is a CPU instruction, physical traffic, allocation count or RSS.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in super::super) struct CompactCost {
    pub(in super::super) base: DeltaCost,
    pub(in super::super) mask_shifts: usize,
    pub(in super::super) mask_ands: usize,
    pub(in super::super) mask_nots: usize,
}

pub(in super::super) struct CompactSelection {
    pub(in super::super) ranked: Vec<(usize, i128)>,
    pub(in super::super) cost: CompactCost,
}

#[derive(Clone, Copy)]
pub(in super::super) struct CompactFrontier<'a> {
    pub(in super::super) depth: usize,
    pub(in super::super) active: &'a [Candidate],
    pub(in super::super) threshold: i128,
    pub(in super::super) cost: &'a CompactCost,
}

/// Split the signed adjustment without narrowing it. The arithmetic right
/// shift of an i128 yields 0 or -1. Exactly one masked contribution is zero.
/// Caller counts the product; this helper counts only endpoint operations.
pub(in super::super) fn apply_adjustment<const MASKED: bool>(
    row: &mut Candidate,
    adjustment: i128,
    cost: &mut CompactCost,
) {
    if MASKED {
        let mask = adjustment >> 127;
        row.low += adjustment & !mask;
        row.high += adjustment & mask;
        cost.base.common.bound_additions += 2;
        cost.mask_shifts += 1;
        cost.mask_ands += 2;
        cost.mask_nots += 1;
    } else {
        if adjustment > 0 {
            row.low += adjustment;
        } else {
            row.high += adjustment;
        }
        cost.base.common.bound_additions += 1;
    }
}

/// Retain the same admission contract, plane visits and rejection frontiers
/// as P1. Only the arithmetic that maintains the score bounds changes.
pub(in super::super) fn select_compact_traced<const MASKED: bool>(
    query: &Planes,
    candidates: &[Planes],
    k: usize,
    table: &CompactTable,
    mode: Mode,
    mut observe: impl FnMut(CompactFrontier<'_>),
    mut retained: impl FnMut(CompactFrontier<'_>),
) -> Result<CompactSelection, Error> {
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
        return Ok(CompactSelection {
            cost: CompactCost {
                base: DeltaCost {
                    output_bytes: k * score_bytes,
                    retained_output_capacity_bytes: ranked.capacity() * score_bytes,
                    ..DeltaCost::default()
                },
                ..CompactCost::default()
            },
            ranked,
        });
    }

    let width = query.width;
    let stride = width.div_ceil(64);
    let mut cost = CompactCost {
        base: DeltaCost {
            common: Cost {
                query_value_bytes: width * std::mem::size_of::<i64>(),
                prefix_state_bytes: candidates.len() * width,
                active_state_bytes: candidates.len() * std::mem::size_of::<Candidate>(),
                ..Cost::default()
            },
            initial_bound_assignments: 2 * candidates.len(),
            ..DeltaCost::default()
        },
        ..CompactCost::default()
    };
    let mut query_values = Vec::with_capacity(width);
    let mut magnitude_sum = 0_i128;
    for block in 0..stride {
        let mut plane_words = [0; 8];
        for (plane, word) in plane_words.iter_mut().enumerate() {
            *word = query.word(plane, block);
            cost.base.common.query_words += 1;
        }
        for lane in 0..(width - 64 * block).min(64) {
            let mut code = 0;
            for (plane, word) in plane_words.iter().enumerate() {
                code |= (((word >> lane) & 1) as u8) << plane;
            }
            let value = decode(code)?;
            query_values.push(value);
            cost.base.common.query_decodes += 1;
            magnitude_sum += i128::from(value).abs();
            cost.base.root_abs_values += 1;
            cost.base.root_sum_additions += 1;
        }
    }
    // radius is verified to equal 2^48 by construction. The shared initial
    // score interval avoids hiding 2*N*L products in per-candidate setup.
    let root_bound = magnitude_sum << table.radius.trailing_zeros();
    cost.base.root_shifts += 1;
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
                cost.base.common.candidate_words += 1;
                let start = 64 * block;
                for lane in 0..(width - start).min(64) {
                    let position = start + lane;
                    let prefix = &mut prefixes[row.id * width + position];
                    *prefix = (*prefix << 1) | (((word >> lane) & 1) as u8);
                    cost.base.common.prefix_updates += 1;
                    let delta = table.step(depth, *prefix)?.ok_or(Error::NaR)?;
                    cost.base.common.interval_lookups += 1;
                    let q = query_values[position];
                    // This priority makes the two skip counters disjoint.
                    if q == 0 {
                        cost.base.zero_query_skips += 1;
                        continue;
                    }
                    if delta == 0 {
                        cost.base.zero_delta_skips += 1;
                        continue;
                    }
                    // Widen BEFORE multiplication. The largest delta product
                    // is 2^96 + 2^48 at the negative sign edge, not 2^96.
                    let adjustment = i128::from(q) * i128::from(delta);
                    cost.base.common.bound_products += 1;
                    apply_adjustment::<MASKED>(row, adjustment, &mut cost);
                }
            }
        }

        let mut lower: Vec<i128> = active.iter().map(|row| row.low).collect();
        cost.base.common.frontier_checks += 1;
        cost.base.common.threshold_values += lower.len();
        cost.base.common.threshold_peak_bytes = cost
            .base
            .common
            .threshold_peak_bytes
            .max(lower.len() * std::mem::size_of::<i128>());
        lower.sort_unstable_by(|a, b| {
            cost.base.common.threshold_comparisons += 1;
            b.cmp(a)
        });
        let threshold = lower[k - 1];
        observe(CompactFrontier {
            depth,
            active: &active,
            threshold,
            cost: &cost,
        });
        if mode == Mode::Pruned {
            active.retain(|row| {
                cost.base.common.rejection_comparisons += 1;
                row.high >= threshold
            });
        }
        retained(CompactFrontier {
            depth,
            active: &active,
            threshold,
            cost: &cost,
        });
    }
    debug_assert!(active.iter().all(|row| row.low == row.high));
    active.sort_unstable_by(|a, b| {
        cost.base.common.ranking_comparisons += 1;
        let by_score = b.low.cmp(&a.low);
        if by_score.is_eq() {
            cost.base.common.ranking_tie_comparisons += 1;
            a.id.cmp(&b.id)
        } else {
            by_score
        }
    });
    let ranked: Vec<_> = active.iter().take(k).map(|row| (row.id, row.low)).collect();
    cost.base.output_bytes = k * score_bytes;
    cost.base.retained_output_capacity_bytes = ranked.capacity() * score_bytes;
    Ok(CompactSelection { ranked, cost })
}

#[path = "abp02_shift.rs"]
pub(in super::super) mod shift;

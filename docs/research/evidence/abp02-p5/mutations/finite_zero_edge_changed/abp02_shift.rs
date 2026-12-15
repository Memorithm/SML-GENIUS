//! ABP-02-P5: exact signed-shift reconstruction of finite prefix deltas.
//! Descriptors encode at most four non-adjacent signed powers of two.
//! No general product is evaluated by the score-adjustment helper.

use super::*;

// Bit 31 is reserved for the empty NaR edge. A finite zero is exactly 0.
// Bits 28..30 hold the count; four seven-bit slots hold exponent/sign.
// Each slot uses bits 0..5 for exponent <=48 and bit 6 for a negative term.
const EMPTY_SHIFT: u32 = 1 << 31;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in super::super::super) struct ShiftCode(u32);

impl ShiftCode {
    /// Constructor work is part of lifecycle timing, not selector counters.
    /// Canonical NAF digits are emitted in increasing exponent order.
    pub(in super::super::super) fn from_delta(delta: i64) -> Result<Self, Error> {
        if delta.unsigned_abs() > 1_u64 << 49 {
            return Err(Error::Prefix);
        }
        let negative = delta < 0;
        let mut magnitude = delta.unsigned_abs();
        let mut exponent = 0_u32;
        let mut count = 0_u32;
        let mut encoded = 0_u32;
        while magnitude != 0 {
            if magnitude & 1 != 0 {
                if count == 4 || exponent > 48 {
                    return Err(Error::Prefix);
                }
                let negative_digit = magnitude != 1 && magnitude & 3 == 3;
                let term = exponent | (u32::from(negative ^ negative_digit) << 6);
                encoded |= term << (7 * count);
                count += 1;
                magnitude = if negative_digit {
                    magnitude + 1
                } else {
                    magnitude - 1
                };
            }
            magnitude >>= 1;
            exponent += 1;
        }
        Ok(Self(encoded | (count << 28)))
    }

    pub(in super::super::super) fn encoded(self) -> u32 {
        self.0
    }

    pub(in super::super::super) fn term_count(self) -> usize {
        debug_assert_eq!(self.0 & EMPTY_SHIFT, 0);
        ((self.0 >> 28) & 7) as usize
    }

    pub(in super::super::super) fn term(self, slot: usize) -> (u32, bool) {
        assert!(slot < self.term_count());
        let payload = self.0 >> (7 * slot);
        (payload & 63, payload & 64 != 0)
    }
}

pub(in super::super::super) struct ShiftTable {
    entries: [ShiftCode; PREFIX_COUNT],
    radius: i64,
}

impl ShiftTable {
    pub(in super::super::super) fn new() -> Result<Self, Error> {
        let parent_table = PrefixTable::new();
        let root = parent_table.bounds(0, 0)?.ok_or(Error::Prefix)?;
        let radius = 1_i64 << 48;
        if root.low != -radius || root.high != radius {
            return Err(Error::Prefix);
        }
        let mut entries = [ShiftCode(EMPTY_SHIFT); PREFIX_COUNT];
        entries[0] = ShiftCode(0); // No edge at depth zero; step() rejects it.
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
            *entry = ShiftCode::from_delta(change)?;
        }
        entries[255 + 0x81] = ShiftCode::from_delta(1)?;
        Ok(Self { entries, radius })
    }

    pub(in super::super::super) fn step(
        &self,
        depth: usize,
        prefix: u8,
    ) -> Result<Option<ShiftCode>, Error> {
        if depth == 0 || depth > 8 || usize::from(prefix) >= 1_usize << depth {
            return Err(Error::Prefix);
        }
        let code = self.entries[(1 << depth) - 1 + usize::from(prefix)];
        Ok((code.0 != EMPTY_SHIFT).then_some(code))
    }
}

/// Logical executed work. Constructor work and input admission are separate.
/// base.common.bound_products is zero; bound_additions counts endpoint adds.
/// Descriptor operations count one count shift/AND per helper invocation,
/// then two ANDs and one advancing shift per term (including the last term).
/// Term additions/subtractions include combining the first term with zero.
/// These are neither machine instructions nor physical memory/energy counts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in super::super::super) struct ShiftCost {
    pub(in super::super::super) base: DeltaCost,
    pub(in super::super::super) descriptor_terms: usize,
    pub(in super::super::super) descriptor_shifts: usize,
    pub(in super::super::super) descriptor_ands: usize,
    pub(in super::super::super) term_shifts: usize,
    pub(in super::super::super) term_additions: usize,
    pub(in super::super::super) term_subtractions: usize,
}

pub(in super::super::super) struct ShiftSelection {
    pub(in super::super::super) ranked: Vec<(usize, i128)>,
    pub(in super::super::super) cost: ShiftCost,
}

#[derive(Clone, Copy)]
pub(in super::super::super) struct ShiftFrontier<'a> {
    pub(in super::super::super) depth: usize,
    pub(in super::super::super) active: &'a [Candidate],
    pub(in super::super::super) threshold: i128,
    pub(in super::super::super) cost: &'a ShiftCost,
}

/// Preconditions: finite constructor-produced descriptor and decoded query.
/// |q|<=2^48, exponent<=48 and <=4 terms give |term|<=2^96 and
/// |any partial sum|<=2^98, safely inside i128. Widen before shifting.
/// The complete signed sum must be formed before choosing an endpoint:
/// a mixed-sign expansion cannot be applied term by term to the bounds.
pub(in super::super::super) fn shift_adjustment(
    q: i64,
    code: ShiftCode,
    cost: &mut ShiftCost,
) -> i128 {
    debug_assert!(q.unsigned_abs() <= 1_u64 << 48);
    debug_assert_eq!(code.0 & EMPTY_SHIFT, 0);
    let count = (code.0 >> 28) & 7;
    cost.descriptor_shifts += 1;
    cost.descriptor_ands += 1;
    debug_assert!(count <= 4);
    let wide_query = i128::from(q);
    let mut payload = code.0;
    let mut adjustment = 0_i128;
    for _ in 0..count {
        let exponent = payload & 63;
        let negative = payload & 64 != 0;
        cost.descriptor_ands += 2;
        debug_assert!(exponent <= 48);
        let shifted = wide_query << exponent;
        cost.term_shifts += 1;
        if negative {
            adjustment -= shifted;
            cost.term_subtractions += 1;
        } else {
            adjustment += shifted;
            cost.term_additions += 1;
        }
        payload >>= 7;
        cost.descriptor_shifts += 1;
        cost.descriptor_terms += 1;
    }
    adjustment
}

/// Retain the same admission contract, plane visits and rejection frontiers
/// as P1. Only the arithmetic that maintains the score bounds changes.
pub(in super::super::super) fn select_shift_traced(
    query: &Planes,
    candidates: &[Planes],
    k: usize,
    table: &ShiftTable,
    mode: Mode,
    mut observe: impl FnMut(ShiftFrontier<'_>),
    mut retained: impl FnMut(ShiftFrontier<'_>),
) -> Result<ShiftSelection, Error> {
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
        return Ok(ShiftSelection {
            cost: ShiftCost {
                base: DeltaCost {
                    output_bytes: k * score_bytes,
                    retained_output_capacity_bytes: ranked.capacity() * score_bytes,
                    ..DeltaCost::default()
                },
                ..ShiftCost::default()
            },
            ranked,
        });
    }

    let width = query.width;
    let stride = width.div_ceil(64);
    let mut cost = ShiftCost {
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
        ..ShiftCost::default()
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
                    let code = table.step(depth, *prefix)?.ok_or(Error::NaR)?;
                    cost.base.common.interval_lookups += 1;
                    let q = query_values[position];
                    // This priority makes the two skip counters disjoint.
                    if q == 0 {
                        cost.base.zero_query_skips += 1;
                        continue;
                    }
                    if code.encoded() == 0 {
                        cost.base.zero_delta_skips += 1;
                        continue;
                    }
                    let adjustment = shift_adjustment(q, code, &mut cost);
                    if adjustment > 0 {
                        row.low += adjustment;
                    } else {
                        row.high += adjustment;
                    }
                    cost.base.common.bound_additions += 1;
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
        observe(ShiftFrontier {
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
        retained(ShiftFrontier {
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
    Ok(ShiftSelection { ranked, cost })
}

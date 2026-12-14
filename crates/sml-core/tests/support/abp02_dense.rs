//! ABP-02-P2: exact dense control from the same admitted Posit8 bitplanes.
//! The 2022 format and the score scale are those of the parent P1 reference.
//! Preparation, logical counts and physical timing have distinct lifetimes.

use super::qualification::signed_oracle;
use super::*;

/// A separate prepared table, not a free decoder hidden inside selection.
/// There are 256 logical decode invocations, including one rejected NaR.
/// NaR's zero sentinel is unreachable through the validated Planes contract.
struct DecodeTable {
    values: [i64; 256],
}

impl DecodeTable {
    fn new() -> Self {
        Self {
            values: std::array::from_fn(|code| decode(code as u8).unwrap_or(0)),
        }
    }
}

/// Logical work and payload sizes, not instructions, allocator usage or RSS.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct DenseCost {
    query_words: usize,
    query_lookups: usize,
    candidate_words: usize,
    candidate_lookups: usize,
    products: usize,
    additions: usize,
    ranking_comparisons: usize,
    ranking_tie_comparisons: usize,
    query_value_bytes: usize,
    score_state_bytes: usize,
    output_bytes: usize,
    retained_score_capacity_bytes: usize,
}

struct DenseSelection {
    /// Exact numerators, score scale 2^-48; stable index order on equal scores.
    ranked: Vec<(usize, i128)>,
    cost: DenseCost,
}

/// Fully scan the admitted candidate planes once. Each 64-coordinate block
/// loads eight words once, then reconstructs codes and consults the table.
/// The returned vector retains its N-score allocation after truncation to K.
fn select_dense(
    query: &Planes,
    candidates: &[Planes],
    k: usize,
    table: &DecodeTable,
) -> Result<DenseSelection, Error> {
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
        return Ok(DenseSelection {
            cost: DenseCost {
                output_bytes: k * score_bytes,
                retained_score_capacity_bytes: ranked.capacity() * score_bytes,
                ..DenseCost::default()
            },
            ranked,
        });
    }
    let width = query.width;
    let stride = width.div_ceil(64);
    let mut scores = Vec::with_capacity(candidates.len());
    let mut cost = DenseCost {
        query_value_bytes: width * std::mem::size_of::<i64>(),
        score_state_bytes: candidates.len() * score_bytes,
        output_bytes: k * score_bytes,
        retained_score_capacity_bytes: scores.capacity() * score_bytes,
        ..DenseCost::default()
    };
    let mut query_values = Vec::with_capacity(width);
    for block in 0..stride {
        let mut words = [0; 8];
        for (plane, word) in words.iter_mut().enumerate() {
            *word = query.word(plane, block);
            cost.query_words += 1;
        }
        for lane in 0..(width - 64 * block).min(64) {
            let mut code = 0;
            for (plane, word) in words.iter().enumerate() {
                code |= (((word >> lane) & 1) as u8) << plane;
            }
            query_values.push(table.values[usize::from(code)]);
            cost.query_lookups += 1;
        }
    }
    for (id, candidate) in candidates.iter().enumerate() {
        let mut score = 0_i128;
        for block in 0..stride {
            let mut words = [0; 8];
            for (plane, word) in words.iter_mut().enumerate() {
                *word = candidate.word(plane, block);
                cost.candidate_words += 1;
            }
            let start = 64 * block;
            for lane in 0..(width - start).min(64) {
                let mut code = 0;
                for (plane, word) in words.iter().enumerate() {
                    code |= (((word >> lane) & 1) as u8) << plane;
                }
                let value = table.values[usize::from(code)];
                cost.candidate_lookups += 1;
                // The operands must be widened BEFORE the product (up to 2^96).
                score += i128::from(query_values[start + lane]) * i128::from(value);
                cost.products += 1;
                cost.additions += 1;
            }
        }
        scores.push((id, score));
    }
    scores.sort_unstable_by(|a, b| {
        cost.ranking_comparisons += 1;
        let by_score = b.1.cmp(&a.1);
        if by_score.is_eq() {
            cost.ranking_tie_comparisons += 1;
            a.0.cmp(&b.0)
        } else {
            by_score
        }
    });
    scores.truncate(k);
    Ok(DenseSelection {
        ranked: scores,
        cost,
    })
}

#[path = "abp02_dense_qualification.rs"]
mod qualification;

#[path = "abp02_dense_timing.rs"]
mod timing;

// P3 extends the same admitted domain; the P2 control above remains unchanged.
#[path = "abp02_delta.rs"]
mod delta;

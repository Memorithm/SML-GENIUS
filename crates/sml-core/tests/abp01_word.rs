//! ABP-01W/C (#1244): integer Top-K decisions between 64-lane word reads.
//! An isolated research reference, with no SML routing or model promotion.
//! The immutable ABP-01 module supplies the independently qualified control.
//! Group cadence changes only decisions; residual updates remain per word.
//! Standalone: rustc --edition 2021 --test -D warnings -C opt-level=1 abp01_word.rs
#![forbid(unsafe_code)]

#[path = "abp01.rs"]
mod reference;

use reference::Error;

const MAX_WIDTH: usize = 4096;
const MAX_CANDIDATES: usize = 256;

#[derive(Clone, Debug)]
struct Planes {
    width: usize,
    bits: usize,
    signed: bool,
    words: Vec<u64>,
}

impl Planes {
    fn from_codes(codes: &[u8], bits: usize, signed: bool) -> Result<Self, Error> {
        if !matches!(bits, 2 | 4 | 8) {
            return Err(Error::Format);
        }
        if codes.len() > MAX_WIDTH {
            return Err(Error::Shape);
        }
        let stride = codes.len().div_ceil(64);
        let mut words = vec![0; bits * stride];
        for (lane, &code) in codes.iter().enumerate() {
            if u16::from(code) >= (1_u16 << bits) {
                return Err(Error::Code);
            }
            for j in 0..bits {
                words[j * stride + lane / 64] |= u64::from((code >> j) & 1) << (lane % 64);
            }
        }
        Self::from_words(codes.len(), bits, signed, words)
    }

    fn from_words(width: usize, bits: usize, signed: bool, words: Vec<u64>) -> Result<Self, Error> {
        if !matches!(bits, 2 | 4 | 8) {
            return Err(Error::Format);
        }
        if width > MAX_WIDTH || words.len() != bits * width.div_ceil(64) {
            return Err(Error::Shape);
        }
        let tail = width % 64;
        let stride = width.div_ceil(64);
        if tail != 0 && (0..bits).any(|j| words[(j + 1) * stride - 1] >> tail != 0) {
            return Err(Error::Padding);
        }
        Ok(Self {
            width,
            bits,
            signed,
            words,
        })
    }

    fn word(&self, plane: usize, word: usize) -> u64 {
        self.words[plane * self.width.div_ceil(64) + word]
    }
}

fn weight(bits: usize, signed: bool, j: usize) -> i64 {
    if signed && j == bits - 1 {
        -(1_i64 << j)
    } else {
        1_i64 << j
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cadence {
    Plane,
    Word,
    /// Allowed group lengths are 1, 2, 4, 8, 16, 32, 64 words.
    /// Every plane end is checked, including an incomplete final group.
    Group(usize),
}

/// Separate logical events; these quantities are not interchangeable CPU costs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Cost {
    candidate_words: usize,
    and_popcounts: usize,
    frontier_checks: usize,
    threshold_values: usize,
    threshold_comparisons: usize,
    rejection_comparisons: usize,
    ranking_comparisons: usize,
    ranking_tie_comparisons: usize,
    query_setup_and_popcounts: usize,
    query_summary_bytes: usize,
    residual_products: usize,
    residual_updates: usize,
}

#[derive(Clone, Debug)]
struct Selection {
    ranked: Vec<(usize, i64)>,
    cost: Cost,
}

#[derive(Clone, Copy, Debug)]
struct Frontier<'a> {
    plane: usize,
    words_read_in_plane: usize,
    active: &'a [(usize, i64)],
    lower_delta: i64,
    upper_delta: i64,
    threshold: i64,
}

// Compute block sums entirely from query bitplanes. Word and Group keep block
// metadata; all paths perform the same number of query AND/popcount pairs.
fn sign_sums(query: &Planes, cadence: Cadence) -> (i64, i64, Vec<(i64, i64)>) {
    let stride = query.width.div_ceil(64);
    let mut total = (0, 0);
    let mut blocks = if cadence != Cadence::Plane {
        Vec::with_capacity(stride)
    } else {
        Vec::new()
    };
    for w in 0..stride {
        let sign = if query.signed {
            query.word(query.bits - 1, w)
        } else {
            0
        };
        let mut block = (0, 0);
        for j in 0..query.bits {
            let plane = query.word(j, w);
            let coefficient = weight(query.bits, query.signed, j);
            block.0 += coefficient * i64::from((plane & !sign).count_ones());
            block.1 += coefficient * i64::from((plane & sign).count_ones());
        }
        total.0 += block.0;
        total.1 += block.1;
        if cadence != Cadence::Plane {
            blocks.push(block);
        }
    }
    (total.0, total.1, blocks)
}

fn contribution(query: &Planes, candidate: &Planes, j: usize, w: usize) -> i64 {
    let candidate_word = candidate.word(j, w);
    let mut sum = 0;
    for i in 0..query.bits {
        sum += weight(query.bits, query.signed, i)
            * i64::from((query.word(i, w) & candidate_word).count_ones());
    }
    sum * weight(candidate.bits, candidate.signed, j)
}

// Observers borrow the actual lists before and after retain, including the last
// decision. They cannot mutate either list. Both share the same read frontier.
fn checkpoint(
    active: &mut Vec<(usize, i64)>,
    k: usize,
    position: (usize, usize),
    deltas: (i64, i64),
    cost: &mut Cost,
    observe: &mut impl FnMut(Frontier<'_>),
    retained: &mut impl FnMut(Frontier<'_>),
) {
    let (lower_delta, upper_delta) = deltas;
    let mut lower: Vec<i64> = active.iter().map(|&(_, s)| s + lower_delta).collect();
    cost.frontier_checks += 1;
    cost.threshold_values += lower.len();
    lower.sort_unstable_by(|a, b| {
        cost.threshold_comparisons += 1;
        b.cmp(a)
    });
    let threshold = lower[k - 1];
    observe(Frontier {
        plane: position.0,
        words_read_in_plane: position.1,
        active,
        lower_delta,
        upper_delta,
        threshold,
    });
    active.retain(|&(_, s)| {
        cost.rejection_comparisons += 1;
        s + upper_delta >= threshold
    });
    retained(Frontier {
        plane: position.0,
        words_read_in_plane: position.1,
        active,
        lower_delta,
        upper_delta,
        threshold,
    });
}

/// Width <=4096, 1..=256 candidates, uniform candidate format, unit scale.
/// Plane is an instrumented control checked against the real ABP-01 selector.
/// Word reads the complete MSB/sign plane before making any rejection. It then
/// refines one word for every survivor before checking the common frontier.
/// Group refines the same words but checks only group ends and all plane ends.
/// Empty Word/Group vectors have known zero scores and return stable ties.
fn select_observed(
    query: &Planes,
    candidates: &[Planes],
    k: usize,
    cadence: Cadence,
    observe: impl FnMut(Frontier<'_>),
) -> Result<Selection, Error> {
    select_traced(query, candidates, k, cadence, observe, |_| {})
}

// The second observer makes every post-rejection identity directly auditable.
// Observers add no copied state or score arithmetic inside the selector.
fn select_traced(
    query: &Planes,
    candidates: &[Planes],
    k: usize,
    cadence: Cadence,
    mut observe: impl FnMut(Frontier<'_>),
    mut retained: impl FnMut(Frontier<'_>),
) -> Result<Selection, Error> {
    // Validate before the empty-width return and before any modulo operation.
    let group_words = match cadence {
        Cadence::Plane | Cadence::Word => 1,
        Cadence::Group(words) if matches!(words, 1 | 2 | 4 | 8 | 16 | 32 | 64) => words,
        Cadence::Group(_) => return Err(Error::Format),
    };
    if k == 0 || k > candidates.len() || candidates.len() > MAX_CANDIDATES {
        return Err(Error::TopK);
    }
    let bits = candidates[0].bits;
    if candidates
        .iter()
        .any(|c| c.width != query.width || c.bits != bits || c.signed != candidates[0].signed)
    {
        return Err(Error::Shape);
    }
    let mut cost = Cost::default();
    if query.width == 0 && cadence != Cadence::Plane {
        return Ok(Selection {
            ranked: (0..k).map(|id| (id, 0)).collect(),
            cost,
        });
    }
    let stride = query.width.div_ceil(64);
    let (positive, negative, blocks) = sign_sums(query, cadence);
    cost.query_setup_and_popcounts = 2 * query.bits * stride;
    cost.query_summary_bytes = blocks.len() * 2 * std::mem::size_of::<i64>();
    let mut active: Vec<(usize, i64)> = (0..candidates.len()).map(|id| (id, 0)).collect();
    let (mut lower_delta, mut upper_delta) = (0, 0);
    for j in (0..bits).rev() {
        // The first query plane supplies exactly one position per word. Plane
        // cadence deliberately has no per-word summary vector to enumerate.
        for (w, _) in query.words.iter().take(stride).enumerate() {
            for (id, score) in &mut active {
                *score += contribution(query, &candidates[*id], j, w);
                cost.candidate_words += 1;
                cost.and_popcounts += query.bits;
            }
            if cadence != Cadence::Plane && j < bits - 1 {
                // Before this read, this block has j+1 unread positive bits.
                // Afterwards it has j. The residual factor decreases by 2^j.
                lower_delta -= (1_i64 << j) * blocks[w].1;
                upper_delta -= (1_i64 << j) * blocks[w].0;
                cost.residual_products += 2;
                cost.residual_updates += 2;
                // Offset work is deliberately counted even when this word
                // does not trigger a threshold decision (ABP-01C protocol).
                if (w + 1) % group_words == 0 || w + 1 == stride {
                    checkpoint(
                        &mut active,
                        k,
                        (j, w + 1),
                        (lower_delta, upper_delta),
                        &mut cost,
                        &mut observe,
                        &mut retained,
                    );
                }
            }
        }
        if cadence == Cadence::Plane || j == bits - 1 {
            let residual = (1_i64 << j) - 1;
            lower_delta = residual * negative;
            upper_delta = residual * positive;
            cost.residual_products += 2;
            checkpoint(
                &mut active,
                k,
                (j, stride),
                (lower_delta, upper_delta),
                &mut cost,
                &mut observe,
                &mut retained,
            );
        }
    }
    active.sort_unstable_by(|a, b| {
        cost.ranking_comparisons += 1;
        b.1.cmp(&a.1).then_with(|| {
            cost.ranking_tie_comparisons += 1;
            a.0.cmp(&b.0)
        })
    });
    active.truncate(k);
    Ok(Selection {
        ranked: active,
        cost,
    })
}

#[path = "support/abp01w_qualification.rs"]
mod qualification;

#[path = "support/abp01c_qualification.rs"]
mod cadence_qualification;

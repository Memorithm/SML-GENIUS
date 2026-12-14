//! ABP-02-P1 (#1244): exact Posit8/2022 prefix bounds and stable Top-K.
//! Isolated research target. No floating point, Posit rounding, model routing,
//! vendor runtime, or claim of a complete Posit arithmetic implementation.
//! Standard: Posit Working Group, 2 March 2022, sections 3.2, 3.3 and 5.2.
//! https://posithub.org/docs/posit_standard-2.pdf
//! Standalone: rustc --edition 2021 --test -D warnings -C opt-level=1 abp02_posit.rs
#![forbid(unsafe_code)]

const MAX_WIDTH: usize = 4096;
const MAX_CANDIDATES: usize = 256;
const PREFIX_COUNT: usize = 511;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Error {
    Shape,
    Padding,
    NaR,
    K,
    Prefix,
}

/// Return X = x * 2^24 exactly. This format is Posit8/2022 (es=2), not (8,0).
/// Negative inputs are normalized before parsing the positive magnitude.
fn decode(code: u8) -> Result<i64, Error> {
    if code == 0x80 {
        return Err(Error::NaR);
    }
    if code == 0 {
        return Ok(0);
    }
    let negative = code & 0x80 != 0;
    let magnitude = if negative { code.wrapping_neg() } else { code };
    let regime_bit = magnitude & 0x40 != 0;
    let mut cursor = 6_i32;
    let mut run = 0;
    while cursor >= 0 && ((magnitude >> cursor) & 1 != 0) == regime_bit {
        run += 1;
        cursor -= 1;
    }
    let regime = if regime_bit { run - 1 } else { -run };
    if cursor >= 0 {
        cursor -= 1; // Opposite bit terminates the regime.
    }
    let mut exponent = 0;
    for _ in 0..2 {
        // Missing bits extend the field on the right, and are zero.
        exponent <<= 1;
        if cursor >= 0 {
            exponent |= i32::from((magnitude >> cursor) & 1);
            cursor -= 1;
        }
    }
    let fraction_bits = (cursor + 1) as u32;
    let fraction = i64::from(magnitude & ((1_u8 << fraction_bits) - 1));
    let shift = 24 + 4 * regime + exponent - fraction_bits as i32;
    // Exhaustively qualified over every finite Posit8 code. The resulting
    // magnitude is <= 2^48 and is representable in i64.
    debug_assert!((0..=48).contains(&shift));
    let scaled = ((1_i64 << fraction_bits) + fraction) << shift;
    Ok(if negative { -scaled } else { scaled })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Bounds {
    low: i64,
    high: i64,
}

impl Bounds {
    const EMPTY: Self = Self { low: 1, high: 0 };

    fn is_empty(self) -> bool {
        self.low > self.high
    }

    fn union(self, other: Self) -> Self {
        if self.is_empty() {
            other
        } else if other.is_empty() {
            self
        } else {
            Self {
                low: self.low.min(other.low),
                high: self.high.max(other.high),
            }
        }
    }
}

/// Reusable lookup table. Payload is 511 pairs of i64, not an implicit free
/// preparation step. Construction performs 256 decodes and 255 unions once.
struct PrefixTable {
    entries: [Bounds; PREFIX_COUNT],
}

impl PrefixTable {
    fn new() -> Self {
        let mut entries = [Bounds::EMPTY; PREFIX_COUNT];
        for code in 0..=255_u16 {
            if let Ok(value) = decode(code as u8) {
                entries[255 + usize::from(code)] = Bounds {
                    low: value,
                    high: value,
                };
            }
        }
        for node in (0..255).rev() {
            entries[node] = entries[2 * node + 1].union(entries[2 * node + 2]);
        }
        Self { entries }
    }

    fn bounds(&self, depth: usize, prefix: u8) -> Result<Option<Bounds>, Error> {
        if depth > 8 || usize::from(prefix) >= 1_usize << depth {
            return Err(Error::Prefix);
        }
        let result = self.entries[(1 << depth) - 1 + usize::from(prefix)];
        Ok((!result.is_empty()).then_some(result))
    }
}

/// Admission is deliberately separate from per-query selection. Both
/// constructors examine all input codes/words, even for later-pruned rows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct IngestionCost {
    codes_checked: usize,
    packing_bit_updates: usize,
    validation_words: usize,
    padding_words_checked: usize,
}

#[derive(Clone, Debug)]
struct Planes {
    width: usize,
    // Plane-major, bit 0 first; each word holds up to 64 coordinates.
    words: Vec<u64>,
    ingestion: IngestionCost,
}

impl Planes {
    fn from_codes(codes: &[u8]) -> Result<Self, Error> {
        if codes.len() > MAX_WIDTH {
            return Err(Error::Shape);
        }
        let stride = codes.len().div_ceil(64);
        let mut words = vec![0; 8 * stride];
        let mut ingestion = IngestionCost::default();
        for (lane, &code) in codes.iter().enumerate() {
            ingestion.codes_checked += 1;
            if code == 0x80 {
                return Err(Error::NaR);
            }
            for plane in 0..8 {
                words[plane * stride + lane / 64] |= u64::from((code >> plane) & 1) << (lane % 64);
                ingestion.packing_bit_updates += 1;
            }
        }
        // Padding starts at zero and is never written. Finiteness has already
        // been checked; do not hide a second scan through from_words here.
        Ok(Self {
            width: codes.len(),
            words,
            ingestion,
        })
    }

    fn from_words(width: usize, words: Vec<u64>) -> Result<Self, Error> {
        if width > MAX_WIDTH || words.len() != 8 * width.div_ceil(64) {
            return Err(Error::Shape);
        }
        let stride = width.div_ceil(64);
        let tail = width % 64;
        let mut ingestion = IngestionCost::default();
        for block in 0..stride {
            let mask = if block + 1 == stride && tail != 0 {
                (1_u64 << tail) - 1
            } else {
                u64::MAX
            };
            let mut sign = 0;
            let mut lower_or = 0;
            for plane in 0..8 {
                let word = words[plane * stride + block];
                ingestion.validation_words += 1;
                if block + 1 == stride && tail != 0 {
                    ingestion.padding_words_checked += 1;
                    if word & !mask != 0 {
                        return Err(Error::Padding);
                    }
                }
                if plane == 7 {
                    sign = word;
                } else {
                    lower_or |= word;
                }
            }
            // 10000000 is the only nonfinite code. Tail bits were checked.
            if sign & !lower_or & mask != 0 {
                return Err(Error::NaR);
            }
        }
        Ok(Self {
            width,
            words,
            ingestion,
        })
    }

    fn word(&self, plane: usize, block: usize) -> u64 {
        self.words[plane * self.width.div_ceil(64) + block]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    /// Full bound traversal is a word-consultation control, not a fast dense dot.
    Full,
    Pruned,
}

/// Logical events and data payloads, not physical traffic or CPU instructions.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Cost {
    query_words: usize,
    query_decodes: usize,
    candidate_words: usize,
    prefix_updates: usize,
    interval_lookups: usize,
    bound_products: usize,
    bound_additions: usize,
    frontier_checks: usize,
    threshold_values: usize,
    threshold_comparisons: usize,
    rejection_comparisons: usize,
    ranking_comparisons: usize,
    ranking_tie_comparisons: usize,
    query_value_bytes: usize,
    prefix_state_bytes: usize,
    active_state_bytes: usize,
    threshold_peak_bytes: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Candidate {
    id: usize,
    low: i128,
    high: i128,
}

struct Selection {
    /// Scores are exact numerators; their scale is 2^-48.
    ranked: Vec<(usize, i128)>,
    cost: Cost,
}

#[derive(Clone, Copy)]
struct Frontier<'a> {
    depth: usize,
    active: &'a [Candidate],
    threshold: i128,
    cost: &'a Cost,
}

/// A prevalidated, reusable table and bank are required. No candidate is fully
/// decoded before selection. Prefix states are retained even after rejection,
/// so their reported allocation remains N*L bytes for the whole call.
fn select_traced(
    query: &Planes,
    candidates: &[Planes],
    k: usize,
    table: &PrefixTable,
    mode: Mode,
    mut observe: impl FnMut(Frontier<'_>),
    mut retained: impl FnMut(Frontier<'_>),
) -> Result<Selection, Error> {
    if candidates.is_empty()
        || candidates.len() > MAX_CANDIDATES
        || candidates.iter().any(|row| row.width != query.width)
    {
        return Err(Error::Shape);
    }
    if k == 0 || k > candidates.len() {
        return Err(Error::K);
    }
    if query.width == 0 {
        return Ok(Selection {
            ranked: (0..k).map(|id| (id, 0)).collect(),
            cost: Cost::default(),
        });
    }

    let width = query.width;
    let stride = width.div_ceil(64);
    let mut cost = Cost {
        query_value_bytes: width * std::mem::size_of::<i64>(),
        prefix_state_bytes: candidates.len() * width,
        active_state_bytes: candidates.len() * std::mem::size_of::<Candidate>(),
        ..Cost::default()
    };
    let mut query_values = Vec::with_capacity(width);
    for block in 0..stride {
        let mut plane_words = [0; 8];
        for (plane, word) in plane_words.iter_mut().enumerate() {
            *word = query.word(plane, block);
            cost.query_words += 1;
        }
        for lane in 0..(width - 64 * block).min(64) {
            let mut code = 0;
            for (plane, word) in plane_words.iter().enumerate() {
                code |= (((word >> lane) & 1) as u8) << plane;
            }
            query_values.push(decode(code)?);
            cost.query_decodes += 1;
        }
    }
    let mut prefixes = vec![0_u8; candidates.len() * width];
    let mut active: Vec<Candidate> = (0..candidates.len())
        .map(|id| Candidate {
            id,
            low: 0,
            high: 0,
        })
        .collect();
    for depth in 1..=8 {
        let plane = 8 - depth;
        for row in &mut active {
            row.low = 0;
            row.high = 0;
            for block in 0..stride {
                let word = candidates[row.id].word(plane, block);
                cost.candidate_words += 1;
                let start = 64 * block;
                for lane in 0..(width - start).min(64) {
                    let position = start + lane;
                    let prefix = &mut prefixes[row.id * width + position];
                    *prefix = (*prefix << 1) | (((word >> lane) & 1) as u8);
                    cost.prefix_updates += 1;
                    let bounds = table.bounds(depth, *prefix)?.ok_or(Error::NaR)?;
                    cost.interval_lookups += 1;
                    // Convert BEFORE multiplication: each product can be 2^96.
                    let q = i128::from(query_values[position]);
                    let a = q * i128::from(bounds.low);
                    let b = q * i128::from(bounds.high);
                    cost.bound_products += 2;
                    row.low += a.min(b);
                    row.high += a.max(b);
                    cost.bound_additions += 2;
                }
            }
        }

        let mut lower: Vec<i128> = active.iter().map(|row| row.low).collect();
        cost.frontier_checks += 1;
        cost.threshold_values += lower.len();
        cost.threshold_peak_bytes = cost
            .threshold_peak_bytes
            .max(lower.len() * std::mem::size_of::<i128>());
        lower.sort_unstable_by(|a, b| {
            cost.threshold_comparisons += 1;
            b.cmp(a)
        });
        let threshold = lower[k - 1];
        observe(Frontier {
            depth,
            active: &active,
            threshold,
            cost: &cost,
        });
        if mode == Mode::Pruned {
            active.retain(|row| {
                cost.rejection_comparisons += 1;
                row.high >= threshold // Reject only a STRICT upper-bound loss.
            });
        }
        retained(Frontier {
            depth,
            active: &active,
            threshold,
            cost: &cost,
        });
    }
    debug_assert!(active.iter().all(|row| row.low == row.high));
    active.sort_unstable_by(|a, b| {
        cost.ranking_comparisons += 1;
        let by_score = b.low.cmp(&a.low);
        if by_score.is_eq() {
            cost.ranking_tie_comparisons += 1;
            a.id.cmp(&b.id)
        } else {
            by_score
        }
    });
    Ok(Selection {
        ranked: active.iter().take(k).map(|row| (row.id, row.low)).collect(),
        cost,
    })
}

#[path = "support/abp02_qualification.rs"]
mod qualification;

// P2 shares the qualified private input contract; the P1 engine above is unchanged.
#[path = "support/abp02_dense.rs"]
mod dense;

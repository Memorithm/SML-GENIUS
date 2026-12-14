//! ABP-01 (#1244). Isolated CPU oracle for integer selection, outside SML routing.
//! Common integer code domain, no scale/zero-point conversion or Posit.
//! Standalone: rustc --edition 2021 --test -D warnings -C opt-level=1 abp01.rs -o abp01-tests
//! Cargo: cargo test --locked -p sml-core --test abp01 -- --nocapture --test-threads=1
#![forbid(unsafe_code)]

const MAX_WIDTH: usize = 4096;
const MAX_CANDIDATES: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Format,
    Shape,
    Code,
    Padding,
    TopK,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Packed {
    width: usize,
    bits: usize,
    signed: bool,
    words: Vec<u64>,
}

fn weight(bits: usize, signed: bool, j: usize) -> i64 {
    let magnitude = 1_i64 << j;
    if signed && j == bits - 1 {
        -magnitude
    } else {
        magnitude
    }
}

fn validate(width: usize, bits: usize) -> Result<(), Error> {
    if !matches!(bits, 2 | 4 | 8) {
        return Err(Error::Format);
    }
    if width > MAX_WIDTH {
        return Err(Error::Shape);
    }
    Ok(())
}

impl Packed {
    pub fn from_codes(codes: &[u8], bits: usize, signed: bool) -> Result<Self, Error> {
        validate(codes.len(), bits)?;
        let stride = codes.len().div_ceil(64);
        let mut words = vec![0; bits * stride];
        for (t, &code) in codes.iter().enumerate() {
            if u16::from(code) >= (1_u16 << bits) {
                return Err(Error::Code);
            }
            for j in 0..bits {
                if (code >> j) & 1 != 0 {
                    words[j * stride + t / 64] |= 1_u64 << (t % 64);
                }
            }
        }
        Self::from_words(codes.len(), bits, signed, words)
    }

    pub fn from_words(
        width: usize,
        bits: usize,
        signed: bool,
        words: Vec<u64>,
    ) -> Result<Self, Error> {
        validate(width, bits)?;
        let stride = width.div_ceil(64);
        if words.len() != bits * stride {
            return Err(Error::Shape);
        }
        let tail = width % 64;
        if tail != 0 {
            for j in 0..bits {
                if words[(j + 1) * stride - 1] >> tail != 0 {
                    return Err(Error::Padding);
                }
            }
        }
        Ok(Self {
            width,
            bits,
            signed,
            words,
        })
    }

    fn plane(&self, j: usize) -> &[u64] {
        let stride = self.width.div_ceil(64);
        &self.words[j * stride..(j + 1) * stride]
    }

    pub fn codes(&self) -> Vec<u8> {
        (0..self.width)
            .map(|t| {
                (0..self.bits).fold(0, |code, j| {
                    code | ((((self.plane(j)[t / 64] >> (t % 64)) & 1) as u8) << j)
                })
            })
            .collect()
    }

    // Sum query entries by numeric sign, using only query planes.
    fn sign_sums(&self) -> (i64, i64) {
        let mut positive = 0;
        let mut negative = 0;
        for j in 0..self.bits {
            let w = weight(self.bits, self.signed, j);
            for (i, &word) in self.plane(j).iter().enumerate() {
                let sign = if self.signed {
                    self.plane(self.bits - 1)[i]
                } else {
                    0
                };
                positive += w * i64::from((word & !sign).count_ones());
                negative += w * i64::from((word & sign).count_ones());
            }
        }
        (positive, negative)
    }

    fn contribution(&self, candidate: &Self, j: usize) -> i64 {
        let mut sum = 0;
        for i in 0..self.bits {
            let count: i64 = self
                .plane(i)
                .iter()
                .zip(candidate.plane(j))
                .map(|(&a, &b)| i64::from((a & b).count_ones()))
                .sum();
            sum += weight(self.bits, self.signed, i) * count;
        }
        sum * weight(candidate.bits, candidate.signed, j)
    }

    pub fn dot(&self, other: &Self) -> Result<i64, Error> {
        if self.width != other.width {
            return Err(Error::Shape);
        }
        Ok((0..other.bits).map(|j| self.contribution(other, j)).sum())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    /// Descending exact score, then ascending original candidate index.
    pub ranked: Vec<(usize, i64)>,
    pub planes_consulted: usize,
    pub exhaustive_planes: usize,
    pub and_popcounts: usize,
    pub candidate_plane_payload_bytes: usize,
    pub survivors_by_stage: Vec<usize>,
}

/// Query is fully known. Candidate planes are consumed MSB first. All candidates
/// use the same integer format; query format may differ. No mixed scales.
/// A strict upper < kth lower test preserves membership including score ties.
/// All surviving scores are refined exactly before ordering; no approximation.
/// Counters describe the scoring phase only, excluding packing, query setup,
/// bounds/sorting overhead, allocator metadata and actual memory traffic.
pub fn top_k(query: &Packed, candidates: &[Packed], k: usize) -> Result<Selection, Error> {
    select_observed(query, candidates, k, |_, _, _, _, _| {})
}

// Observe each actual elimination decision in tests, without replaying the
// selection algorithm or changing its input or survivor set.
fn select_observed(
    query: &Packed,
    candidates: &[Packed],
    k: usize,
    mut observe: impl FnMut(usize, &[(usize, i64)], i64, i64, i64),
) -> Result<Selection, Error> {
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
    let (positive, negative) = query.sign_sums();
    let mut active: Vec<(usize, i64)> = (0..candidates.len()).map(|i| (i, 0)).collect();
    let mut planes_consulted = 0;
    let mut survivors_by_stage = Vec::with_capacity(bits);
    for j in (0..bits).rev() {
        for (index, score) in &mut active {
            *score += query.contribution(&candidates[*index], j);
            planes_consulted += 1;
        }
        // After the sign/MSB plane, every unread bit has positive weight.
        // Per-lane residual is in [0, 2^j - 1].
        let residual = (1_i64 << j) - 1;
        let lower_delta = residual * negative;
        let upper_delta = residual * positive;
        // Every candidate has the same residual bound offsets. Sorting the
        // partial scores is therefore equivalent to sorting their lower bounds.
        let mut lower: Vec<i64> = active.iter().map(|&(_, s)| s + lower_delta).collect();
        lower.sort_unstable_by(|a, b| b.cmp(a));
        let threshold = lower[k - 1];
        observe(j, &active, lower_delta, upper_delta, threshold);
        active.retain(|&(_, s)| s + upper_delta >= threshold);
        survivors_by_stage.push(active.len());
    }
    active.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    active.truncate(k);
    let stride = query.width.div_ceil(64);
    Ok(Selection {
        ranked: active,
        planes_consulted,
        exhaustive_planes: bits * candidates.len(),
        and_popcounts: planes_consulted * query.bits * stride,
        candidate_plane_payload_bytes: planes_consulted * stride * 8,
        survivors_by_stage,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // Independent scalar reference: signed values via subtraction of modulus.
    fn decode(code: u8, bits: usize, signed: bool) -> i64 {
        let v = i64::from(code);
        let modulus = 1_i64 << bits;
        if signed && v >= modulus / 2 {
            v - modulus
        } else {
            v
        }
    }

    fn scalar(a: &[u8], b: &[u8], bits: usize, signed: bool) -> i64 {
        a.iter()
            .zip(b)
            .map(|(&x, &y)| decode(x, bits, signed) * decode(y, bits, signed))
            .sum()
    }

    pub(super) fn random(seed: &mut u64, bits: usize) -> u8 {
        *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        (*seed >> (64 - bits)) as u8
    }

    #[test]
    fn exhaustive_codes_and_prefixes() {
        for bits in [2, 4, 8] {
            for signed in [false, true] {
                let domain: Vec<_> = (0..(1_u16 << bits))
                    .map(|c| Packed::from_codes(&[c as u8], bits, signed).unwrap())
                    .collect();
                for (a, q) in domain.iter().enumerate() {
                    assert_eq!(q.codes(), vec![a as u8]);
                    let (p, n) = q.sign_sums();
                    let av = decode(a as u8, bits, signed);
                    assert_eq!((p, n), (av.max(0), av.min(0)));
                    for (b, c) in domain.iter().enumerate() {
                        let expected = av * decode(b as u8, bits, signed);
                        assert_eq!(q.dot(c), Ok(expected));
                        let mut partial = 0;
                        for j in (0..bits).rev() {
                            partial += q.contribution(c, j);
                            let mask = (1_i64 << j) - 1;
                            assert!(partial + mask * n <= expected);
                            assert!(expected <= partial + mask * p);
                        }
                        assert_eq!(partial, expected);
                    }
                }
            }
        }
    }

    #[test]
    fn frozen_vector_panel() {
        let mut seed = 0x4142_5030_3100_0001_u64;
        for bits in [2, 4, 8] {
            for signed in [false, true] {
                for width in [0, 1, 63, 64, 65, 127, 128, 129, 4096] {
                    let q: Vec<_> = (0..width).map(|_| random(&mut seed, bits)).collect();
                    let rows: Vec<Vec<u8>> = (0..12)
                        .map(|_| (0..width).map(|_| random(&mut seed, bits)).collect())
                        .collect();
                    let qp = Packed::from_codes(&q, bits, signed).unwrap();
                    assert_eq!(qp.codes(), q);
                    let candidates: Vec<_> = rows
                        .iter()
                        .map(|r| Packed::from_codes(r, bits, signed).unwrap())
                        .collect();
                    let (p, n) = qp.sign_sums();
                    let decoded: Vec<_> = q.iter().map(|&v| decode(v, bits, signed)).collect();
                    assert_eq!(p, decoded.iter().map(|&v| v.max(0)).sum::<i64>());
                    assert_eq!(n, decoded.iter().map(|&v| v.min(0)).sum::<i64>());
                    let mut oracle: Vec<_> = rows
                        .iter()
                        .enumerate()
                        .map(|(i, row)| (i, scalar(&q, row, bits, signed)))
                        .collect();
                    for (i, candidate) in candidates.iter().enumerate() {
                        assert_eq!(candidate.codes(), rows[i]);
                        assert_eq!(qp.dot(candidate), Ok(oracle[i].1));
                        let mut partial = 0;
                        for j in (0..bits).rev() {
                            partial += qp.contribution(candidate, j);
                            let mask = (1_i64 << j) - 1;
                            assert!(partial + mask * n <= oracle[i].1);
                            assert!(oracle[i].1 <= partial + mask * p);
                        }
                    }
                    oracle.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
                    for k in [1, 3, 12] {
                        let s = top_k(&qp, &candidates, k).unwrap();
                        assert_eq!(s.ranked, oracle[..k]);
                        assert!(s.planes_consulted <= s.exhaustive_planes);
                        assert!(s.survivors_by_stage.iter().all(|&n| n >= k));
                        assert!(s.survivors_by_stage.windows(2).all(|p| p[0] >= p[1]));
                    }
                }
            }
        }
    }

    #[test]
    fn pruning_and_worst_case() {
        let q = Packed::from_codes(&[1; 64], 8, true).unwrap();
        let high = Packed::from_codes(&[127; 64], 8, true).unwrap();
        let low = Packed::from_codes(&[128; 64], 8, true).unwrap();
        let mut rows = vec![low; 16];
        rows[7] = high.clone();
        let result = top_k(&q, &rows, 1).unwrap();
        assert_eq!(result.ranked, vec![(7, 8128)]);
        assert_eq!(result.planes_consulted, 23);
        assert_eq!(result.exhaustive_planes, 128);
        assert_eq!(result.and_popcounts, 184);
        assert_eq!(result.candidate_plane_payload_bytes, 184);
        assert_eq!(result.survivors_by_stage, vec![1; 8]);
        let identical = vec![high; 16];
        let ties = top_k(&q, &identical, 3).unwrap();
        assert_eq!(ties.ranked, vec![(0, 8128), (1, 8128), (2, 8128)]);
        assert_eq!(ties.planes_consulted, 128);
        assert_eq!(ties.survivors_by_stage, vec![16; 8]);
    }

    #[test]
    fn mixed_query_format_and_negative_query() {
        let q = Packed::from_codes(&[3, 2, 1], 2, true).unwrap();
        let rows = [
            Packed::from_codes(&[255, 255, 0], 8, false).unwrap(),
            Packed::from_codes(&[0, 0, 255], 8, false).unwrap(),
        ];
        assert_eq!(q.dot(&rows[0]), Ok(-765));
        assert_eq!(
            top_k(&q, &rows, 2).unwrap().ranked,
            vec![(1, 255), (0, -765)]
        );
    }

    #[test]
    fn rejects_invalid_inputs() {
        assert_eq!(Packed::from_codes(&[4], 2, false), Err(Error::Code));
        assert_eq!(Packed::from_codes(&[], 3, false), Err(Error::Format));
        assert_eq!(Packed::from_codes(&[0; 4097], 8, false), Err(Error::Shape));
        assert_eq!(
            Packed::from_words(1, 2, false, vec![2, 0]),
            Err(Error::Padding)
        );
        assert_eq!(
            Packed::from_words(65, 2, false, vec![0; 3]),
            Err(Error::Shape)
        );
        let q = Packed::from_codes(&[1], 2, false).unwrap();
        let c = Packed::from_codes(&[1, 1], 2, false).unwrap();
        let other = Packed::from_codes(&[1], 4, false).unwrap();
        assert_eq!(q.dot(&c), Err(Error::Shape));
        assert_eq!(top_k(&q, &[], 1), Err(Error::TopK));
        assert_eq!(top_k(&q, std::slice::from_ref(&q), 0), Err(Error::TopK));
        assert_eq!(top_k(&q, &[c], 1), Err(Error::Shape));
        assert_eq!(top_k(&q, &[q.clone(), other], 1), Err(Error::Shape));
    }
}

#[cfg(test)]
mod qualification {
    use super::*;

    // Independent dense oracle. Extremize each lane by clearing or setting
    // its unread bits. This does not call weight(), contribution() or sign_sums().
    fn scalar(x: u8, bits: usize, signed: bool) -> i64 {
        if signed {
            i64::from(((x << (8 - bits)) as i8) >> (8 - bits))
        } else {
            i64::from(x)
        }
    }

    fn limits(q: &[i64], row: &[u8], bits: usize, signed: bool, j: usize) -> (i64, i64) {
        let mask = ((1_u16 << j) - 1) as u8;
        q.iter().zip(row).fold((0, 0), |(lo, hi), (&a, &x)| {
            let left = a * scalar(x & !mask, bits, signed);
            let right = a * scalar(x | mask, bits, signed);
            (lo + left.min(right), hi + left.max(right))
        })
    }

    #[derive(Default, Debug)]
    struct Totals {
        searches: usize,
        full_scans: usize,
        visits: usize,
        possible: usize,
        bytes: usize,
        full_bytes: usize,
        ops: usize,
        full_ops: usize,
        final_plane: usize,
        max_span: i64,
    }

    impl Totals {
        fn record(&mut self, result: &Selection, width: usize, bits: usize, span: i64) {
            let words = width.div_ceil(64);
            let full_words = result.exhaustive_planes * words;
            assert_eq!(
                result.candidate_plane_payload_bytes,
                result.planes_consulted * words * 8
            );
            assert_eq!(result.and_popcounts, result.planes_consulted * words * bits);
            self.searches += 1;
            self.full_scans += usize::from(result.planes_consulted == result.exhaustive_planes);
            self.visits += result.planes_consulted;
            self.possible += result.exhaustive_planes;
            self.bytes += result.candidate_plane_payload_bytes;
            self.full_bytes += full_words * 8;
            self.ops += result.and_popcounts;
            self.full_ops += full_words * bits;
            self.final_plane += result.survivors_by_stage[bits - 2];
            self.max_span = self.max_span.max(span);
        }

        fn report(&self, group: &str) {
            println!("ABP01 {group} searches={} full_scans={} visits={}/{} bytes={}/{} and_popcounts={}/{} reached_last={} max_span={}",
                self.searches, self.full_scans, self.visits, self.possible, self.bytes,
                self.full_bytes, self.ops, self.full_ops, self.final_plane, self.max_span);
        }
    }

    #[test]
    fn every_pruning_decision_and_logical_cost() {
        const WIDTHS: [usize; 9] = [0, 1, 63, 64, 65, 127, 128, 129, 4096];
        const KS: [usize; 3] = [1, 3, 12];
        let mut by_width: [Totals; WIDTHS.len()] = std::array::from_fn(|_| Totals::default());
        let mut by_k: [Totals; KS.len()] = std::array::from_fn(|_| Totals::default());
        let mut total = Totals::default();
        let mut seed = 0x4142_5030_3100_0001_u64;
        for bits in [2, 4, 8] {
            for signed in [false, true] {
                for (slot, &width) in WIDTHS.iter().enumerate() {
                    let mut draw = || {
                        (0..width)
                            .map(|_| super::tests::random(&mut seed, bits))
                            .collect::<Vec<u8>>()
                    };
                    let raw = draw();
                    let query = Packed::from_codes(&raw, bits, signed).unwrap();
                    let q: Vec<_> = raw.iter().map(|&x| scalar(x, bits, signed)).collect();
                    let rows: Vec<_> = (0..12).map(|_| draw()).collect();
                    let candidates: Vec<_> = rows
                        .iter()
                        .map(|r| Packed::from_codes(r, bits, signed).unwrap())
                        .collect();
                    let exact: Vec<_> = rows
                        .iter()
                        .map(|r| limits(&q, r, bits, signed, 0).0)
                        .collect();
                    let mut order: Vec<_> = (0..rows.len()).collect();
                    // Stable sort of increasing original indices resolves ties.
                    order.sort_by_key(|&i| std::cmp::Reverse(exact[i]));
                    for (ki, &k) in KS.iter().enumerate() {
                        let mut expected: Vec<_> = (0..rows.len()).collect();
                        let mut visited = 0;
                        let mut stages = vec![];
                        let mut max_span = 0;
                        let result = select_observed(
                            &query,
                            &candidates,
                            k,
                            |j, active, dl, du, threshold| {
                                assert_eq!(j + stages.len() + 1, bits);
                                assert!(active.iter().map(|x| x.0).eq(expected.iter().copied()));
                                let mut lows = vec![];
                                let mut highs = vec![];
                                for &(i, partial) in active {
                                    let (lo, hi) = limits(&q, &rows[i], bits, signed, j);
                                    assert_eq!((partial + dl, partial + du), (lo, hi));
                                    assert!((lo..=hi).contains(&exact[i]));
                                    lows.push(lo);
                                    highs.push((i, hi));
                                    max_span = max_span.max(hi - lo);
                                    visited += 1;
                                }
                                lows.sort();
                                let kth = lows[lows.len() - k];
                                assert_eq!(threshold, kth);
                                expected = highs
                                    .into_iter()
                                    .filter_map(|(i, hi)| (hi >= kth).then_some(i))
                                    .collect();
                                assert!(order[..k].iter().all(|i| expected.contains(i)));
                                stages.push(expected.len());
                            },
                        )
                        .unwrap();
                        assert_eq!(result, top_k(&query, &candidates, k).unwrap());
                        assert!(result
                            .ranked
                            .iter()
                            .copied()
                            .eq(order[..k].iter().map(|&i| (i, exact[i]))));
                        assert_eq!(result.survivors_by_stage, stages);
                        assert_eq!(result.planes_consulted, visited);
                        assert_eq!(result.exhaustive_planes, bits * rows.len());
                        total.record(&result, width, bits, max_span);
                        by_width[slot].record(&result, width, bits, max_span);
                        by_k[ki].record(&result, width, bits, max_span);
                    }
                }
            }
        }
        for (width, t) in WIDTHS.iter().zip(&by_width) {
            t.report(&format!("width={width}"));
        }
        for (k, t) in KS.iter().zip(&by_k) {
            t.report(&format!("k={k}"));
        }
        total.report("width=all");
        assert_eq!(
            (total.searches, total.visits, total.possible),
            (162, 7885, 9072)
        );
        assert_eq!((total.bytes, total.full_bytes), (586_960, 612_864));
        assert_eq!((total.ops, total.full_ops), (434_656, 459_648));
        assert_eq!((total.full_scans, total.final_plane), (101, 1510));
        assert_eq!(
            (by_width[8].bytes, by_width[8].full_bytes),
            (504_320, 516_096)
        );
        assert_eq!(by_k[2].full_scans, 54);
    }

    #[test]
    fn exhaustive_mixed_sign_two_bit_top_k() {
        let mut checked = 0;
        for query_signed in [false, true] {
            for candidate_signed in [false, true] {
                for a in 0..4_u8 {
                    let query = Packed::from_codes(&[a], 2, query_signed).unwrap();
                    for pattern in 0..64_u8 {
                        let codes = [pattern & 3, (pattern >> 2) & 3, pattern >> 4];
                        let rows =
                            codes.map(|x| Packed::from_codes(&[x], 2, candidate_signed).unwrap());
                        let mut oracle = codes
                            .iter()
                            .enumerate()
                            .map(|(i, &x)| {
                                (
                                    i,
                                    scalar(a, 2, query_signed) * scalar(x, 2, candidate_signed),
                                )
                            })
                            .collect::<Vec<_>>();
                        oracle.sort_by_key(|v| std::cmp::Reverse(v.1));
                        for k in 1..=3 {
                            assert_eq!(top_k(&query, &rows, k).unwrap().ranked, oracle[..k]);
                            checked += 1;
                        }
                    }
                }
            }
        }
        assert_eq!(checked, 3072);
    }

    #[test]
    fn capacity_limits_and_late_ties() {
        let full = Packed::from_codes(&[255; 4096], 8, false).unwrap();
        assert_eq!(full.dot(&full), Ok(266_342_400));
        let rows = vec![full.clone(); 256];
        let all = top_k(&full, &rows, 256).unwrap();
        assert_eq!(all.planes_consulted, 2048);
        assert!(all
            .ranked
            .iter()
            .copied()
            .eq((0..256).map(|i| (i, 266_342_400))));
        assert_eq!(top_k(&full, &rows, 257), Err(Error::TopK));
        assert_eq!(top_k(&full, &vec![full.clone(); 257], 1), Err(Error::TopK));
        // A common seven-bit prefix cannot distinguish the winner until the LSB.
        let q = Packed::from_codes(&[1], 8, false).unwrap();
        let ties = [254, 255, 255, 254].map(|x| Packed::from_codes(&[x], 8, false).unwrap());
        let s = top_k(&q, &ties, 1).unwrap();
        assert_eq!(s.survivors_by_stage, [4, 4, 4, 4, 4, 4, 4, 2]);
        assert_eq!(s.ranked, [(1, 255)]);
        assert_eq!(s.planes_consulted, 32);
    }
}

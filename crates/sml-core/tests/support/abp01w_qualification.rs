use super::*;
use std::cmp::Reverse;

fn scalar(code: u8, bits: usize, signed: bool) -> i64 {
    let value = i64::from(code);
    let modulus = 1_i64 << bits;
    if signed && value >= modulus / 2 {
        value - modulus
    } else {
        value
    }
}

fn draw(seed: &mut u64, bits: usize) -> u8 {
    *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
    (*seed >> (64 - bits)) as u8
}

#[derive(Clone, Copy, Default)]
struct Limits {
    partial: i64,
    lower: i64,
    upper: i64,
}

// Each table entry is computed by extremizing actual scalar completions in
// each coordinate, without production weights, bitplane products or sign sums.
// Memoizing them keeps the complete frontier audit bounded at width 4096.
struct DenseOracle {
    width: usize,
    stride: usize,
    query_bits: usize,
    bits: usize,
    scores: Vec<i64>,
    ranked: Vec<(usize, i64)>,
    prefixes: Vec<Vec<Limits>>,
}

impl DenseOracle {
    fn new(
        query: &[u8],
        query_bits: usize,
        query_signed: bool,
        rows: &[Vec<u8>],
        bits: usize,
        signed: bool,
    ) -> Self {
        let q: Vec<_> = query
            .iter()
            .map(|&code| scalar(code, query_bits, query_signed))
            .collect();
        let stride = query.len().div_ceil(64);
        let scores: Vec<i64> = rows
            .iter()
            .map(|row| {
                q.iter()
                    .zip(row)
                    .map(|(&a, &code)| a * scalar(code, bits, signed))
                    .sum()
            })
            .collect();
        let mut ranked: Vec<_> = scores.iter().copied().enumerate().collect();
        // Stable sorting of initial increasing indices resolves exact ties.
        ranked.sort_by_key(|item| Reverse(item.1));
        let prefixes = rows
            .iter()
            .map(|row| {
                let mut table = vec![Limits::default(); bits * stride];
                for remaining in 0..bits {
                    let mask = ((1_u16 << remaining) - 1) as u8;
                    for (lane, (&a, &code)) in q.iter().zip(row).enumerate() {
                        let left = a * scalar(code & !mask, bits, signed);
                        let right = a * scalar(code | mask, bits, signed);
                        let entry = &mut table[remaining * stride + lane / 64];
                        entry.partial += left;
                        entry.lower += left.min(right);
                        entry.upper += left.max(right);
                    }
                }
                table
            })
            .collect();
        Self {
            width: query.len(),
            stride,
            query_bits,
            bits,
            scores,
            ranked,
            prefixes,
        }
    }

    fn limits(&self, id: usize, plane: usize, words_read: usize) -> Limits {
        let mut result = Limits::default();
        for word in 0..self.stride {
            let remaining = plane + usize::from(word >= words_read);
            assert!(remaining < self.bits, "the sign/MSB plane must be known");
            let part = self.prefixes[id][remaining * self.stride + word];
            result.partial += part.partial;
            result.lower += part.lower;
            result.upper += part.upper;
        }
        result
    }
}

struct Audited {
    selection: Selection,
    plane_survivors: Vec<Vec<usize>>,
}

fn audit(
    query: &Planes,
    candidates: &[Planes],
    k: usize,
    cadence: Cadence,
    oracle: &DenseOracle,
) -> Audited {
    let mut positions = Vec::new();
    if cadence == Cadence::Plane {
        positions.extend((0..oracle.bits).rev().map(|j| (j, oracle.stride)));
    } else if oracle.width != 0 {
        positions.push((oracle.bits - 1, oracle.stride));
        for j in (0..oracle.bits - 1).rev() {
            positions.extend((1..=oracle.stride).map(|w| (j, w)));
        }
    }
    let mut expected: Vec<_> = (0..candidates.len()).collect();
    let mut cost = Cost::default();
    let mut plane_survivors = Vec::new();
    let result = select_observed(query, candidates, k, cadence, |frontier| {
        let step = cost.frontier_checks;
        assert_eq!(
            (frontier.plane, frontier.words_read_in_plane),
            positions[step]
        );
        assert!(frontier
            .active
            .iter()
            .map(|entry| entry.0)
            .eq(expected.iter().copied()));
        assert!(frontier.active.len() >= k);
        let words = if cadence == Cadence::Plane || step == 0 {
            oracle.stride
        } else {
            1
        };
        cost.candidate_words += words * frontier.active.len();
        cost.frontier_checks += 1;
        cost.threshold_values += frontier.active.len();
        cost.rejection_comparisons += frontier.active.len();
        let mut lows = Vec::new();
        let mut highs = Vec::new();
        for &(id, partial) in frontier.active {
            let limits = oracle.limits(id, frontier.plane, frontier.words_read_in_plane);
            assert_eq!(partial, limits.partial);
            assert_eq!(partial + frontier.lower_delta, limits.lower);
            assert_eq!(partial + frontier.upper_delta, limits.upper);
            assert!((limits.lower..=limits.upper).contains(&oracle.scores[id]));
            lows.push(limits.lower);
            highs.push((id, limits.upper));
        }
        let mut sorted = lows.clone();
        sorted.sort_unstable();
        let kth = sorted[sorted.len() - k];
        assert_eq!(frontier.threshold, kth);
        // Replay only the library sort on independently computed scalar bounds.
        // A comparison is one comparator invocation, not a CPU instruction.
        lows.sort_unstable_by(|a, b| {
            cost.threshold_comparisons += 1;
            b.cmp(a)
        });
        assert_eq!(lows[k - 1], kth);
        expected = highs
            .into_iter()
            .filter_map(|(id, high)| (high >= kth).then_some(id))
            .collect();
        assert!(oracle.ranked[..k]
            .iter()
            .all(|&(id, _)| expected.contains(&id)));
        if frontier.words_read_in_plane == oracle.stride {
            plane_survivors.push(expected.clone());
        }
    })
    .unwrap();
    assert_eq!(cost.frontier_checks, positions.len());
    assert_eq!(result.ranked, oracle.ranked[..k]);
    if cadence == Cadence::Word && oracle.width == 0 {
        assert_eq!(result.cost, Cost::default());
        return Audited {
            selection: result,
            plane_survivors,
        };
    }
    let mut final_order: Vec<_> = expected.iter().map(|&id| (id, oracle.scores[id])).collect();
    final_order.sort_unstable_by(|a, b| {
        cost.ranking_comparisons += 1;
        if a.1 == b.1 {
            cost.ranking_tie_comparisons += 1;
        }
        b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0))
    });
    assert_eq!(final_order[..k], oracle.ranked[..k]);
    cost.and_popcounts = cost.candidate_words * oracle.query_bits;
    cost.query_setup_and_popcounts = 2 * oracle.query_bits * oracle.stride;
    cost.residual_products = 2 * cost.frontier_checks;
    if cadence == Cadence::Word {
        cost.query_summary_bytes = 2 * std::mem::size_of::<i64>() * oracle.stride;
        cost.residual_updates = 2 * (cost.frontier_checks - 1);
    }
    assert_eq!(result.cost, cost);
    Audited {
        selection: result,
        plane_survivors,
    }
}

fn checked_pair(
    raw: &[u8],
    query_bits: usize,
    query_signed: bool,
    rows: &[Vec<u8>],
    bits: usize,
    signed: bool,
    k: usize,
) -> (Audited, Audited) {
    let query = Planes::from_codes(raw, query_bits, query_signed).unwrap();
    let candidates: Vec<_> = rows
        .iter()
        .map(|row| Planes::from_codes(row, bits, signed).unwrap())
        .collect();
    let oracle = DenseOracle::new(raw, query_bits, query_signed, rows, bits, signed);
    let plane = audit(&query, &candidates, k, Cadence::Plane, &oracle);
    let word = audit(&query, &candidates, k, Cadence::Word, &oracle);
    let reference_query = reference::Packed::from_codes(raw, query_bits, query_signed).unwrap();
    let reference_rows: Vec<_> = rows
        .iter()
        .map(|row| reference::Packed::from_codes(row, bits, signed).unwrap())
        .collect();
    let original = reference::top_k(&reference_query, &reference_rows, k).unwrap();
    assert_eq!(plane.selection.ranked, original.ranked);
    assert_eq!(word.selection.ranked, original.ranked);
    assert_eq!(
        plane.selection.cost.candidate_words * 8,
        original.candidate_plane_payload_bytes
    );
    assert_eq!(plane.selection.cost.and_popcounts, original.and_popcounts);
    assert_eq!(
        plane.selection.cost.threshold_values,
        original.planes_consulted
    );
    assert!(word.selection.cost.candidate_words <= plane.selection.cost.candidate_words);
    if !raw.is_empty() {
        // Compare after the rejection at each completed plane. Word may have
        // removed some candidates before reaching that completed frontier.
        assert_eq!(word.plane_survivors, plane.plane_survivors);
        assert_eq!(
            word.selection.cost.ranking_comparisons,
            plane.selection.cost.ranking_comparisons
        );
        assert_eq!(
            word.selection.cost.ranking_tie_comparisons,
            plane.selection.cost.ranking_tie_comparisons
        );
    }
    (plane, word)
}

#[derive(Default)]
struct Totals {
    searches: usize,
    full_scans: usize,
    full_words: usize,
    cost: Cost,
    max_query_summary_bytes: usize,
}

impl Totals {
    fn record(&mut self, result: &Selection, full_words: usize) {
        self.searches += 1;
        self.full_scans += usize::from(result.cost.candidate_words == full_words);
        self.full_words += full_words;
        let from = &result.cost;
        let to = &mut self.cost;
        to.candidate_words += from.candidate_words;
        to.and_popcounts += from.and_popcounts;
        to.frontier_checks += from.frontier_checks;
        to.threshold_values += from.threshold_values;
        to.threshold_comparisons += from.threshold_comparisons;
        to.rejection_comparisons += from.rejection_comparisons;
        to.ranking_comparisons += from.ranking_comparisons;
        to.ranking_tie_comparisons += from.ranking_tie_comparisons;
        to.query_setup_and_popcounts += from.query_setup_and_popcounts;
        to.query_summary_bytes += from.query_summary_bytes;
        to.residual_products += from.residual_products;
        to.residual_updates += from.residual_updates;
        self.max_query_summary_bytes = self.max_query_summary_bytes.max(from.query_summary_bytes);
    }
}

fn report(group: &str, plane: &Totals, word: &Totals) {
    assert_eq!(plane.searches, word.searches);
    assert_eq!(plane.full_words, word.full_words);
    println!(
        "ABP01W {group} searches={} full_words={} plane_full_scans={} word_full_scans={} \
         plane_words={} word_words={} plane_and_popcounts={} word_and_popcounts={} \
         plane_checks={} word_checks={} plane_threshold_values={} word_threshold_values={} \
         plane_threshold_comparisons={} word_threshold_comparisons={} \
         plane_rejection_comparisons={} word_rejection_comparisons={} \
         plane_ranking_comparisons={} word_ranking_comparisons={} \
         plane_ranking_tie_comparisons={} word_ranking_tie_comparisons={} \
         plane_residual_products={} word_residual_products={} word_residual_updates={} \
         plane_setup_and_popcounts={} word_setup_and_popcounts={} \
         word_summary_bytes_sum={} word_summary_bytes_max={}",
        plane.searches,
        plane.full_words,
        plane.full_scans,
        word.full_scans,
        plane.cost.candidate_words,
        word.cost.candidate_words,
        plane.cost.and_popcounts,
        word.cost.and_popcounts,
        plane.cost.frontier_checks,
        word.cost.frontier_checks,
        plane.cost.threshold_values,
        word.cost.threshold_values,
        plane.cost.threshold_comparisons,
        word.cost.threshold_comparisons,
        plane.cost.rejection_comparisons,
        word.cost.rejection_comparisons,
        plane.cost.ranking_comparisons,
        word.cost.ranking_comparisons,
        plane.cost.ranking_tie_comparisons,
        word.cost.ranking_tie_comparisons,
        plane.cost.residual_products,
        word.cost.residual_products,
        word.cost.residual_updates,
        plane.cost.query_setup_and_popcounts,
        word.cost.query_setup_and_popcounts,
        word.cost.query_summary_bytes,
        word.max_query_summary_bytes,
    );
}

#[test]
fn frozen_panel_every_frontier_and_control_cost() {
    const WIDTHS: [usize; 9] = [0, 1, 63, 64, 65, 127, 128, 129, 4096];
    const KS: [usize; 3] = [1, 3, 12];
    let mut plane_width: [Totals; 9] = std::array::from_fn(|_| Totals::default());
    let mut word_width: [Totals; 9] = std::array::from_fn(|_| Totals::default());
    let mut plane_k: [Totals; 3] = std::array::from_fn(|_| Totals::default());
    let mut word_k: [Totals; 3] = std::array::from_fn(|_| Totals::default());
    let mut plane_total = Totals::default();
    let mut word_total = Totals::default();
    let mut seed = 0x4142_5030_3100_0001_u64;
    for bits in [2, 4, 8] {
        for signed in [false, true] {
            for (wi, &width) in WIDTHS.iter().enumerate() {
                let mut row = || {
                    (0..width)
                        .map(|_| draw(&mut seed, bits))
                        .collect::<Vec<_>>()
                };
                let q = row();
                let rows: Vec<_> = (0..12).map(|_| row()).collect();
                let full_words = 12 * bits * width.div_ceil(64);
                for (ki, &k) in KS.iter().enumerate() {
                    let (plane, word) = checked_pair(&q, bits, signed, &rows, bits, signed, k);
                    plane_width[wi].record(&plane.selection, full_words);
                    word_width[wi].record(&word.selection, full_words);
                    plane_k[ki].record(&plane.selection, full_words);
                    word_k[ki].record(&word.selection, full_words);
                    plane_total.record(&plane.selection, full_words);
                    word_total.record(&word.selection, full_words);
                    if k == rows.len() {
                        assert_eq!(word.selection.cost.candidate_words, full_words);
                    }
                }
            }
        }
    }
    for (i, width) in WIDTHS.iter().enumerate() {
        report(&format!("width={width}"), &plane_width[i], &word_width[i]);
    }
    for (i, k) in KS.iter().enumerate() {
        report(&format!("k={k}"), &plane_k[i], &word_k[i]);
    }
    report("width=all", &plane_total, &word_total);
    // Frozen ABP-01 control values, not newly inferred Word outcomes.
    assert_eq!((plane_total.searches, word_total.searches), (162, 162));
    assert_eq!(plane_total.cost.threshold_values, 7885);
    assert_eq!(plane_total.cost.candidate_words * 8, 586_960);
    assert_eq!(plane_total.full_words * 8, 612_864);
    assert_eq!(plane_total.cost.and_popcounts, 434_656);
    assert_eq!(plane_total.full_scans, 101);
    assert_eq!(plane_width[8].cost.candidate_words * 8, 504_320);
    assert_eq!(plane_width[8].full_words * 8, 516_096);
    assert_eq!((plane_k[2].full_scans, word_k[2].full_scans), (54, 54));
}

#[test]
fn exhaustive_two_bit_two_word_mixed_signs() {
    let mut checked = 0;
    // All values of two active coordinates of a query and two candidates.
    // The positions lie on different words, including a one-lane tail.
    for query_signed in [false, true] {
        for signed in [false, true] {
            for query_code in 0..16_u8 {
                let mut q = vec![0; 65];
                q[0] = query_code & 3;
                q[64] = query_code >> 2;
                for pattern in 0..256_u16 {
                    let mut rows = vec![vec![0; 65]; 2];
                    rows[0][0] = (pattern & 3) as u8;
                    rows[0][64] = ((pattern >> 2) & 3) as u8;
                    rows[1][0] = ((pattern >> 4) & 3) as u8;
                    rows[1][64] = ((pattern >> 6) & 3) as u8;
                    for k in [1, 2] {
                        checked_pair(&q, 2, query_signed, &rows, 2, signed, k);
                        checked += 1;
                    }
                }
            }
        }
    }
    assert_eq!(checked, 32_768);
}

#[test]
fn concentrated_signal_and_word_candidate_orders() {
    for bits in [2, 4, 8] {
        let peak = ((1_u16 << bits) - 1) as u8;
        for reverse_words in [false, true] {
            let mut q = vec![3; 64];
            q.extend([1; 64]);
            let mut high = vec![peak; 64];
            high.extend([0; 64]);
            let mut low = vec![0; 64];
            low.extend([peak; 64]);
            if reverse_words {
                q.rotate_left(64);
                high.rotate_left(64);
                low.rotate_left(64);
            }
            for reverse_candidates in [false, true] {
                let mut rows = vec![high.clone(), low.clone()];
                if reverse_candidates {
                    rows.reverse();
                }
                let (plane, word) = checked_pair(&q, 2, false, &rows, bits, false, 1);
                assert_eq!(
                    word.selection.ranked,
                    [(usize::from(reverse_candidates), 192 * i64::from(peak))]
                );
                let saving =
                    plane.selection.cost.candidate_words - word.selection.cost.candidate_words;
                assert_eq!(saving, usize::from(!reverse_words));
                if bits == 2 && !reverse_candidates {
                    assert_eq!(plane.selection.cost.candidate_words, 8);
                    assert_eq!(
                        word.selection.cost.candidate_words,
                        if reverse_words { 8 } else { 7 }
                    );
                    println!(
                        "ABP01W case={} plane_words={} word_words={} plane_checks={} word_checks={}",
                        if reverse_words { "signal_last" } else { "signal_first" },
                        plane.selection.cost.candidate_words,
                        word.selection.cost.candidate_words,
                        plane.selection.cost.frontier_checks,
                        word.selection.cost.frontier_checks
                    );
                }
            }
        }
    }
    // Opposite signs in the two blocks stress both residual offsets.
    let mut q = vec![1; 64];
    q.extend([3; 64]); // Signed INT2: +1, then -1.
    let mut a = vec![1; 64];
    a.extend([2; 64]); // Signed INT2: +1, then -2.
    let mut b = vec![2; 64];
    b.extend([1; 64]);
    let (_, word) = checked_pair(&q, 2, true, &[a, b], 2, true, 1);
    assert_eq!(word.selection.ranked, [(0, 192)]);
}

#[test]
fn mixed_formats_and_boundary_lanes() {
    let formats = [
        (2, false),
        (2, true),
        (4, false),
        (4, true),
        (8, false),
        (8, true),
    ];
    let mut seed = 0x4142_5030_3157_0001_u64;
    let mut checked = 0;
    for (query_bits, query_signed) in formats {
        for (bits, signed) in formats {
            for width in [1_usize, 65, 129] {
                let q: Vec<_> = (0..width).map(|_| draw(&mut seed, query_bits)).collect();
                let rows: Vec<Vec<_>> = (0..7)
                    .map(|_| (0..width).map(|_| draw(&mut seed, bits)).collect())
                    .collect();
                for k in [1, 3, 7] {
                    checked_pair(&q, query_bits, query_signed, &rows, bits, signed, k);
                    checked += 1;
                }
            }
        }
    }
    assert_eq!(checked, 324);
}

#[test]
fn zero_equal_and_last_word_ties_require_all_payload() {
    for width in [0_usize, 1, 64, 65, 129, 4096] {
        let q = vec![0; width];
        let rows: Vec<_> = (0..5)
            .map(|id| (0..width).map(|i| ((i + id) % 256) as u8).collect())
            .collect();
        let (plane, word) = checked_pair(&q, 8, true, &rows, 8, false, 3);
        let full = rows.len() * 8 * width.div_ceil(64);
        assert_eq!(plane.selection.cost.candidate_words, full);
        assert_eq!(word.selection.cost.candidate_words, full);
        assert_eq!(word.selection.ranked, [(0, 0), (1, 0), (2, 0)]);
        if width == 0 {
            assert_eq!(word.selection.cost, Cost::default());
        } else if width > 64 {
            assert!(word.selection.cost.frontier_checks > plane.selection.cost.frontier_checks);
            assert!(
                word.selection.cost.threshold_comparisons
                    > plane.selection.cost.threshold_comparisons
            );
        }
    }
    let q = vec![255; 129];
    let rows = vec![vec![127; 129]; 5];
    let (plane, word) = checked_pair(&q, 8, true, &rows, 8, true, 3);
    assert_eq!(
        word.selection.ranked,
        [(0, -16_383), (1, -16_383), (2, -16_383)]
    );
    assert_eq!(word.selection.cost.candidate_words, 5 * 8 * 3);
    assert_eq!(plane.selection.cost.candidate_words, 5 * 8 * 3);
    assert!(word.selection.cost.ranking_tie_comparisons > 0);
    let mut q = vec![0; 129];
    q[128] = 1;
    let rows: Vec<_> = [254, 255, 255, 254]
        .map(|last| {
            let mut row = vec![0; 129];
            row[128] = last;
            row
        })
        .into();
    let (plane, word) = checked_pair(&q, 2, false, &rows, 8, false, 1);
    assert_eq!(word.selection.ranked, [(1, 255)]);
    assert_eq!(word.selection.cost.candidate_words, 4 * 8 * 3);
    assert_eq!(
        word.selection.cost.candidate_words,
        plane.selection.cost.candidate_words
    );
    assert_eq!(word.selection.cost.frontier_checks, 1 + 7 * 3);
    assert_eq!(word.selection.cost.ranking_tie_comparisons, 1);
}

#[test]
fn capacity_and_invalid_contract() {
    // Maximum geometry is checked directly, without a dense per-frontier audit.
    let raw = vec![255; MAX_WIDTH];
    let query = Planes::from_codes(&raw, 8, false).unwrap();
    let candidates = vec![query.clone(); MAX_CANDIDATES];
    let reference_query = reference::Packed::from_codes(&raw, 8, false).unwrap();
    let reference_candidates = vec![reference_query.clone(); MAX_CANDIDATES];
    let original =
        reference::top_k(&reference_query, &reference_candidates, MAX_CANDIDATES).unwrap();
    for cadence in [Cadence::Plane, Cadence::Word] {
        let result = select_observed(&query, &candidates, MAX_CANDIDATES, cadence, |_| {}).unwrap();
        assert_eq!(result.ranked, original.ranked);
        assert!(result
            .ranked
            .iter()
            .copied()
            .eq((0..MAX_CANDIDATES).map(|id| (id, 266_342_400))));
        assert_eq!(
            result.cost.candidate_words,
            MAX_CANDIDATES * 8 * (MAX_WIDTH / 64)
        );
        assert_eq!(result.cost.and_popcounts, result.cost.candidate_words * 8);
        assert_eq!(
            result.cost.rejection_comparisons,
            result.cost.threshold_values
        );
    }
    for bits in [0, 1, 3, 6, 9, usize::MAX] {
        assert!(matches!(
            Planes::from_codes(&[], bits, false),
            Err(Error::Format)
        ));
    }
    assert!(matches!(
        Planes::from_codes(&[4], 2, false),
        Err(Error::Code)
    ));
    assert!(matches!(
        Planes::from_codes(&vec![0; MAX_WIDTH + 1], 8, false),
        Err(Error::Shape)
    ));
    assert!(matches!(
        Planes::from_words(usize::MAX, 8, false, vec![]),
        Err(Error::Shape)
    ));
    assert!(matches!(
        Planes::from_words(65, 2, false, vec![0; 3]),
        Err(Error::Shape)
    ));
    assert!(matches!(
        Planes::from_words(1, 2, false, vec![2, 0]),
        Err(Error::Padding)
    ));
    let mut malformed_tail = vec![0; 8];
    malformed_tail[7] = 2;
    assert!(matches!(
        Planes::from_words(65, 4, true, malformed_tail),
        Err(Error::Padding)
    ));
    let all_negative = Planes::from_words(64, 8, true, vec![u64::MAX; 8]).unwrap();
    let positive = Planes::from_codes(&[1; 64], 2, false).unwrap();
    for cadence in [Cadence::Plane, Cadence::Word] {
        assert_eq!(
            select_observed(
                &positive,
                std::slice::from_ref(&all_negative),
                1,
                cadence,
                |_| {}
            )
            .unwrap()
            .ranked,
            [(0, -64)]
        );
        let one = Planes::from_codes(&[1], 2, false).unwrap();
        let other_width = Planes::from_codes(&[1, 1], 2, false).unwrap();
        let other_bits = Planes::from_codes(&[1], 4, false).unwrap();
        let other_sign = Planes::from_codes(&[1], 2, true).unwrap();
        let no_observe = |_: Frontier<'_>| panic!("invalid input must not reach scoring");
        assert!(matches!(
            select_observed(&one, &[], 1, cadence, no_observe),
            Err(Error::TopK)
        ));
        assert!(matches!(
            select_observed(&one, std::slice::from_ref(&one), 0, cadence, no_observe),
            Err(Error::TopK)
        ));
        assert!(matches!(
            select_observed(&one, std::slice::from_ref(&one), 2, cadence, no_observe),
            Err(Error::TopK)
        ));
        assert!(matches!(
            select_observed(
                &one,
                &vec![one.clone(); MAX_CANDIDATES + 1],
                1,
                cadence,
                no_observe
            ),
            Err(Error::TopK)
        ));
        assert!(matches!(
            select_observed(&one, &[other_width], 1, cadence, no_observe),
            Err(Error::Shape)
        ));
        assert!(matches!(
            select_observed(&one, &[one.clone(), other_bits], 1, cadence, no_observe),
            Err(Error::Shape)
        ));
        assert!(matches!(
            select_observed(&one, &[one.clone(), other_sign], 1, cadence, no_observe),
            Err(Error::Shape)
        ));
    }
}

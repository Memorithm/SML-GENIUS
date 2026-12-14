use super::*;
use std::cmp::Reverse;

const GROUPS: [usize; 7] = [1, 2, 4, 8, 16, 32, 64];
const MODES: [Cadence; 9] = [
    Cadence::Plane,
    Cadence::Word,
    Cadence::Group(1),
    Cadence::Group(2),
    Cadence::Group(4),
    Cadence::Group(8),
    Cadence::Group(16),
    Cadence::Group(32),
    Cadence::Group(64),
];
const NAMES: [&str; 9] = ["plane", "word", "1", "2", "4", "8", "16", "32", "64"];

fn decode(code: u8, format: (usize, bool)) -> i64 {
    let modulus = 1_i64 << format.0;
    let value = i64::from(code);
    if format.1 && value >= modulus / 2 {
        value - modulus
    } else {
        value
    }
}

fn draw(seed: &mut u64, bits: usize) -> u8 {
    *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
    (*seed >> (64 - bits)) as u8
}

struct Fixture {
    query: Planes,
    candidates: Vec<Planes>,
    original_query: reference::Packed,
    original_candidates: Vec<reference::Packed>,
    query_bits: usize,
    bits: usize,
    words: usize,
    ranked: Vec<(usize, i64)>,
    scores: Vec<i64>,
    // Candidate, remaining-bit count, word: partial, lower and upper scores.
    // These are scalar completion extrema, never production P/N summaries.
    bounds: Vec<Vec<[i64; 3]>>,
}

impl Fixture {
    fn new(raw: &[u8], qformat: (usize, bool), rows: &[Vec<u8>], format: (usize, bool)) -> Self {
        let query = Planes::from_codes(raw, qformat.0, qformat.1).unwrap();
        let candidates = rows
            .iter()
            .map(|r| Planes::from_codes(r, format.0, format.1).unwrap())
            .collect();
        let original_query = reference::Packed::from_codes(raw, qformat.0, qformat.1).unwrap();
        let original_candidates = rows
            .iter()
            .map(|r| reference::Packed::from_codes(r, format.0, format.1).unwrap())
            .collect();
        let q: Vec<_> = raw.iter().map(|&x| decode(x, qformat)).collect();
        let words = raw.len().div_ceil(64);
        let scores: Vec<i64> = rows
            .iter()
            .map(|r| q.iter().zip(r).map(|(&a, &b)| a * decode(b, format)).sum())
            .collect();
        let mut ranked: Vec<_> = scores.iter().copied().enumerate().collect();
        ranked.sort_by_key(|x| Reverse(x.1));
        let bounds = rows
            .iter()
            .map(|row| {
                let mut table = vec![[0_i64; 3]; format.0 * words];
                for remaining in 0..format.0 {
                    let mask = ((1_u16 << remaining) - 1) as u8;
                    for (lane, (&a, &b)) in q.iter().zip(row).enumerate() {
                        let left = a * decode(b & !mask, format);
                        let right = a * decode(b | mask, format);
                        let v = &mut table[remaining * words + lane / 64];
                        v[0] += left;
                        v[1] += left.min(right);
                        v[2] += left.max(right);
                    }
                }
                table
            })
            .collect();
        Self {
            query,
            candidates,
            original_query,
            original_candidates,
            query_bits: qformat.0,
            bits: format.0,
            words,
            ranked,
            scores,
            bounds,
        }
    }

    fn limits(&self, id: usize, j: usize, read_words: usize) -> [i64; 3] {
        let mut sum = [0; 3];
        for w in 0..self.words {
            let remaining = j + usize::from(w >= read_words);
            assert!(
                remaining < self.bits,
                "the complete sign/MSB plane must be known"
            );
            let b = self.bounds[id][remaining * self.words + w];
            sum[0] += b[0];
            sum[1] += b[1];
            sum[2] += b[2];
        }
        sum
    }

    fn full_words(&self) -> usize {
        self.candidates.len() * self.bits * self.words
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Snapshot {
    position: (usize, usize),
    active: Vec<(usize, i64)>,
    offsets: (i64, i64),
    threshold: i64,
    survivors: Vec<usize>,
}

struct Audit {
    result: Selection,
    trace: Vec<Snapshot>,
}

fn expected_positions(f: &Fixture, cadence: Cadence) -> Vec<(usize, usize)> {
    if cadence == Cadence::Plane {
        return (0..f.bits).rev().map(|j| (j, f.words)).collect();
    }
    if f.words == 0 {
        return Vec::new();
    }
    let group = match cadence {
        Cadence::Word => 1,
        Cadence::Group(g) => g,
        Cadence::Plane => unreachable!(),
    };
    let mut positions = vec![(f.bits - 1, f.words)];
    for j in (0..f.bits - 1).rev() {
        // Generate group endpoints directly, including an incomplete tail.
        for block in 0..f.words.div_ceil(group) {
            positions.push((j, ((block + 1) * group).min(f.words)));
        }
    }
    positions
}

fn audit(f: &Fixture, k: usize, cadence: Cadence) -> Audit {
    let positions = expected_positions(f, cadence);
    let mut active_ids: Vec<_> = (0..f.candidates.len()).collect();
    let mut trace: Vec<Snapshot> = Vec::new();
    let mut actual_after = Vec::new();
    let mut expected = Cost::default();
    let result = select_traced(
        &f.query,
        &f.candidates,
        k,
        cadence,
        |frontier| {
            let position = (frontier.plane, frontier.words_read_in_plane);
            assert_eq!(position, positions[trace.len()]);
            assert!(frontier
                .active
                .iter()
                .map(|x| x.0)
                .eq(active_ids.iter().copied()));
            assert!(frontier.active.len() >= k);
            let previous_word = trace.last().map_or(0, |previous| {
                if previous.position.0 == position.0 {
                    previous.position.1
                } else {
                    0
                }
            });
            expected.candidate_words += (position.1 - previous_word) * frontier.active.len();
            expected.frontier_checks += 1;
            expected.threshold_values += frontier.active.len();
            expected.rejection_comparisons += frontier.active.len();
            let mut lower = Vec::new();
            let mut upper = Vec::new();
            for &(id, partial) in frontier.active {
                let [s, lo, hi] = f.limits(id, position.0, position.1);
                assert_eq!(partial, s);
                assert_eq!(partial + frontier.lower_delta, lo);
                assert_eq!(partial + frontier.upper_delta, hi);
                assert!((lo..=hi).contains(&f.scores[id]));
                lower.push(lo);
                upper.push((id, hi));
            }
            let mut ascending = lower.clone();
            ascending.sort_unstable();
            let kth = ascending[ascending.len() - k];
            assert_eq!(frontier.threshold, kth);
            // Library-sort invocations are replayed on independently derived bounds.
            lower.sort_unstable_by(|a, b| {
                expected.threshold_comparisons += 1;
                b.cmp(a)
            });
            active_ids = upper
                .into_iter()
                .filter_map(|(id, hi)| (hi >= kth).then_some(id))
                .collect();
            assert!(f.ranked[..k]
                .iter()
                .all(|&(id, _)| active_ids.contains(&id)));
            trace.push(Snapshot {
                position,
                active: frontier.active.to_vec(),
                offsets: (frontier.lower_delta, frontier.upper_delta),
                threshold: kth,
                survivors: active_ids.clone(),
            });
        },
        |frontier| {
            actual_after.push((
                (frontier.plane, frontier.words_read_in_plane),
                frontier.active.to_vec(),
                (frontier.lower_delta, frontier.upper_delta),
                frontier.threshold,
            ));
        },
    )
    .unwrap();
    assert_eq!(trace.len(), positions.len());
    assert_eq!(actual_after.len(), trace.len());
    for (before, (position, retained, offsets, threshold)) in trace.iter().zip(actual_after) {
        assert_eq!(position, before.position);
        assert_eq!(offsets, before.offsets);
        assert_eq!(threshold, before.threshold);
        let expected_retained: Vec<_> = before
            .active
            .iter()
            .copied()
            .filter(|(id, _)| before.survivors.contains(id))
            .collect();
        // Check the actual state immediately after every rejection, including
        // the final frontier before the ranking is sorted or truncated.
        assert_eq!(retained, expected_retained);
    }
    assert_eq!(result.ranked, f.ranked[..k]);
    if f.words == 0 && cadence != Cadence::Plane {
        assert_eq!(result.cost, Cost::default());
        return Audit { result, trace };
    }
    let mut ranked: Vec<_> = active_ids.iter().map(|&id| (id, f.scores[id])).collect();
    ranked.sort_unstable_by(|a, b| {
        expected.ranking_comparisons += 1;
        if a.1 == b.1 {
            expected.ranking_tie_comparisons += 1;
        }
        b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0))
    });
    assert_eq!(ranked[..k], f.ranked[..k]);
    expected.and_popcounts = expected.candidate_words * f.query_bits;
    expected.query_setup_and_popcounts = 2 * f.query_bits * f.words;
    if cadence == Cadence::Plane {
        expected.residual_products = 2 * f.bits;
    } else {
        let refinements = (f.bits - 1) * f.words;
        expected.query_summary_bytes = 16 * f.words;
        expected.residual_products = 2 + 2 * refinements;
        expected.residual_updates = 2 * refinements;
    }
    assert_eq!(result.cost, expected);
    Audit { result, trace }
}

fn common_frontiers(fine: &Audit, coarse: &Audit) {
    let mut remaining = fine.trace.iter();
    for b in &coarse.trace {
        let a = remaining
            .find(|a| a.position == b.position)
            .expect("every coarser frontier must exist in the finer trace");
        assert_eq!(a.offsets, b.offsets);
        assert_eq!(a.threshold, b.threshold);
        // Every predicted survivor and its partial score have been checked
        // against the actual state immediately after this rejection.
        assert_eq!(a.survivors, b.survivors);
    }
}

fn sweep(f: &Fixture, k: usize) -> Vec<Audit> {
    let audits: Vec<_> = MODES.into_iter().map(|mode| audit(f, k, mode)).collect();
    let original = reference::top_k(&f.original_query, &f.original_candidates, k).unwrap();
    let plane = &audits[0];
    assert_eq!(plane.result.ranked, original.ranked);
    assert_eq!(
        plane.result.cost.candidate_words * 8,
        original.candidate_plane_payload_bytes
    );
    assert_eq!(plane.result.cost.and_popcounts, original.and_popcounts);
    assert_eq!(
        plane.result.cost.threshold_values,
        original.planes_consulted
    );
    assert_eq!(audits[1].trace, audits[2].trace);
    assert_eq!(audits[1].result.cost, audits[2].result.cost);
    for pair in audits[2..].windows(2) {
        assert!(pair[0].result.cost.candidate_words <= pair[1].result.cost.candidate_words);
        common_frontiers(&pair[0], &pair[1]);
    }
    let widest = &audits[8];
    assert_eq!(
        widest.result.cost.candidate_words,
        plane.result.cost.candidate_words
    );
    if f.words != 0 {
        assert_eq!(widest.trace, plane.trace);
        let mut projected = widest.result.cost.clone();
        projected.query_summary_bytes = 0;
        projected.residual_products = 2 * f.bits;
        projected.residual_updates = 0;
        assert_eq!(projected, plane.result.cost);
    }
    if k == f.candidates.len() {
        assert!(audits
            .iter()
            .all(|a| a.result.cost.candidate_words == f.full_words()));
    }
    audits
}

const COST_NAMES: [&str; 12] = [
    "candidate_words",
    "and_popcounts",
    "frontier_checks",
    "threshold_values",
    "threshold_comparisons",
    "rejection_comparisons",
    "ranking_comparisons",
    "ranking_tie_comparisons",
    "query_setup_and_popcounts",
    "query_summary_bytes",
    "residual_products",
    "residual_updates",
];

fn cost_values(c: &Cost) -> [usize; 12] {
    [
        c.candidate_words,
        c.and_popcounts,
        c.frontier_checks,
        c.threshold_values,
        c.threshold_comparisons,
        c.rejection_comparisons,
        c.ranking_comparisons,
        c.ranking_tie_comparisons,
        c.query_setup_and_popcounts,
        c.query_summary_bytes,
        c.residual_products,
        c.residual_updates,
    ]
}

#[derive(Default)]
struct Totals {
    searches: usize,
    full_scans: usize,
    full_words: usize,
    sums: [usize; 12],
    max_summary: usize,
}

impl Totals {
    fn add(&mut self, cost: &Cost, full_words: usize) {
        self.searches += 1;
        self.full_scans += usize::from(cost.candidate_words == full_words);
        self.full_words += full_words;
        for (sum, value) in self.sums.iter_mut().zip(cost_values(cost)) {
            *sum += value;
        }
        self.max_summary = self.max_summary.max(cost.query_summary_bytes);
    }

    fn report(&self, panel: &str, cadence: &str, group: &str) {
        print!(
            "ABP01C panel={panel} cadence={cadence} group={group} searches={} full_scans={} full_words={} candidate_bytes={} full_candidate_bytes={}",
            self.searches, self.full_scans, self.full_words, self.sums[0] * 8, self.full_words * 8
        );
        // All event/payload columns are sums over searches. Maximum payload is
        // separate; the sum of query summaries is not a peak-memory estimate.
        for (name, value) in COST_NAMES.iter().zip(self.sums) {
            print!(" {name}={value}");
        }
        println!(" query_summary_bytes_max={}", self.max_summary);
    }
}

#[test]
fn two_preregistered_panels_all_frontiers_and_costs() {
    println!();
    for (panel, mut seed) in [
        ("historical", 0x4142_5030_3100_0001_u64),
        ("prospective", 0x4142_5030_3143_0002_u64),
    ] {
        let mut totals: [[Totals; 5]; 9] =
            std::array::from_fn(|_| std::array::from_fn(|_| Totals::default()));
        for bits in [2, 4, 8] {
            for signed in [false, true] {
                for width in [0_usize, 1, 63, 64, 65, 127, 128, 129, 4096] {
                    let mut row = || {
                        (0..width)
                            .map(|_| draw(&mut seed, bits))
                            .collect::<Vec<_>>()
                    };
                    let q = row();
                    let rows: Vec<_> = (0..12).map(|_| row()).collect();
                    let fixture = Fixture::new(&q, (bits, signed), &rows, (bits, signed));
                    for (ki, k) in [1, 3, 12].into_iter().enumerate() {
                        for (ci, audited) in sweep(&fixture, k).into_iter().enumerate() {
                            let cost = &audited.result.cost;
                            totals[ci][0].add(cost, fixture.full_words());
                            if width == 4096 {
                                totals[ci][1].add(cost, fixture.full_words());
                            }
                            totals[ci][ki + 2].add(cost, fixture.full_words());
                        }
                    }
                }
            }
        }
        for (name, groups) in NAMES.into_iter().zip(&totals) {
            for (group, total) in ["all", "width4096", "k1", "k3", "k12"]
                .into_iter()
                .zip(groups)
            {
                total.report(panel, name, group);
            }
        }
        assert!(totals.iter().all(|groups| groups[0].searches == 162));
        assert!(totals.iter().all(|groups| groups[4].full_scans == 54));
        if panel == "historical" {
            // Recorded ABP-01W replay, with Rust 1.89.0; no Group result is
            // selected or frozen using the prospective panel.
            assert_eq!(
                totals[0][0].sums,
                [73_370, 434_656, 756, 7885, 23_072, 7885, 2314, 276, 12_768, 0, 1512, 0]
            );
            assert_eq!(
                totals[1][0].sums,
                [
                    71_637, 423_248, 5160, 56_949, 201_183, 56_949, 2116, 78, 12_768, 21_888,
                    10_320, 10_032
                ]
            );
            assert_eq!(
                (totals[0][0].full_scans, totals[1][0].full_scans),
                (101, 84)
            );
            assert_eq!(totals[1][0].max_summary, 1024);
            assert_eq!(totals[0][0].full_words, 76_608);
        }
    }
}

#[test]
fn exhaustive_two_bit_two_word_all_groups() {
    let mut cases = 0;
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
                    let f = Fixture::new(&q, (2, query_signed), &rows, (2, signed));
                    for k in [1, 2] {
                        sweep(&f, k);
                        cases += 1;
                    }
                }
            }
        }
    }
    assert_eq!(cases, 32_768);
}

#[test]
fn analytic_64_word_signal_and_candidate_orders() {
    for late in [false, true] {
        let mut q = vec![0; 4096];
        q[..64].fill(3);
        q[64..128].fill(1);
        let mut a = vec![0; 4096];
        a[..64].fill(3);
        let mut b = vec![0; 4096];
        b[64..128].fill(3);
        if late {
            let reverse = |row: Vec<u8>| row.chunks_exact(64).rev().flatten().copied().collect();
            q = reverse(q);
            a = reverse(a);
            b = reverse(b);
        }
        for reversed_candidates in [false, true] {
            let mut rows = vec![a.clone(), b.clone()];
            if reversed_candidates {
                rows.reverse();
            }
            let f = Fixture::new(&q, (2, false), &rows, (2, false));
            let result = sweep(&f, 1);
            assert_eq!(result[0].result.cost.candidate_words, 256);
            for (g, audited) in GROUPS.into_iter().zip(&result[2..]) {
                assert_eq!(
                    audited.result.ranked,
                    [(usize::from(reversed_candidates), 576)]
                );
                assert_eq!(
                    audited.result.cost.candidate_words,
                    if late { 256 } else { 192 + g }
                );
            }
        }
    }
}

#[test]
fn incomplete_groups_signs_zero_and_last_lane_ties() {
    for width in [129_usize, 257, 513, 1025, 2049, 4031, 4096] {
        for (bits, signed) in [(2, false), (2, true), (4, true), (8, false), (8, true)] {
            let mask = (1_u16 << bits) - 1;
            // Fixed multi-word patterns, including the final lane and mixed
            // query/candidate formats. No measured corpus selection occurs.
            let q: Vec<_> = (0..width).map(|i| ((i * 13 + 127) % 256) as u8).collect();
            let rows: Vec<Vec<_>> = (0..7)
                .map(|id| {
                    (0..width)
                        .map(|i| ((i * 19 + id * 37 + i / 64) & usize::from(mask)) as u8)
                        .collect()
                })
                .collect();
            let f = Fixture::new(&q, (8, true), &rows, (bits, signed));
            for k in [1, 3, 7] {
                sweep(&f, k);
            }
        }
        let q = vec![0; width];
        let rows = vec![vec![255; width]; 3];
        let f = Fixture::new(&q, (8, true), &rows, (8, false));
        for audited in sweep(&f, 1) {
            assert_eq!(audited.result.cost.candidate_words, f.full_words());
            assert_eq!(audited.result.ranked, [(0, 0)]);
        }
        let mut q = vec![0; width];
        q[width - 1] = 1;
        let rows: Vec<_> = [254, 255, 255, 254]
            .map(|last| {
                let mut row = vec![0; width];
                row[width - 1] = last;
                row
            })
            .into();
        let f = Fixture::new(&q, (2, false), &rows, (8, false));
        for audited in sweep(&f, 1) {
            assert_eq!(audited.result.cost.candidate_words, f.full_words());
            assert_eq!(audited.result.ranked, [(1, 255)]);
            assert_eq!(audited.result.cost.ranking_tie_comparisons, 1);
        }
    }
}

#[test]
fn group_validation_empty_width_and_capacity() {
    for width in [0_usize, 65] {
        let q = Planes::from_codes(&vec![1; width], 2, false).unwrap();
        let rows = vec![q.clone(); 2];
        for g in [0, 3, 5, 7, 9, 15, 17, 31, 33, 63, 65, 128, usize::MAX] {
            assert!(matches!(
                select_traced(
                    &q,
                    &rows,
                    1,
                    Cadence::Group(g),
                    |_| panic!("invalid group evaluated"),
                    |_| panic!("invalid group reached post-rejection observer")
                ),
                Err(Error::Format)
            ));
        }
        if width == 0 {
            for g in GROUPS {
                let result = select_traced(
                    &q,
                    &rows,
                    1,
                    Cadence::Group(g),
                    |_| panic!("empty frontier"),
                    |_| panic!("empty post-rejection frontier"),
                )
                .unwrap();
                assert_eq!(result.ranked, [(0, 0)]);
                assert_eq!(result.cost, Cost::default());
            }
        }
    }
    let q = Planes::from_codes(&vec![255; MAX_WIDTH], 8, false).unwrap();
    let rows = vec![q.clone(); MAX_CANDIDATES];
    for g in GROUPS {
        let mut frontiers = 0;
        let result = select_observed(&q, &rows, MAX_CANDIDATES, Cadence::Group(g), |f| {
            frontiers += 1;
            assert_eq!(f.active.len(), MAX_CANDIDATES);
        })
        .unwrap();
        assert!(result
            .ranked
            .iter()
            .copied()
            .eq((0..MAX_CANDIDATES).map(|id| (id, 266_342_400))));
        assert_eq!(frontiers, 1 + 7 * 64_usize.div_ceil(g));
        assert_eq!(result.cost.frontier_checks, frontiers);
        assert_eq!(result.cost.candidate_words, MAX_CANDIDATES * 8 * 64);
        assert_eq!(result.cost.and_popcounts, result.cost.candidate_words * 8);
        assert_eq!(result.cost.threshold_values, MAX_CANDIDATES * frontiers);
        assert_eq!(
            result.cost.rejection_comparisons,
            MAX_CANDIDATES * frontiers
        );
        assert_eq!(result.cost.residual_products, 2 + 2 * 7 * 64);
        assert_eq!(result.cost.residual_updates, 2 * 7 * 64);
        assert_eq!(result.cost.query_summary_bytes, 16 * 64);
    }
    let one = Planes::from_codes(&[1], 2, false).unwrap();
    let other = Planes::from_codes(&[1], 4, false).unwrap();
    for g in GROUPS {
        for k in [0, 2] {
            assert!(matches!(
                select_observed(
                    &one,
                    std::slice::from_ref(&one),
                    k,
                    Cadence::Group(g),
                    |_| {}
                ),
                Err(Error::TopK)
            ));
        }
        assert!(matches!(
            select_observed(
                &one,
                &vec![one.clone(); MAX_CANDIDATES + 1],
                1,
                Cadence::Group(g),
                |_| {}
            ),
            Err(Error::TopK)
        ));
        assert!(matches!(
            select_observed(
                &one,
                &[one.clone(), other.clone()],
                1,
                Cadence::Group(g),
                |_| {}
            ),
            Err(Error::Shape)
        ));
    }
}

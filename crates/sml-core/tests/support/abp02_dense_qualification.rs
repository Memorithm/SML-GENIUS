use super::*;
use std::cmp::Reverse;

const WIDTHS: [usize; 9] = [0, 1, 63, 64, 65, 127, 128, 129, 4096];

fn oracle_values() -> [Option<i128>; 256] {
    std::array::from_fn(|code| signed_oracle::decode_units(code as u8))
}

fn pack_independently(codes: &[u8]) -> Vec<u64> {
    (0..8)
        .flat_map(|plane| {
            codes.chunks(64).map(move |chunk| {
                chunk.iter().enumerate().fold(0_u64, |word, (lane, code)| {
                    word | (u64::from((code >> plane) & 1) << lane)
                })
            })
        })
        .collect()
}

struct Fixture {
    query: Planes,
    candidates: Vec<Planes>,
    scores: Vec<i128>,
    ranked: Vec<(usize, i128)>,
}

impl Fixture {
    fn new(raw_query: &[u8], rows: &[Vec<u8>], from_words: bool) -> Self {
        let values = oracle_values();
        let scores: Vec<i128> = rows
            .iter()
            .map(|row| {
                assert_eq!(row.len(), raw_query.len());
                raw_query
                    .iter()
                    .zip(row)
                    .map(|(&q, &x)| {
                        values[usize::from(q)].unwrap() * values[usize::from(x)].unwrap()
                    })
                    .sum()
            })
            .collect();
        let mut ranked: Vec<_> = scores.iter().copied().enumerate().collect();
        // The correctness oracle uses signed-field values, scalar products,
        // and a stable key sort, independently of dense/prefix execution.
        ranked.sort_by_key(|&(id, score)| (Reverse(score), id));
        let admit = |codes: &[u8]| {
            if from_words {
                Planes::from_words(codes.len(), pack_independently(codes)).unwrap()
            } else {
                Planes::from_codes(codes).unwrap()
            }
        };
        Self {
            query: admit(raw_query),
            candidates: rows.iter().map(|row| admit(row)).collect(),
            scores,
            ranked,
        }
    }

    fn audit_dense(&self, k: usize, table: &DecodeTable) -> DenseSelection {
        let result = select_dense(&self.query, &self.candidates, k, table).unwrap();
        assert_eq!(result.ranked, self.ranked[..k]);
        let width = self.query.width;
        let n = self.candidates.len();
        let element_bytes = std::mem::size_of::<(usize, i128)>();
        let mut expected = DenseCost {
            output_bytes: k * element_bytes,
            retained_score_capacity_bytes: result.ranked.capacity() * element_bytes,
            ..DenseCost::default()
        };
        if width != 0 {
            expected.query_words = 8 * width.div_ceil(64);
            expected.query_lookups = width;
            expected.candidate_words = 8 * n * width.div_ceil(64);
            expected.candidate_lookups = n * width;
            expected.products = n * width;
            expected.additions = n * width;
            expected.query_value_bytes = width * std::mem::size_of::<i64>();
            expected.score_state_bytes = n * element_bytes;
            let mut scored: Vec<_> = self.scores.iter().copied().enumerate().collect();
            // Replay only library-sort instrumentation on independently
            // calculated scores. This is separate from the key-sort oracle
            // above, and does not claim an independent sorting algorithm.
            scored.sort_unstable_by(|a, b| {
                expected.ranking_comparisons += 1;
                let order = b.1.cmp(&a.1);
                if order.is_eq() {
                    expected.ranking_tie_comparisons += 1;
                    a.0.cmp(&b.0)
                } else {
                    order
                }
            });
            assert_eq!(scored, self.ranked);
        }
        // Vec guarantees at least the requested capacity, not equality on
        // every allocator. Keep nominal payload and observed capacity apart.
        assert!(result.ranked.capacity() >= if width == 0 { k } else { n });
        assert_eq!(result.cost, expected);
        assert_eq!(
            result.cost.retained_score_capacity_bytes,
            result.ranked.capacity() * element_bytes
        );
        result
    }

    fn audit_prefix(&self, k: usize, table: &PrefixTable) {
        for mode in [Mode::Full, Mode::Pruned] {
            let selected = select_traced(
                &self.query,
                &self.candidates,
                k,
                table,
                mode,
                |_| {},
                |_| {},
            )
            .unwrap();
            assert_eq!(selected.ranked, self.ranked[..k]);
        }
    }
}

#[test]
fn dense_decode_table_matches_all_finite_signed_field_values() {
    let table = DecodeTable::new();
    let values = oracle_values();
    let mut finite = 0;
    for (code, expected) in values.into_iter().enumerate() {
        if let Some(expected) = expected {
            assert_eq!(i128::from(table.values[code]), expected, "code={code:02x}");
            finite += 1;
        } else {
            assert_eq!(code, 0x80);
            // The LUT is for already admitted finite codes, not a NaR decoder.
            assert!(matches!(Planes::from_codes(&[code as u8]), Err(Error::NaR)));
            assert!(matches!(
                Planes::from_words(1, pack_independently(&[code as u8])),
                Err(Error::NaR)
            ));
        }
    }
    assert_eq!(finite, 255);
    assert_eq!(std::mem::size_of::<DecodeTable>(), 256 * 8);
    for (code, value) in [
        (0x00, 0_i64),
        (0x01, 1),
        (0x02, 16),
        (0x03, 64),
        (0x40, 1 << 24),
        (0x41, 9 << 21),
        (0x7f, 1 << 48),
        (0x81, -(1 << 48)),
        (0xff, -1),
    ] {
        assert_eq!(table.values[code], value);
    }
}

#[test]
fn dense_exhaustive_scalar_top_k_all_finite_codes() {
    let table = DecodeTable::new();
    let prefix = PrefixTable::new();
    let codes: Vec<_> = (0..=255_u16)
        .filter(|&code| code != 0x80)
        .map(|code| code as u8)
        .collect();
    let rows: Vec<_> = codes.iter().map(|&code| vec![code]).collect();
    let mut cases = 0;
    for code in codes {
        let f = Fixture::new(&[code], &rows, true);
        for k in [1, 3, 255] {
            f.audit_dense(k, &table);
            f.audit_prefix(k, &prefix);
            cases += 1;
        }
    }
    // Each finite query against the fixed bank containing each finite code
    // once. This is not exhaustive over all bank permutations/multiplicities.
    assert_eq!(cases, 765);
}

fn draw(seed: &mut u64) -> u8 {
    loop {
        *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let code = (*seed >> 56) as u8;
        if code != 0x80 {
            return code;
        }
    }
}

fn report(panel: usize, seed: u64, f: &Fixture, k: usize, cost: &DenseCost) {
    println!(
        "ABP02_DENSE panel={panel} seed=0x{seed:016x} width={} n={} k={k} query_words={} query_lookups={} candidate_words={} candidate_lookups={} products={} additions={} ranking_comparisons={} ranking_tie_comparisons={} query_value_bytes={} score_state_bytes={} output_bytes={} retained_score_capacity_bytes={}",
        f.query.width,
        f.candidates.len(),
        cost.query_words,
        cost.query_lookups,
        cost.candidate_words,
        cost.candidate_lookups,
        cost.products,
        cost.additions,
        cost.ranking_comparisons,
        cost.ranking_tie_comparisons,
        cost.query_value_bytes,
        cost.score_state_bytes,
        cost.output_bytes,
        cost.retained_score_capacity_bytes
    );
}

#[test]
fn dense_two_frozen_panels_exact_costs_and_prefix_parity() {
    let table = DecodeTable::new();
    let prefix = PrefixTable::new();
    let mut cases = 0;
    for (panel, initial_seed) in [(1, 0x4142503032000001_u64), (2, 0x4142503032000002_u64)] {
        let mut seed = initial_seed;
        for width in WIDTHS {
            let mut row = || (0..width).map(|_| draw(&mut seed)).collect::<Vec<_>>();
            let query = row();
            let rows: Vec<_> = (0..12).map(|_| row()).collect();
            let f = Fixture::new(&query, &rows, true);
            let query_words_before = f.query.words.clone();
            let candidate_words_before: Vec<_> =
                f.candidates.iter().map(|row| row.words.clone()).collect();
            for k in [1, 3, 12] {
                let selected = f.audit_dense(k, &table);
                f.audit_prefix(k, &prefix);
                report(panel, initial_seed, &f, k, &selected.cost);
                cases += 1;
            }
            assert_eq!(f.query.words, query_words_before);
            assert_eq!(
                f.candidates
                    .iter()
                    .map(|row| &row.words)
                    .collect::<Vec<_>>(),
                candidate_words_before.iter().collect::<Vec<_>>()
            );
        }
    }
    assert_eq!(cases, 54);
}

#[test]
fn dense_ragged_word_admission_and_late_nar() {
    let table = DecodeTable::new();
    let alphabet = [0, 1, 0x09, 0x3f, 0x40, 0x7f, 0x81, 0xbf, 0xff];
    for width in WIDTHS {
        let query: Vec<_> = (0..width).map(|i| alphabet[i % alphabet.len()]).collect();
        let rows: Vec<_> = (0..4)
            .map(|shift| {
                (0..width)
                    .map(|i| alphabet[(i + shift) % alphabet.len()])
                    .collect()
            })
            .collect();
        for from_words in [false, true] {
            let f = Fixture::new(&query, &rows, from_words);
            for k in [1, 3, 4] {
                f.audit_dense(k, &table);
            }
        }
        if width != 0 {
            for position in [0, width - 1] {
                let mut bad = query.clone();
                bad[position] = 0x80;
                assert!(matches!(Planes::from_codes(&bad), Err(Error::NaR)));
                assert!(matches!(
                    Planes::from_words(width, pack_independently(&bad)),
                    Err(Error::NaR)
                ));
            }
        }
        if width % 64 != 0 {
            let stride = width.div_ceil(64);
            for plane in 0..8 {
                let mut bad = pack_independently(&query);
                bad[plane * stride + stride - 1] |= 1_u64 << (width % 64);
                assert!(matches!(
                    Planes::from_words(width, bad),
                    Err(Error::Padding)
                ));
            }
        }
    }
}

#[test]
fn dense_sign_cancellation_zero_and_stable_late_ties() {
    let table = DecodeTable::new();
    let prefix = PrefixTable::new();
    for (query, winner) in [(0x40, 0), (0xc0, 1)] {
        let f = Fixture::new(&[query], &[vec![0x40], vec![0xc0]], false);
        assert_eq!(f.audit_dense(1, &table).ranked, [(winner, 1_i128 << 48)]);
        f.audit_prefix(1, &prefix);
    }
    let f = Fixture::new(
        &[0x7f, 0x81],
        &[vec![0x7f, 0x7f], vec![0x7f, 0x81], vec![0x81, 0x7f]],
        true,
    );
    assert_eq!(f.scores, [0, 1_i128 << 97, -(1_i128 << 97)]);
    for k in [1, 2, 3] {
        f.audit_dense(k, &table);
        f.audit_prefix(k, &prefix);
    }
    for width in WIDTHS.into_iter().filter(|&width| width != 0) {
        let rows: Vec<_> = [0x00, 0x7f, 0x81, 0xff]
            .map(|code| vec![code; width])
            .into();
        let zero = Fixture::new(&vec![0; width], &rows, true);
        for k in [1, 2, 4] {
            let selected = zero.audit_dense(k, &table);
            assert_eq!(
                selected.ranked,
                (0..k).map(|id| (id, 0)).collect::<Vec<_>>()
            );
            assert_eq!(selected.cost.candidate_words, 4 * 8 * width.div_ceil(64));
        }
        for last_codes in [
            [0x40, 0x41, 0x41, 0x40],
            [0x41, 0x40, 0x41, 0x40],
            [0x40, 0x40, 0x41, 0x41],
        ] {
            let rows: Vec<_> = last_codes
                .map(|last| {
                    let mut row = vec![0; width];
                    row[width - 1] = last;
                    row
                })
                .into();
            for sign in [0x40, 0xc0] {
                let mut query = vec![0; width];
                query[width - 1] = sign;
                let f = Fixture::new(&query, &rows, true);
                for k in [1, 2, 4] {
                    let selected = f.audit_dense(k, &table);
                    assert!(selected.cost.ranking_tie_comparisons > 0);
                    f.audit_prefix(k, &prefix);
                }
            }
        }
    }
}

#[test]
fn dense_maximum_capacity_and_empty_width() {
    let table = DecodeTable::new();
    let prefix = PrefixTable::new();
    let query = vec![0x7f; MAX_WIDTH];
    let rows: Vec<_> = (0..MAX_CANDIDATES)
        .map(|id| vec![if id % 2 == 0 { 0x7f } else { 0x81 }; MAX_WIDTH])
        .collect();
    let f = Fixture::new(&query, &rows, true);
    for k in [1, 3, MAX_CANDIDATES] {
        let selected = f.audit_dense(k, &table);
        for &(id, score) in &selected.ranked {
            assert_eq!(
                score,
                if id % 2 == 0 {
                    1_i128 << 108
                } else {
                    -(1_i128 << 108)
                }
            );
        }
    }
    f.audit_prefix(MAX_CANDIDATES, &prefix);
    let empty = Fixture::new(&[], &vec![Vec::new(); MAX_CANDIDATES], true);
    for k in [1, 3, MAX_CANDIDATES] {
        empty.audit_dense(k, &table);
        empty.audit_prefix(k, &prefix);
    }
}

#[test]
fn dense_invalid_selection_errors() {
    let table = DecodeTable::new();
    let one = Planes::from_codes(&[0x40]).unwrap();
    let empty = Planes::from_codes(&[]).unwrap();
    let invalid = |query: &Planes, candidates: &[Planes], k, error| {
        assert!(matches!(
            select_dense(query, candidates, k, &table),
            Err(actual) if actual == error
        ));
    };
    invalid(&one, &[], 1, Error::Shape);
    invalid(
        &one,
        &vec![one.clone(); MAX_CANDIDATES + 1],
        1,
        Error::Shape,
    );
    invalid(&one, std::slice::from_ref(&empty), 1, Error::Shape);
    invalid(&empty, std::slice::from_ref(&one), 1, Error::Shape);
    for k in [0, 2, usize::MAX] {
        invalid(&one, std::slice::from_ref(&one), k, Error::K);
    }
    invalid(&empty, std::slice::from_ref(&empty), 0, Error::K);
    assert!(matches!(
        Planes::from_codes(&vec![0; MAX_WIDTH + 1]),
        Err(Error::Shape)
    ));
    assert!(matches!(
        Planes::from_words(MAX_WIDTH + 1, vec![0; 8 * (MAX_WIDTH + 1).div_ceil(64)]),
        Err(Error::Shape)
    ));
}

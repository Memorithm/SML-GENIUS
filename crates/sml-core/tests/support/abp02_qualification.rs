use super::*;
use std::cmp::Reverse;

#[path = "../../../../research/boolean-posit/posit8_signed_decode_oracle.rs"]
pub(super) mod signed_oracle;

struct Oracle {
    values: [Option<i64>; 256],
    prefixes: Vec<Vec<Option<(i64, i64)>>>,
}

impl Oracle {
    fn new() -> Self {
        let values = std::array::from_fn(|code| {
            signed_oracle::decode_units(code as u8).map(|x| i64::try_from(x).unwrap())
        });
        // Enumerate compatible complete codes independently at every depth.
        // This is not the production tree's bottom-up union construction.
        let prefixes = (0..=8)
            .map(|depth| {
                let mut row: Vec<Option<(i64, i64)>> = vec![None; 1 << depth];
                for (code, value) in values.iter().copied().enumerate() {
                    if let Some(value) = value {
                        let slot = &mut row[code >> (8 - depth)];
                        *slot = Some(match *slot {
                            None => (value, value),
                            Some((low, high)) => (low.min(value), high.max(value)),
                        });
                    }
                }
                row
            })
            .collect();
        Self { values, prefixes }
    }

    fn value(&self, code: u8) -> i128 {
        i128::from(self.values[usize::from(code)].unwrap())
    }
}

fn pack_independently(codes: &[u8]) -> Vec<u64> {
    let mut result = Vec::new();
    for plane in 0..8 {
        for chunk in codes.chunks(64) {
            result.push(chunk.iter().enumerate().fold(0_u64, |word, (lane, code)| {
                word | (u64::from((code >> plane) & 1) << lane)
            }));
        }
    }
    result
}

fn code_ingestion(width: usize) -> IngestionCost {
    IngestionCost {
        codes_checked: width,
        packing_bit_updates: 8 * width,
        ..IngestionCost::default()
    }
}

struct Fixture {
    query: Planes,
    candidates: Vec<Planes>,
    ranked: Vec<(usize, i128)>,
    scores: Vec<i128>,
    // Depth 0..=8, then candidate: scalar extrema over every compatible code.
    limits: Vec<Vec<(i128, i128)>>,
}

impl Fixture {
    fn new(raw_query: &[u8], rows: &[Vec<u8>], oracle: &Oracle) -> Self {
        let query = Planes::from_codes(raw_query).unwrap();
        let candidates: Vec<_> = rows
            .iter()
            .map(|row| Planes::from_codes(row).unwrap())
            .collect();
        assert_eq!(query.ingestion, code_ingestion(raw_query.len()));
        assert!(candidates
            .iter()
            .all(|row| row.ingestion == code_ingestion(raw_query.len())));
        let q: Vec<_> = raw_query.iter().map(|&code| oracle.value(code)).collect();
        let scores: Vec<i128> = rows
            .iter()
            .map(|row| q.iter().zip(row).map(|(&a, &b)| a * oracle.value(b)).sum())
            .collect();
        let mut ranked: Vec<_> = scores.iter().copied().enumerate().collect();
        ranked.sort_by_key(|&(id, score)| (Reverse(score), id));
        let limits = (0..=8)
            .map(|depth| {
                rows.iter()
                    .map(|row| {
                        q.iter()
                            .zip(row)
                            .fold((0_i128, 0_i128), |(low, high), (&a, &code)| {
                                let prefix = usize::from(code) >> (8 - depth);
                                let (left, right) = oracle.prefixes[depth][prefix].unwrap();
                                let x = a * i128::from(left);
                                let y = a * i128::from(right);
                                (low + x.min(y), high + x.max(y))
                            })
                    })
                    .collect()
            })
            .collect();
        Self {
            query,
            candidates,
            ranked,
            scores,
            limits,
        }
    }

    fn full_words(&self) -> usize {
        8 * self.query.width.div_ceil(64) * self.candidates.len()
    }
}

#[derive(Debug)]
struct Snapshot {
    depth: usize,
    active: Vec<Candidate>,
    threshold: i128,
    cost: Cost,
}

impl Snapshot {
    fn copy(frontier: Frontier<'_>) -> Self {
        Self {
            depth: frontier.depth,
            active: frontier.active.to_vec(),
            threshold: frontier.threshold,
            cost: frontier.cost.clone(),
        }
    }
}

struct Audit {
    result: Selection,
    thresholds: Vec<i128>,
}

fn audit(f: &Fixture, k: usize, table: &PrefixTable, mode: Mode) -> Audit {
    let mut before = Vec::new();
    let mut after = Vec::new();
    let result = select_traced(
        &f.query,
        &f.candidates,
        k,
        table,
        mode,
        |frontier| before.push(Snapshot::copy(frontier)),
        |frontier| after.push(Snapshot::copy(frontier)),
    )
    .unwrap();
    assert_eq!(result.ranked, f.ranked[..k]);
    if f.query.width == 0 {
        assert!(before.is_empty());
        assert!(after.is_empty());
        assert_eq!(result.cost, Cost::default());
        return Audit {
            result,
            thresholds: Vec::new(),
        };
    }
    assert_eq!(before.len(), 8);
    assert_eq!(after.len(), 8);
    let width = f.query.width;
    let stride = width.div_ceil(64);
    let n = f.candidates.len();
    let mut expected = Cost {
        query_words: 8 * stride,
        query_decodes: width,
        query_value_bytes: 8 * width,
        prefix_state_bytes: n * width,
        active_state_bytes: n * std::mem::size_of::<Candidate>(),
        ..Cost::default()
    };
    let mut ids: Vec<_> = (0..n).collect();
    let mut thresholds = Vec::new();
    for (depth, (prior, retained)) in (1..=8).zip(before.iter().zip(&after)) {
        assert_eq!(prior.depth, depth);
        assert_eq!(retained.depth, depth);
        assert!(ids.len() >= k);
        let mut wanted: Vec<_> = ids
            .iter()
            .map(|&id| {
                let (low, high) = f.limits[depth][id];
                let (parent_low, parent_high) = f.limits[depth - 1][id];
                assert!(parent_low <= low && high <= parent_high);
                assert!((low..=high).contains(&f.scores[id]));
                Candidate { id, low, high }
            })
            .collect();
        assert_eq!(prior.active, wanted);
        let lanes = ids.len() * width;
        expected.candidate_words += ids.len() * stride;
        expected.prefix_updates += lanes;
        expected.interval_lookups += lanes;
        expected.bound_products += 2 * lanes;
        expected.bound_additions += 2 * lanes;
        expected.frontier_checks += 1;
        expected.threshold_values += ids.len();
        expected.threshold_peak_bytes = expected.threshold_peak_bytes.max(16 * ids.len());
        let mut lower: Vec<_> = wanted.iter().map(|row| row.low).collect();
        let mut ascending = lower.clone();
        ascending.sort_unstable();
        let threshold = ascending[ascending.len() - k];
        // The sort is replayed on independently calculated bounds to count
        // comparator invocations, separately from deciding the kth value.
        lower.sort_unstable_by(|a, b| {
            expected.threshold_comparisons += 1;
            b.cmp(a)
        });
        assert_eq!(prior.threshold, threshold);
        assert_eq!(prior.cost, expected);
        if mode == Mode::Pruned {
            expected.rejection_comparisons += wanted.len();
            wanted.retain(|row| row.high >= threshold);
        }
        assert_eq!(retained.threshold, threshold);
        assert_eq!(retained.active, wanted);
        assert_eq!(retained.cost, expected);
        ids = wanted.iter().map(|row| row.id).collect();
        assert!(f.ranked[..k].iter().all(|&(id, _)| ids.contains(&id)));
        thresholds.push(threshold);
    }
    // Use the same element layout for library sorting. Scores and surviving
    // identities come from the independent scalar oracle and rejection audit.
    let mut ranked: Vec<_> = ids
        .iter()
        .map(|&id| Candidate {
            id,
            low: f.scores[id],
            high: f.scores[id],
        })
        .collect();
    ranked.sort_unstable_by(|a, b| {
        expected.ranking_comparisons += 1;
        let order = b.low.cmp(&a.low);
        if order.is_eq() {
            expected.ranking_tie_comparisons += 1;
            a.id.cmp(&b.id)
        } else {
            order
        }
    });
    assert_eq!(result.cost, expected);
    Audit { result, thresholds }
}

fn pair(f: &Fixture, k: usize, table: &PrefixTable) -> [Audit; 2] {
    let full = audit(f, k, table, Mode::Full);
    let pruned = audit(f, k, table, Mode::Pruned);
    assert_eq!(full.thresholds, pruned.thresholds);
    assert_eq!(full.result.cost.candidate_words, f.full_words());
    assert!(pruned.result.cost.candidate_words <= full.result.cost.candidate_words);
    assert!(pruned.result.cost.prefix_updates <= full.result.cost.prefix_updates);
    if k == f.candidates.len() {
        let mut projected = pruned.result.cost.clone();
        projected.rejection_comparisons = 0;
        assert_eq!(projected, full.result.cost);
    }
    [full, pruned]
}

#[test]
fn exhaustive_codes_prefixes_and_products() {
    let oracle = Oracle::new();
    let table = PrefixTable::new();
    let frozen = [
        (0x00, 0),
        (0x01, 1),
        (0x02, 1_i64 << 4),
        (0x03, 1 << 6),
        (0x09, 3 << 11),
        (0x3f, 15 << 20),
        (0x40, 1 << 24),
        (0x41, 9 << 21),
        (0x50, 1 << 26),
        (0x51, 9 << 23),
        (0x7c, 1 << 40),
        (0x7d, 1 << 42),
        (0x7e, 1 << 44),
        (0x7f, 1 << 48),
        (0x81, -(1 << 48)),
        (0xbf, -(9 << 21)),
        (0xc0, -(1 << 24)),
        (0xff, -1),
    ];
    for (code, value) in frozen {
        assert_eq!(oracle.values[code], Some(value));
    }
    let mut finite = 0;
    for code in 0..=255_u16 {
        match oracle.values[usize::from(code)] {
            Some(value) => {
                assert_eq!(decode(code as u8), Ok(value));
                finite += 1;
            }
            None => assert_eq!(decode(code as u8), Err(Error::NaR)),
        }
    }
    assert_eq!(finite, 255);
    assert_eq!(oracle.values[0x80], None);
    assert_eq!(oracle.value(0x41) - oracle.value(0x40), 1_i128 << 21);
    assert_eq!(oracle.value(0x51) - oracle.value(0x50), 1_i128 << 23);
    let frozen_prefixes = [
        (0, 0, (-(1_i64 << 48), 1_i64 << 48)),
        (1, 0, (0, 1 << 48)),
        (1, 1, (-(1 << 48), -1)),
        (7, 0, (0, 1)),
        (7, 64, (-(1 << 48), -(1 << 48))),
        (7, 127, (-16, -1)),
    ];
    for (depth, prefix, bounds) in frozen_prefixes {
        assert_eq!(oracle.prefixes[depth][prefix], Some(bounds));
    }
    let mut nodes = 0;
    let mut empty = 0;
    for depth in 0..=8 {
        for prefix in 0..1_usize << depth {
            let actual = table.bounds(depth, prefix as u8).unwrap();
            assert_eq!(
                actual.map(|b| (b.low, b.high)),
                oracle.prefixes[depth][prefix]
            );
            if let Some(bounds) = actual {
                assert!(!bounds.is_empty());
                if depth < 8 {
                    for child in [2 * prefix, 2 * prefix + 1] {
                        if let Some(b) = table.bounds(depth + 1, child as u8).unwrap() {
                            assert!(bounds.low <= b.low && b.high <= bounds.high);
                        }
                    }
                }
            } else {
                assert_eq!((depth, prefix), (8, 0x80));
                empty += 1;
            }
            nodes += 1;
        }
        if depth < 8 {
            assert_eq!(table.bounds(depth, (1 << depth) as u8), Err(Error::Prefix));
        }
    }
    for depth in [9, usize::MAX] {
        assert_eq!(table.bounds(depth, 0), Err(Error::Prefix));
    }
    assert_eq!((nodes, empty), (511, 1));
    let mut products = 0;
    for q in oracle.values.iter().copied().flatten() {
        for (code, c) in oracle.values.iter().copied().enumerate() {
            if let Some(c) = c {
                let exact = i128::from(q) * i128::from(c);
                for depth in 0..=8 {
                    let b = table
                        .bounds(depth, (code >> (8 - depth)) as u8)
                        .unwrap()
                        .unwrap();
                    let a = i128::from(q) * i128::from(b.low);
                    let z = i128::from(q) * i128::from(b.high);
                    assert!((a.min(z)..=a.max(z)).contains(&exact));
                    if depth == 8 {
                        assert_eq!((a, z), (exact, exact));
                    }
                    products += 1;
                }
            }
        }
    }
    assert_eq!(products, 255 * 255 * 9);
}

#[test]
fn packing_admission_padding_and_late_nar() {
    for width in [0_usize, 1, 63, 64, 65, 127, 128, 129, 4096] {
        let raw: Vec<_> = (0..width)
            .map(|i| [0, 0x01, 0x40, 0x7f, 0x81, 0xc0, 0xff][i % 7])
            .collect();
        let words = pack_independently(&raw);
        let packed = Planes::from_codes(&raw).unwrap();
        let admitted = Planes::from_words(width, words.clone()).unwrap();
        assert_eq!(packed.width, width);
        assert_eq!(packed.words, words);
        assert_eq!(packed.words, admitted.words);
        assert_eq!(packed.ingestion, code_ingestion(width));
        let stride = width.div_ceil(64);
        assert_eq!(
            admitted.ingestion,
            IngestionCost {
                validation_words: 8 * stride,
                padding_words_checked: if width % 64 == 0 { 0 } else { 8 },
                ..IngestionCost::default()
            }
        );
        for plane in 0..8 {
            for block in 0..stride {
                assert_eq!(packed.word(plane, block), words[plane * stride + block]);
            }
        }
        let mut too_many = words.clone();
        too_many.push(0);
        assert!(matches!(
            Planes::from_words(width, too_many),
            Err(Error::Shape)
        ));
        if !words.is_empty() {
            assert!(matches!(
                Planes::from_words(width, words[..words.len() - 1].to_vec()),
                Err(Error::Shape)
            ));
        }
        if width % 64 != 0 {
            for plane in 0..8 {
                let mut bad = words.clone();
                bad[plane * stride + stride - 1] |= 1_u64 << (width % 64);
                assert!(matches!(
                    Planes::from_words(width, bad),
                    Err(Error::Padding)
                ));
            }
        }
        if width != 0 {
            for position in [0, width - 1] {
                let mut bad = raw.clone();
                bad[position] = 0x80;
                assert!(matches!(Planes::from_codes(&bad), Err(Error::NaR)));
                assert!(matches!(
                    Planes::from_words(width, pack_independently(&bad)),
                    Err(Error::NaR)
                ));
            }
        }
    }
    for code in 0..=255_u16 {
        let raw = [code as u8];
        let words = pack_independently(&raw);
        if code == 0x80 {
            assert!(matches!(Planes::from_words(1, words), Err(Error::NaR)));
        } else {
            assert_eq!(Planes::from_words(1, words.clone()).unwrap().words, words);
        }
    }
    assert!(matches!(
        Planes::from_codes(&vec![0; MAX_WIDTH + 1]),
        Err(Error::Shape)
    ));
    assert!(matches!(
        Planes::from_words(MAX_WIDTH + 1, vec![0; 8 * (MAX_WIDTH + 1).div_ceil(64)]),
        Err(Error::Shape)
    ));
}

const COST_NAMES: [&str; 17] = [
    "query_words",
    "query_decodes",
    "candidate_words",
    "prefix_updates",
    "interval_lookups",
    "bound_products",
    "bound_additions",
    "frontier_checks",
    "threshold_values",
    "threshold_comparisons",
    "rejection_comparisons",
    "ranking_comparisons",
    "ranking_tie_comparisons",
    "query_value_bytes",
    "prefix_state_bytes",
    "active_state_bytes",
    "threshold_peak_bytes",
];

fn cost_values(c: &Cost) -> [usize; 17] {
    [
        c.query_words,
        c.query_decodes,
        c.candidate_words,
        c.prefix_updates,
        c.interval_lookups,
        c.bound_products,
        c.bound_additions,
        c.frontier_checks,
        c.threshold_values,
        c.threshold_comparisons,
        c.rejection_comparisons,
        c.ranking_comparisons,
        c.ranking_tie_comparisons,
        c.query_value_bytes,
        c.prefix_state_bytes,
        c.active_state_bytes,
        c.threshold_peak_bytes,
    ]
}

fn report(panel: usize, seed: u64, f: &Fixture, k: usize, mode: &str, c: &Cost) {
    print!("ABP02 panel={panel} seed=0x{seed:016x} width={} n={} k={k} mode={mode} full_candidate_words={} candidate_bytes={} full_candidate_bytes={}",
        f.query.width, f.candidates.len(), f.full_words(), 8 * c.candidate_words, 8 * f.full_words());
    for (name, value) in COST_NAMES.into_iter().zip(cost_values(c)) {
        print!(" {name}={value}");
    }
    let mut candidate_ingestion = IngestionCost::default();
    for row in &f.candidates {
        candidate_ingestion.codes_checked += row.ingestion.codes_checked;
        candidate_ingestion.packing_bit_updates += row.ingestion.packing_bit_updates;
        candidate_ingestion.validation_words += row.ingestion.validation_words;
        candidate_ingestion.padding_words_checked += row.ingestion.padding_words_checked;
    }
    for (name, ingestion) in [
        ("query", &f.query.ingestion),
        ("candidates", &candidate_ingestion),
    ] {
        print!(" {name}_codes_checked={} {name}_packing_bit_updates={} {name}_validation_words={} {name}_padding_words_checked={}",
            ingestion.codes_checked, ingestion.packing_bit_updates, ingestion.validation_words, ingestion.padding_words_checked);
    }
    println!();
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

#[test]
fn two_preregistered_panels_all_frontiers_and_costs() {
    let oracle = Oracle::new();
    let table = PrefixTable::new();
    println!("\nABP02_TABLE entries=511 payload_bytes={} declared_decodes=256 declared_unions=255 scope=once_before_both_panels", std::mem::size_of::<PrefixTable>());
    let mut calls = 0;
    for (panel, seed_initial) in [(1, 0x4142503032000001_u64), (2, 0x4142503032000002_u64)] {
        let mut seed = seed_initial;
        for width in [0_usize, 1, 63, 64, 65, 127, 128, 129, 4096] {
            let mut row = || (0..width).map(|_| draw(&mut seed)).collect::<Vec<_>>();
            let q = row();
            let rows: Vec<_> = (0..12).map(|_| row()).collect();
            let f = Fixture::new(&q, &rows, &oracle);
            for k in [1, 3, 12] {
                for (mode, audited) in ["full", "pruned"].into_iter().zip(pair(&f, k, &table)) {
                    report(panel, seed_initial, &f, k, mode, &audited.result.cost);
                    calls += 1;
                }
            }
        }
    }
    assert_eq!(calls, 108);
}

#[test]
fn exhaustive_scalar_top_k_all_finite_codes() {
    let oracle = Oracle::new();
    let table = PrefixTable::new();
    let codes: Vec<_> = (0..=255_u16)
        .filter(|&x| x != 0x80)
        .map(|x| x as u8)
        .collect();
    let rows: Vec<_> = codes.iter().map(|&code| vec![code]).collect();
    let mut cases = 0;
    for code in codes {
        let f = Fixture::new(&[code], &rows, &oracle);
        for k in [1, 3, 255] {
            pair(&f, k, &table);
            cases += 1;
        }
    }
    assert_eq!(cases, 765);
}

#[test]
fn signs_cancellation_zero_and_late_ties() {
    let oracle = Oracle::new();
    let table = PrefixTable::new();
    for (q, winner) in [(0x40, 0), (0xc0, 1)] {
        let f = Fixture::new(&[q], &[vec![0x40], vec![0xc0]], &oracle);
        let [full, pruned] = pair(&f, 1, &table);
        assert_eq!(pruned.result.ranked, [(winner, 1_i128 << 48)]);
        assert_eq!(full.result.cost.candidate_words, 16);
        assert_eq!(pruned.result.cost.candidate_words, 9);
    }
    let f = Fixture::new(
        &[0x7f, 0x81],
        &[vec![0x7f, 0x7f], vec![0x7f, 0x81], vec![0x81, 0x7f]],
        &oracle,
    );
    assert_eq!(f.scores, [0, 1_i128 << 97, -(1_i128 << 97)]);
    for k in [1, 2, 3] {
        pair(&f, k, &table);
    }
    for width in [1_usize, 63, 64, 65, 127, 128, 129, 4096] {
        let rows: Vec<_> = [0x00, 0x7f, 0x81, 0xff]
            .map(|code| vec![code; width])
            .into();
        let f = Fixture::new(&vec![0; width], &rows, &oracle);
        for audited in pair(&f, 1, &table) {
            assert_eq!(audited.result.ranked, [(0, 0)]);
            assert_eq!(audited.result.cost.candidate_words, f.full_words());
        }
        let mut q = vec![0; width];
        q[width - 1] = 0x40;
        let rows: Vec<_> = [0x40, 0x41, 0x41, 0x40]
            .map(|last| {
                let mut row = vec![0; width];
                row[width - 1] = last;
                row
            })
            .into();
        let mut f = Fixture::new(&q, &rows, &oracle);
        // Repeat these end-of-word cases through the separate word admission
        // path, while retaining the same independent scalar expectations.
        f.query = Planes::from_words(width, pack_independently(&q)).unwrap();
        f.candidates = rows
            .iter()
            .map(|row| Planes::from_words(width, pack_independently(row)).unwrap())
            .collect();
        for audited in pair(&f, 1, &table) {
            assert_eq!(audited.result.ranked, [(1, 9_i128 << 45)]);
            assert_eq!(audited.result.cost.candidate_words, f.full_words());
            assert!(audited.result.cost.ranking_tie_comparisons > 0);
        }
    }
}

#[test]
fn maximum_capacity_empty_width_and_invalid_selection() {
    let oracle = Oracle::new();
    let table = PrefixTable::new();
    let raw = vec![0x7f; MAX_WIDTH];
    let rows: Vec<_> = (0..MAX_CANDIDATES)
        .map(|id| vec![if id % 2 == 0 { 0x7f } else { 0x81 }; MAX_WIDTH])
        .collect();
    let f = Fixture::new(&raw, &rows, &oracle);
    for audited in pair(&f, MAX_CANDIDATES, &table) {
        assert_eq!(audited.result.ranked.len(), MAX_CANDIDATES);
        for &(id, score) in &audited.result.ranked {
            assert_eq!(
                score,
                if id % 2 == 0 {
                    1_i128 << 108
                } else {
                    -(1_i128 << 108)
                }
            );
        }
        assert_eq!(audited.result.cost.candidate_words, MAX_CANDIDATES * 8 * 64);
    }
    let empty = Fixture::new(&[], &vec![Vec::new(); MAX_CANDIDATES], &oracle);
    for k in [1, 3, MAX_CANDIDATES] {
        pair(&empty, k, &table);
    }
    let one = Planes::from_codes(&[0x40]).unwrap();
    let empty_row = Planes::from_codes(&[]).unwrap();
    for mode in [Mode::Full, Mode::Pruned] {
        let invalid = |query: &Planes, candidates: &[Planes], k, error| {
            assert!(matches!(select_traced(query, candidates, k, &table, mode,
                |_| panic!("invalid selection reached pre-rejection observer"),
                |_| panic!("invalid selection reached post-rejection observer")), Err(actual) if actual == error));
        };
        invalid(&one, &[], 1, Error::Shape);
        invalid(
            &one,
            &vec![one.clone(); MAX_CANDIDATES + 1],
            1,
            Error::Shape,
        );
        invalid(&one, std::slice::from_ref(&empty_row), 1, Error::Shape);
        for k in [0, 2] {
            invalid(&one, std::slice::from_ref(&one), k, Error::K);
        }
        invalid(&empty_row, std::slice::from_ref(&empty_row), 0, Error::K);
    }
}

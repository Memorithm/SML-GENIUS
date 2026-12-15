//! Qualification of the differential engine against independent signed
//! Posit decoding, all prefix completions, P1 frontiers and the dense scorer.
//! These are correctness and logical-work tests, not timing measurements.

use super::*;
use std::cmp::Reverse;

const WIDTHS: [usize; 9] = [0, 1, 63, 64, 65, 127, 128, 129, 4096];

struct Oracle {
    values: [Option<i128>; 256],
    prefixes: Vec<Vec<Option<(i128, i128)>>>,
}

impl Oracle {
    fn new() -> Self {
        let values = std::array::from_fn(|code| signed_oracle::decode_units(code as u8));
        // Enumerate all finite completions separately at every depth. Neither
        // production decoder nor the bottom-up production tree is used here.
        let prefixes = (0..=8)
            .map(|depth| {
                let mut row = vec![None; 1 << depth];
                for (code, value) in values.iter().enumerate() {
                    if let Some(value) = *value {
                        let prefix = code >> (8 - depth);
                        row[prefix] = Some(match row[prefix] {
                            None => (value, value),
                            Some((low, high)) => (value.min(low), value.max(high)),
                        });
                    }
                }
                row
            })
            .collect();
        Self { values, prefixes }
    }
}

fn pack_independently(codes: &[u8]) -> Vec<u64> {
    (0..8)
        .flat_map(|plane| {
            codes.chunks(64).map(move |chunk| {
                chunk.iter().enumerate().fold(0, |word, (lane, code)| {
                    word | (u64::from((code >> plane) & 1) << lane)
                })
            })
        })
        .collect()
}

struct Fixture {
    query: Planes,
    candidates: Vec<Planes>,
    query_values: Vec<i128>,
    raw_rows: Vec<Vec<u8>>,
    scores: Vec<i128>,
    ranked: Vec<(usize, i128)>,
    limits: Vec<Vec<(i128, i128)>>,
    nonzero: usize,
}

impl Fixture {
    fn new(oracle: &Oracle, query: Vec<u8>, rows: Vec<Vec<u8>>, packed: bool) -> Self {
        let admit = |codes: &[u8]| {
            if packed {
                Planes::from_words(codes.len(), pack_independently(codes)).unwrap()
            } else {
                Planes::from_codes(codes).unwrap()
            }
        };
        let query_values: Vec<_> = query
            .iter()
            .map(|&code| oracle.values[usize::from(code)].unwrap())
            .collect();
        let scores: Vec<_> = rows
            .iter()
            .map(|row| {
                assert_eq!(row.len(), query.len());
                query_values
                    .iter()
                    .zip(row)
                    .map(|(&q, &code)| q * oracle.values[usize::from(code)].unwrap())
                    .sum()
            })
            .collect();
        let mut ranked: Vec<_> = scores.iter().copied().enumerate().collect();
        ranked.sort_by_key(|&(id, score)| (Reverse(score), id));
        let limits = (0..=8)
            .map(|depth| {
                rows.iter()
                    .map(|row| {
                        query_values.iter().zip(row).fold(
                            (0_i128, 0_i128),
                            |(low, high), (&q, &code)| {
                                let prefix = usize::from(code) >> (8 - depth);
                                let (a, b) = oracle.prefixes[depth][prefix].unwrap();
                                let (a, b) = (q * a, q * b);
                                (low + a.min(b), high + a.max(b))
                            },
                        )
                    })
                    .collect()
            })
            .collect();
        Self {
            query: admit(&query),
            candidates: rows.iter().map(|row| admit(row)).collect(),
            nonzero: query_values.iter().filter(|&&q| q != 0).count(),
            query_values,
            raw_rows: rows,
            scores,
            ranked,
            limits,
        }
    }
}

struct PrefixSnapshot {
    depth: usize,
    active: Vec<Candidate>,
    threshold: i128,
    cost: Cost,
}

impl From<Frontier<'_>> for PrefixSnapshot {
    fn from(frontier: Frontier<'_>) -> Self {
        Self {
            depth: frontier.depth,
            active: frontier.active.to_vec(),
            threshold: frontier.threshold,
            cost: frontier.cost.clone(),
        }
    }
}

struct DeltaSnapshot {
    depth: usize,
    active: Vec<Candidate>,
    threshold: i128,
    cost: DeltaCost,
}

impl From<DeltaFrontier<'_>> for DeltaSnapshot {
    fn from(frontier: DeltaFrontier<'_>) -> Self {
        Self {
            depth: frontier.depth,
            active: frontier.active.to_vec(),
            threshold: frontier.threshold,
            cost: frontier.cost.clone(),
        }
    }
}

struct Audited {
    selection: DeltaSelection,
    active_counts: Vec<usize>,
    visits: usize,
    terminal_zero_edges: usize,
    prefix_products: usize,
}

fn assert_cost(
    fixture: &Fixture,
    cost: &DeltaCost,
    prefix_cost: &Cost,
    visits: usize,
    terminal_zero_edges: usize,
    depth: usize,
) {
    let width = fixture.query.width;
    let count = fixture.candidates.len();
    let products = fixture.nonzero * visits - terminal_zero_edges;
    assert_eq!(cost.common.bound_products, products);
    assert_eq!(cost.common.bound_additions, products);
    assert_eq!(cost.zero_query_skips, (width - fixture.nonzero) * visits);
    assert_eq!(cost.zero_delta_skips, terminal_zero_edges);
    assert_eq!(
        products + cost.zero_query_skips + cost.zero_delta_skips,
        cost.common.prefix_updates
    );
    assert_eq!(cost.root_abs_values, width);
    assert_eq!(cost.root_sum_additions, width);
    assert_eq!(cost.root_shifts, usize::from(width != 0));
    assert_eq!(
        cost.initial_bound_assignments,
        2 * count * usize::from(width != 0)
    );
    assert_eq!(cost.common.query_words, 8 * width.div_ceil(64));
    assert_eq!(cost.common.query_decodes, width);
    assert_eq!(cost.common.candidate_words, width.div_ceil(64) * visits);
    assert_eq!(cost.common.prefix_updates, width * visits);
    assert_eq!(cost.common.interval_lookups, width * visits);
    assert_eq!(cost.common.frontier_checks, depth);
    assert_eq!(cost.common.threshold_values, visits);
    assert_eq!(
        cost.common.query_value_bytes,
        width * std::mem::size_of::<i64>()
    );
    assert_eq!(cost.common.prefix_state_bytes, count * width);
    assert_eq!(
        cost.common.active_state_bytes,
        count * std::mem::size_of::<Candidate>() * usize::from(width != 0)
    );
    assert_eq!(
        cost.common.threshold_peak_bytes,
        count * std::mem::size_of::<i128>() * usize::from(width != 0)
    );
    // All traversal, threshold, rejection, ranking and payload counters must
    // remain those of P1. Only its two-endpoint arithmetic is replaced.
    let mut projected = prefix_cost.clone();
    projected.bound_products = products;
    projected.bound_additions = products;
    assert_eq!(cost.common, projected);
}

fn audit(
    fixture: &Fixture,
    k: usize,
    prefix_table: &PrefixTable,
    delta_table: &DeltaTable,
    decode_table: &DecodeTable,
    mode: Mode,
) -> Audited {
    let mut prefix_before = Vec::new();
    let mut prefix_after = Vec::new();
    let prefix = select_traced(
        &fixture.query,
        &fixture.candidates,
        k,
        prefix_table,
        mode,
        |frontier| prefix_before.push(PrefixSnapshot::from(frontier)),
        |frontier| prefix_after.push(PrefixSnapshot::from(frontier)),
    )
    .unwrap();
    let mut before = Vec::new();
    let mut after = Vec::new();
    let selection = select_delta_traced(
        &fixture.query,
        &fixture.candidates,
        k,
        delta_table,
        mode,
        |frontier| before.push(DeltaSnapshot::from(frontier)),
        |frontier| after.push(DeltaSnapshot::from(frontier)),
    )
    .unwrap();
    let dense = select_dense(&fixture.query, &fixture.candidates, k, decode_table).unwrap();
    assert_eq!(selection.ranked, fixture.ranked[..k]);
    assert_eq!(prefix.ranked, fixture.ranked[..k]);
    assert_eq!(dense.ranked, fixture.ranked[..k]);
    let output_size = std::mem::size_of::<(usize, i128)>();
    assert_eq!(selection.cost.output_bytes, k * output_size);
    assert_eq!(
        selection.cost.retained_output_capacity_bytes,
        selection.ranked.capacity() * output_size
    );
    assert!(selection.cost.retained_output_capacity_bytes >= selection.cost.output_bytes);

    let frontier_count = if fixture.query.width == 0 { 0 } else { 8 };
    assert_eq!(before.len(), frontier_count);
    assert_eq!(after.len(), frontier_count);
    assert_eq!(prefix_before.len(), frontier_count);
    assert_eq!(prefix_after.len(), frontier_count);
    let mut ids: Vec<_> = (0..fixture.candidates.len()).collect();
    let mut visits = 0;
    let mut terminal_zero_edges = 0;
    let mut active_counts = Vec::new();
    for index in 0..frontier_count {
        let depth = index + 1;
        visits += ids.len();
        active_counts.push(ids.len());
        if depth == 8 {
            terminal_zero_edges = ids
                .iter()
                .map(|&id| {
                    fixture
                        .query_values
                        .iter()
                        .zip(&fixture.raw_rows[id])
                        .filter(|(q, code)| **q != 0 && **code == 0x81)
                        .count()
                })
                .sum();
        }
        let expected: Vec<_> = ids
            .iter()
            .map(|&id| {
                let (low, high) = fixture.limits[depth][id];
                let (previous_low, previous_high) = fixture.limits[depth - 1][id];
                assert!(previous_low <= low && high <= previous_high);
                assert!(low <= fixture.scores[id] && fixture.scores[id] <= high);
                if depth == 8 {
                    assert_eq!((low, high), (fixture.scores[id], fixture.scores[id]));
                }
                Candidate { id, low, high }
            })
            .collect();
        let mut lower: Vec<_> = expected.iter().map(|row| row.low).collect();
        lower.sort();
        let threshold = lower[lower.len() - k];
        for snapshot in [&prefix_before[index], &prefix_after[index]] {
            assert_eq!(snapshot.depth, depth);
            assert_eq!(snapshot.threshold, threshold);
        }
        for snapshot in [&before[index], &after[index]] {
            assert_eq!(snapshot.depth, depth);
            assert_eq!(snapshot.threshold, threshold);
        }
        assert_eq!(before[index].active, expected);
        assert_eq!(prefix_before[index].active, expected);
        assert_cost(
            fixture,
            &before[index].cost,
            &prefix_before[index].cost,
            visits,
            terminal_zero_edges,
            depth,
        );
        let retained: Vec<_> = expected
            .into_iter()
            .filter(|row| mode == Mode::Full || row.high >= threshold)
            .collect();
        assert!(retained.len() >= k);
        assert_eq!(after[index].active, retained);
        assert_eq!(prefix_after[index].active, retained);
        assert_cost(
            fixture,
            &after[index].cost,
            &prefix_after[index].cost,
            visits,
            terminal_zero_edges,
            depth,
        );
        ids = retained.iter().map(|row| row.id).collect();
        for &(winner, _) in &fixture.ranked[..k] {
            assert!(
                ids.contains(&winner),
                "winner {winner} rejected at depth {depth}"
            );
        }
    }
    assert_cost(
        fixture,
        &selection.cost,
        &prefix.cost,
        visits,
        terminal_zero_edges,
        frontier_count,
    );
    if fixture.query.width != 0 {
        assert!(
            selection.cost.common.bound_products
                >= fixture.nonzero * (fixture.candidates.len() + 6 * k)
        );
    }
    Audited {
        selection,
        active_counts,
        visits,
        terminal_zero_edges,
        prefix_products: prefix.cost.bound_products,
    }
}

#[test]
fn delta_table_exhaustive_prefix_edges_and_extreme_signed_product() {
    let oracle = Oracle::new();
    let table = DeltaTable::new().unwrap();
    assert_eq!(table.radius, 1_i64 << 48);
    assert_eq!(table.entries.len(), 511);
    assert_eq!(oracle.prefixes[0][0], Some((-(1_i128 << 48), 1_i128 << 48)));
    let (mut finite, mut raises_low, mut lowers_high, mut zero, mut empty) = (0, 0, 0, 0, 0);
    for depth in 1..=8 {
        for prefix in 0..(1 << depth) {
            let actual = table.step(depth, prefix as u8).unwrap();
            let parent = oracle.prefixes[depth - 1][prefix / 2].unwrap();
            match oracle.prefixes[depth][prefix] {
                Some(child) => {
                    finite += 1;
                    assert!(parent.0 <= child.0 && child.1 <= parent.1);
                    assert!(child.0 == parent.0 || child.1 == parent.1);
                    // Sum the independent endpoint differences after checking
                    // that at most one differs; do not copy the engine branch.
                    let delta = (child.0 - parent.0) + (child.1 - parent.1);
                    assert_eq!(
                        actual.map(i128::from),
                        Some(delta),
                        "depth={depth} prefix={prefix}"
                    );
                    raises_low += usize::from(child.0 > parent.0);
                    lowers_high += usize::from(child.1 < parent.1);
                    if delta == 0 {
                        zero += 1;
                        assert_eq!((depth, prefix), (8, 0x81));
                    }
                }
                None => {
                    empty += 1;
                    assert_eq!((depth, prefix), (8, 0x80));
                    assert_eq!(actual, None);
                }
            }
        }
    }
    assert_eq!(
        (finite, raises_low, lowers_high, zero, empty),
        (509, 254, 254, 1, 1)
    );
    for depth in [0, 9, usize::MAX] {
        assert_eq!(table.step(depth, 0), Err(Error::Prefix));
    }
    for depth in 1..8 {
        assert_eq!(table.step(depth, 1 << depth), Err(Error::Prefix));
        assert_eq!(table.step(depth, 255), Err(Error::Prefix));
    }
    assert_eq!(table.step(1, 1).unwrap(), Some(-((1_i64 << 48) + 1)));
    let product = oracle.values[0x7f].unwrap() * i128::from(table.step(1, 1).unwrap().unwrap());
    assert_eq!(product, -((1_i128 << 96) + (1_i128 << 48)));
    let fixture = Fixture::new(&oracle, vec![0x7f], vec![vec![0x81]], false);
    assert_eq!(fixture.limits[1][0], (-(1_i128 << 96), -(1_i128 << 48)));
    audit(
        &fixture,
        1,
        &PrefixTable::new(),
        &table,
        &DecodeTable::new(),
        Mode::Full,
    );
}

#[test]
fn delta_exhaustive_scalar_rankings_and_frontiers() {
    let oracle = Oracle::new();
    let prefix_table = PrefixTable::new();
    let delta_table = DeltaTable::new().unwrap();
    let decode_table = DecodeTable::new();
    let finite: Vec<_> = (0..=255_u8).filter(|&code| code != 0x80).collect();
    let rows: Vec<_> = finite.iter().map(|&code| vec![code]).collect();
    let mut configurations = 0;
    for query in finite {
        let fixture = Fixture::new(&oracle, vec![query], rows.clone(), false);
        for k in [1, 3, 255] {
            configurations += 1;
            for mode in [Mode::Full, Mode::Pruned] {
                audit(
                    &fixture,
                    k,
                    &prefix_table,
                    &delta_table,
                    &decode_table,
                    mode,
                );
            }
        }
    }
    assert_eq!(configurations, 765);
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
fn delta_two_frozen_panels_every_frontier_and_cost() {
    let oracle = Oracle::new();
    let prefix_table = PrefixTable::new();
    let delta_table = DeltaTable::new().unwrap();
    let decode_table = DecodeTable::new();
    let mut configurations = 0;
    for (panel, initial_seed) in [(1, 0x4142503032000001_u64), (2, 0x4142503032000002_u64)] {
        let mut seed = initial_seed;
        for width in WIDTHS {
            let mut row = || (0..width).map(|_| draw(&mut seed)).collect::<Vec<_>>();
            let query = row();
            let rows = (0..12).map(|_| row()).collect();
            let fixture = Fixture::new(&oracle, query, rows, false);
            for k in [1, 3, 12] {
                configurations += 1;
                for mode in [Mode::Full, Mode::Pruned] {
                    let result = audit(
                        &fixture,
                        k,
                        &prefix_table,
                        &delta_table,
                        &decode_table,
                        mode,
                    );
                    let cost = &result.selection.cost;
                    println!(
                        "ABP02_DELTA panel={panel} seed={initial_seed:016x} width={width} n=12 k={k} mode={mode:?} nonzero={} visits={} terminal_zero_edges={} prefix_products={} dense_products={} delta_products={} delta_additions={} root_abs={} root_sum={} root_shifts={} initial_assignments={} zero_query_skips={} zero_delta_skips={} candidate_words={} prefix_updates={} interval_lookups={} query_value_bytes={} prefix_state_bytes={} active_state_bytes={} threshold_peak_bytes={} output_bytes={} output_capacity_bytes={}",
                        fixture.nonzero, result.visits, result.terminal_zero_edges,
                        result.prefix_products, 12 * width, cost.common.bound_products,
                        cost.common.bound_additions, cost.root_abs_values,
                        cost.root_sum_additions, cost.root_shifts, cost.initial_bound_assignments,
                        cost.zero_query_skips, cost.zero_delta_skips, cost.common.candidate_words,
                        cost.common.prefix_updates, cost.common.interval_lookups,
                        cost.common.query_value_bytes, cost.common.prefix_state_bytes,
                        cost.common.active_state_bytes, cost.common.threshold_peak_bytes,
                        cost.output_bytes, cost.retained_output_capacity_bytes
                    );
                }
            }
        }
    }
    assert_eq!(configurations, 54);
}

#[test]
fn delta_ragged_words_admission_and_final_coordinates() {
    let oracle = Oracle::new();
    let prefix_table = PrefixTable::new();
    let delta_table = DeltaTable::new().unwrap();
    let decode_table = DecodeTable::new();
    let alphabet = [0, 1, 0x7f, 0x81, 0xff, 0x40, 0xc0, 0x41, 0xbf];
    for width in WIDTHS {
        let query: Vec<_> = (0..width)
            .map(|index| alphabet[index % alphabet.len()])
            .collect();
        let rows: Vec<Vec<_>> = (0..4)
            .map(|offset| {
                (0..width)
                    .map(|index| alphabet[(index + offset) % alphabet.len()])
                    .collect()
            })
            .collect();
        for packed in [false, true] {
            let fixture = Fixture::new(&oracle, query.clone(), rows.clone(), packed);
            assert_eq!(fixture.query.words, pack_independently(&query));
            for (candidate, raw) in fixture.candidates.iter().zip(&rows) {
                assert_eq!(candidate.words, pack_independently(raw));
            }
            for k in [1, 3, 4] {
                for mode in [Mode::Full, Mode::Pruned] {
                    audit(
                        &fixture,
                        k,
                        &prefix_table,
                        &delta_table,
                        &decode_table,
                        mode,
                    );
                }
            }
        }
        if width != 0 {
            // A sole nonzero coordinate at the last lane of every block detects
            // omissions both at complete words and at the final ragged word.
            for position in (63..width).step_by(64).chain(std::iter::once(width - 1)) {
                let mut query = vec![0; width];
                query[position] = 0x40;
                let rows = [0x40, 0x41, 0x41, 0x40]
                    .into_iter()
                    .map(|code| {
                        let mut row = vec![0; width];
                        row[position] = code;
                        row
                    })
                    .collect();
                let fixture = Fixture::new(&oracle, query, rows, true);
                for mode in [Mode::Full, Mode::Pruned] {
                    audit(
                        &fixture,
                        2,
                        &prefix_table,
                        &delta_table,
                        &decode_table,
                        mode,
                    );
                }
            }
        }
    }
}

#[test]
fn delta_sign_cancellation_zero_and_stable_late_ties() {
    let oracle = Oracle::new();
    let prefix_table = PrefixTable::new();
    let delta_table = DeltaTable::new().unwrap();
    let decode_table = DecodeTable::new();
    let fixture = Fixture::new(
        &oracle,
        vec![0x7f, 0x81],
        vec![
            vec![0x7f, 0x7f],
            vec![0x7f, 0x81],
            vec![0x81, 0x7f],
            vec![0x81, 0x81],
        ],
        false,
    );
    assert_eq!(fixture.scores, vec![0, 1_i128 << 97, -(1_i128 << 97), 0]);
    for k in [1, 3, 4] {
        for mode in [Mode::Full, Mode::Pruned] {
            audit(
                &fixture,
                k,
                &prefix_table,
                &delta_table,
                &decode_table,
                mode,
            );
        }
    }
    for width in [1, 64, 65, 129] {
        for query_code in [0x40, 0xc0] {
            for last_codes in [
                [0x40, 0x41, 0x41, 0x40],
                [0x41, 0x40, 0x41, 0x40],
                [0x40, 0x40, 0x41, 0x41],
            ] {
                let mut query = vec![0; width];
                query[width - 1] = query_code;
                let rows = last_codes
                    .into_iter()
                    .map(|code| {
                        let mut row = vec![0; width];
                        row[width - 1] = code;
                        row
                    })
                    .collect();
                let fixture = Fixture::new(&oracle, query, rows, false);
                for k in [1, 2, 4] {
                    for mode in [Mode::Full, Mode::Pruned] {
                        let result = audit(
                            &fixture,
                            k,
                            &prefix_table,
                            &delta_table,
                            &decode_table,
                            mode,
                        );
                        // The codes differ only at the eighth bit, including
                        // all duplicates that must survive equality thresholds.
                        assert_eq!(result.active_counts, vec![4; 8]);
                    }
                }
            }
        }
    }
    for width in [1, 65, 4096] {
        let fixture = Fixture::new(
            &oracle,
            vec![0; width],
            [0x81, 0x7f, 0, 0xc0]
                .into_iter()
                .map(|code| vec![code; width])
                .collect(),
            true,
        );
        for mode in [Mode::Full, Mode::Pruned] {
            let result = audit(
                &fixture,
                3,
                &prefix_table,
                &delta_table,
                &decode_table,
                mode,
            );
            assert_eq!(result.selection.ranked, vec![(0, 0), (1, 0), (2, 0)]);
            assert_eq!(result.selection.cost.common.bound_products, 0);
            assert_eq!(result.selection.cost.zero_query_skips, 8 * 4 * width);
            assert_eq!(result.selection.cost.zero_delta_skips, 0);
            assert_eq!(result.active_counts, vec![4; 8]);
        }
    }
}

#[test]
fn delta_product_floor_is_sharp_and_zero_queries_are_explicit() {
    let oracle = Oracle::new();
    let prefix_table = PrefixTable::new();
    let delta_table = DeltaTable::new().unwrap();
    let decode_table = DecodeTable::new();
    let count = 12;
    for width in [1, 65, 4096] {
        for sparse in [false, true] {
            let query: Vec<_> = (0..width)
                .map(|index| if sparse && index % 3 == 2 { 0 } else { 0xc0 })
                .collect();
            for k in [1, 3, count] {
                let rows = (0..count)
                    .map(|id| vec![if id < k { 0x81 } else { 0x40 }; width])
                    .collect();
                let fixture = Fixture::new(&oracle, query.clone(), rows, false);
                assert!(fixture.nonzero > 0);
                for mode in [Mode::Full, Mode::Pruned] {
                    let result = audit(
                        &fixture,
                        k,
                        &prefix_table,
                        &delta_table,
                        &decode_table,
                        mode,
                    );
                    let expected_visits = if mode == Mode::Pruned {
                        count + 7 * k
                    } else {
                        8 * count
                    };
                    let expected_products = fixture.nonzero * (expected_visits - k);
                    assert_eq!(result.visits, expected_visits);
                    assert_eq!(result.terminal_zero_edges, fixture.nonzero * k);
                    assert_eq!(
                        result.selection.cost.common.bound_products,
                        expected_products
                    );
                    if mode == Mode::Pruned {
                        assert_eq!(expected_products, fixture.nonzero * (count + 6 * k));
                        assert_eq!(result.active_counts, [vec![count], vec![k; 7]].concat());
                    }
                }
            }
        }
    }
}

#[test]
fn delta_maximum_capacity_and_empty_width() {
    let oracle = Oracle::new();
    let prefix_table = PrefixTable::new();
    let delta_table = DeltaTable::new().unwrap();
    let decode_table = DecodeTable::new();
    let rows = (0..MAX_CANDIDATES)
        .map(|id| vec![if id % 2 == 0 { 0x7f } else { 0x81 }; MAX_WIDTH])
        .collect();
    let fixture = Fixture::new(&oracle, vec![0x7f; MAX_WIDTH], rows, true);
    assert_eq!(fixture.scores[0], 1_i128 << 108);
    assert_eq!(fixture.scores[1], -(1_i128 << 108));
    assert_eq!(fixture.limits[0][0], (-(1_i128 << 108), 1_i128 << 108));
    for mode in [Mode::Full, Mode::Pruned] {
        let result = audit(
            &fixture,
            MAX_CANDIDATES,
            &prefix_table,
            &delta_table,
            &decode_table,
            mode,
        );
        assert_eq!(result.active_counts, vec![MAX_CANDIDATES; 8]);
    }
    audit(
        &fixture,
        3,
        &prefix_table,
        &delta_table,
        &decode_table,
        Mode::Pruned,
    );
    let empty = Fixture::new(&oracle, vec![], vec![vec![]; MAX_CANDIDATES], true);
    for k in [1, 3, MAX_CANDIDATES] {
        for mode in [Mode::Full, Mode::Pruned] {
            let result = audit(&empty, k, &prefix_table, &delta_table, &decode_table, mode);
            assert_eq!(result.selection.cost.common, Cost::default());
            assert_eq!(result.selection.cost.root_shifts, 0);
            assert_eq!(result.visits, 0);
        }
    }
}

#[test]
fn delta_invalid_selection_preserves_admission_errors() {
    let table = DeltaTable::new().unwrap();
    let one = Planes::from_codes(&[0x40]).unwrap();
    let empty = Planes::from_codes(&[]).unwrap();
    for mode in [Mode::Full, Mode::Pruned] {
        let check = |query: &Planes, rows: &[Planes], k, expected| {
            let result = select_delta_traced(
                query,
                rows,
                k,
                &table,
                mode,
                |_| panic!("invalid input reached a frontier"),
                |_| panic!("invalid input reached a rejection frontier"),
            );
            match result {
                Err(actual) => assert_eq!(actual, expected),
                Ok(_) => panic!("invalid input was accepted"),
            }
        };
        check(&one, &[], 1, Error::Shape);
        check(&one, &[], 0, Error::Shape);
        check(
            &one,
            &vec![one.clone(); MAX_CANDIDATES + 1],
            1,
            Error::Shape,
        );
        check(&one, std::slice::from_ref(&empty), 1, Error::Shape);
        check(&empty, std::slice::from_ref(&one), 1, Error::Shape);
        check(&one, std::slice::from_ref(&one), 0, Error::K);
        check(&one, std::slice::from_ref(&one), 2, Error::K);
        check(&one, std::slice::from_ref(&one), usize::MAX, Error::K);
        check(&empty, std::slice::from_ref(&empty), 0, Error::K);
    }
    assert_eq!(
        Planes::from_codes(&vec![0; MAX_WIDTH + 1]).unwrap_err(),
        Error::Shape
    );
    assert_eq!(
        Planes::from_words(MAX_WIDTH + 1, vec![]).unwrap_err(),
        Error::Shape
    );
    assert_eq!(Planes::from_words(1, vec![0; 7]).unwrap_err(), Error::Shape);
    assert_eq!(Planes::from_words(0, vec![0]).unwrap_err(), Error::Shape);
    for width in [1, 63, 64, 65, 127, 128, 129, MAX_WIDTH] {
        for position in [0, width - 1] {
            let mut codes = vec![0x40; width];
            codes[position] = 0x80;
            assert_eq!(Planes::from_codes(&codes).unwrap_err(), Error::NaR);
            assert_eq!(
                Planes::from_words(width, pack_independently(&codes)).unwrap_err(),
                Error::NaR
            );
        }
        if width % 64 != 0 {
            for plane in 0..8 {
                let mut words = pack_independently(&vec![0; width]);
                words[(plane + 1) * width.div_ceil(64) - 1] |= 1_u64 << (width % 64);
                assert_eq!(
                    Planes::from_words(width, words).unwrap_err(),
                    Error::Padding
                );
            }
        }
    }
}

#[path = "abp02_compact_qualification.rs"]
mod compact_qualification;

//! Qualification of the compact table and the two endpoint update variants.
//! The inherited oracle enumerates signed Posit completions independently.
//! Both selectors must reproduce P1/P3 frontiers and the exact dense ranking.

use super::super::compact::{
    apply_adjustment, select_compact_traced, CompactCost, CompactFrontier, CompactSelection,
    CompactTable,
};
use super::*;

struct Tables {
    prefix: PrefixTable,
    delta: DeltaTable,
    dense: DecodeTable,
    compact: CompactTable,
}

impl Tables {
    fn new() -> Self {
        Self {
            prefix: PrefixTable::new(),
            delta: DeltaTable::new().unwrap(),
            dense: DecodeTable::new(),
            compact: CompactTable::new().unwrap(),
        }
    }
}

struct CompactSnapshot {
    depth: usize,
    active: Vec<Candidate>,
    threshold: i128,
    cost: CompactCost,
}

impl From<CompactFrontier<'_>> for CompactSnapshot {
    fn from(frontier: CompactFrontier<'_>) -> Self {
        Self {
            depth: frontier.depth,
            active: frontier.active.to_vec(),
            threshold: frontier.threshold,
            cost: frontier.cost.clone(),
        }
    }
}

fn assert_compact_cost<const MASKED: bool>(actual: &CompactCost, reference: &DeltaCost) {
    let products = reference.common.bound_products;
    let mut expected = reference.clone();
    expected.common.bound_additions = products * if MASKED { 2 } else { 1 };
    // Capacity is observed from each returned vector, not assumed equal to K
    // or to the capacity chosen for the other implementation's allocation.
    expected.retained_output_capacity_bytes = actual.base.retained_output_capacity_bytes;
    assert_eq!(actual.base, expected);
    assert_eq!(actual.mask_shifts, products * usize::from(MASKED));
    assert_eq!(actual.mask_ands, 2 * products * usize::from(MASKED));
    assert_eq!(actual.mask_nots, products * usize::from(MASKED));
}

struct Reference {
    audited: Audited,
    before: Vec<DeltaSnapshot>,
    after: Vec<DeltaSnapshot>,
}

impl Reference {
    fn new(fixture: &Fixture, k: usize, tables: &Tables, mode: Mode) -> Self {
        // The inherited audit proves every P1/P3 bound, threshold, survivor,
        // final score and logical counter against the independent oracle.
        let audited = audit(
            fixture,
            k,
            &tables.prefix,
            &tables.delta,
            &tables.dense,
            mode,
        );
        let mut before = Vec::new();
        let mut after = Vec::new();
        let repeated = select_delta_traced(
            &fixture.query,
            &fixture.candidates,
            k,
            &tables.delta,
            mode,
            |frontier| before.push(DeltaSnapshot::from(frontier)),
            |frontier| after.push(DeltaSnapshot::from(frontier)),
        )
        .unwrap();
        assert_eq!(repeated.ranked, audited.selection.ranked);
        assert_eq!(repeated.cost, audited.selection.cost);
        Self {
            audited,
            before,
            after,
        }
    }
}

fn audit_variant<const MASKED: bool>(
    fixture: &Fixture,
    k: usize,
    table: &CompactTable,
    mode: Mode,
    reference: &Reference,
) -> CompactSelection {
    let mut before = Vec::new();
    let mut after = Vec::new();
    let selection = select_compact_traced::<MASKED>(
        &fixture.query,
        &fixture.candidates,
        k,
        table,
        mode,
        |frontier| before.push(CompactSnapshot::from(frontier)),
        |frontier| after.push(CompactSnapshot::from(frontier)),
    )
    .unwrap();
    assert_eq!(selection.ranked, fixture.ranked[..k]);
    assert_eq!(selection.ranked, reference.audited.selection.ranked);
    assert_compact_cost::<MASKED>(&selection.cost, &reference.audited.selection.cost);
    let output_size = std::mem::size_of::<(usize, i128)>();
    assert_eq!(selection.cost.base.output_bytes, k * output_size);
    assert_eq!(
        selection.cost.base.retained_output_capacity_bytes,
        selection.ranked.capacity() * output_size
    );
    assert!(selection.cost.base.retained_output_capacity_bytes >= selection.cost.base.output_bytes);

    let frontier_count = if fixture.query.width == 0 { 0 } else { 8 };
    assert_eq!(before.len(), frontier_count);
    assert_eq!(after.len(), frontier_count);
    assert_eq!(reference.before.len(), frontier_count);
    assert_eq!(reference.after.len(), frontier_count);
    let mut ids: Vec<_> = (0..fixture.candidates.len()).collect();
    for index in 0..frontier_count {
        let depth = index + 1;
        let expected: Vec<_> = ids
            .iter()
            .map(|&id| {
                let (low, high) = fixture.limits[depth][id];
                Candidate { id, low, high }
            })
            .collect();
        let mut lower: Vec<_> = expected.iter().map(|row| row.low).collect();
        lower.sort();
        let threshold = lower[lower.len() - k];
        assert_eq!(before[index].active, expected);
        let retained: Vec<_> = expected
            .into_iter()
            .filter(|row| mode == Mode::Full || row.high >= threshold)
            .collect();
        assert_eq!(after[index].active, retained);
        assert!(retained.len() >= k);
        for (actual, old) in [
            (&before[index], &reference.before[index]),
            (&after[index], &reference.after[index]),
        ] {
            assert_eq!(actual.depth, depth);
            assert_eq!(actual.threshold, threshold);
            assert_eq!(actual.depth, old.depth);
            assert_eq!(actual.threshold, old.threshold);
            assert_eq!(actual.active, old.active);
            assert_compact_cost::<MASKED>(&actual.cost, &old.cost);
            assert_eq!(actual.cost.base.output_bytes, 0);
            assert_eq!(actual.cost.base.retained_output_capacity_bytes, 0);
        }
        ids = retained.iter().map(|row| row.id).collect();
        assert!(fixture.ranked[..k].iter().all(|&(id, _)| ids.contains(&id)));
    }
    selection
}

struct PairAudit {
    reference: Audited,
    variants: [CompactSelection; 2],
}

fn audit_pair(fixture: &Fixture, k: usize, tables: &Tables, mode: Mode) -> PairAudit {
    let reference = Reference::new(fixture, k, tables, mode);
    let variants = [
        audit_variant::<false>(fixture, k, &tables.compact, mode, &reference),
        audit_variant::<true>(fixture, k, &tables.compact, mode, &reference),
    ];
    PairAudit {
        reference: reference.audited,
        variants,
    }
}

#[test]
fn compact_table_distinguishes_empty_zero_and_all_finite_prefix_edges() {
    let oracle = Oracle::new();
    let table = CompactTable::new().unwrap();
    let reference = DeltaTable::new().unwrap();
    let (mut finite, mut empty, mut zero) = (0, 0, 0);
    for depth in 1..=8 {
        for prefix in 0..(1 << depth) {
            let actual = table.step(depth, prefix as u8).unwrap();
            assert_eq!(actual, reference.step(depth, prefix as u8).unwrap());
            let parent = oracle.prefixes[depth - 1][prefix / 2].unwrap();
            match oracle.prefixes[depth][prefix] {
                Some(child) => {
                    finite += 1;
                    assert!(parent.0 <= child.0 && child.1 <= parent.1);
                    assert!(child.0 == parent.0 || child.1 == parent.1);
                    let delta = (child.0 - parent.0) + (child.1 - parent.1);
                    assert_eq!(actual.map(i128::from), Some(delta));
                    assert!(delta.abs() < 1_i128 << 49);
                    assert_ne!(delta, i128::from(i64::MIN));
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
    assert_eq!((finite, empty, zero), (509, 1, 1));
    assert_eq!(table.step(8, 0x80), Ok(None));
    assert_eq!(table.step(8, 0x81), Ok(Some(0)));
    assert_eq!(table.step(1, 1), Ok(Some(-((1_i64 << 48) + 1))));
    for depth in [0, 9, usize::MAX] {
        assert_eq!(table.step(depth, 0), Err(Error::Prefix));
    }
    for depth in 1..8 {
        for prefix in [1 << depth, 255] {
            assert_eq!(table.step(depth, prefix), Err(Error::Prefix));
        }
    }
    println!(
        "ABP02_COMPACT_TABLE prefixes=511 finite_edges={finite} empty_edges={empty} zero_edges={zero} compact_bytes={} delta_bytes={}",
        std::mem::size_of::<CompactTable>(), std::mem::size_of::<DeltaTable>()
    );
}

fn assert_adjustment<const MASKED: bool>(adjustment: i128) {
    let initial = Candidate {
        id: 17,
        low: -(1_i128 << 108),
        high: 1_i128 << 108,
    };
    let mut actual = initial;
    let mut cost = CompactCost::default();
    apply_adjustment::<MASKED>(&mut actual, adjustment, &mut cost);
    assert_eq!(
        actual,
        Candidate {
            id: initial.id,
            low: initial.low + adjustment.max(0),
            high: initial.high + adjustment.min(0),
        }
    );
    let mut expected = CompactCost::default();
    expected.base.common.bound_additions = if MASKED { 2 } else { 1 };
    expected.mask_shifts = usize::from(MASKED);
    expected.mask_ands = 2 * usize::from(MASKED);
    expected.mask_nots = usize::from(MASKED);
    assert_eq!(cost, expected);
}

#[test]
fn compact_signed_i128_updates_exhaust_every_query_and_finite_edge() {
    let oracle = Oracle::new();
    let mut pairs = 0;
    let mut zero_adjustments = 0;
    let mut crosses_i64 = 0;
    for q in oracle.values.iter().flatten().copied() {
        for depth in 1..=8 {
            for prefix in 0..(1 << depth) {
                let Some(child) = oracle.prefixes[depth][prefix] else {
                    continue;
                };
                let parent = oracle.prefixes[depth - 1][prefix / 2].unwrap();
                let delta = (child.0 - parent.0) + (child.1 - parent.1);
                let adjustment = q * delta;
                assert_adjustment::<false>(adjustment);
                assert_adjustment::<true>(adjustment);
                pairs += 1;
                zero_adjustments += usize::from(adjustment == 0);
                crosses_i64 += usize::from(i64::try_from(adjustment).is_err());
            }
        }
    }
    assert_eq!(pairs, 255 * 509);
    assert_eq!(zero_adjustments, 509 + 254);
    assert!(crosses_i64 > 0);
    // These are actual admitted extreme products. Taking the sign from a
    // truncated i64 would silently treat some of them as zero or positive.
    for adjustment in [
        1_i128 << 96,
        -(1_i128 << 96),
        (1_i128 << 96) + (1_i128 << 48),
        -((1_i128 << 96) + (1_i128 << 48)),
    ] {
        assert_adjustment::<false>(adjustment);
        assert_adjustment::<true>(adjustment);
    }
    println!(
        "ABP02_COMPACT_COMPONENT pairs={pairs} variants=2 zero_adjustments={zero_adjustments} crosses_i64={crosses_i64}"
    );
}

#[test]
fn compact_exhaustive_scalar_rankings_and_frontiers() {
    let oracle = Oracle::new();
    let tables = Tables::new();
    let finite: Vec<_> = (0..=255_u8).filter(|&code| code != 0x80).collect();
    let rows: Vec<_> = finite.iter().map(|&code| vec![code]).collect();
    let mut configurations = 0;
    for query in finite {
        let fixture = Fixture::new(&oracle, vec![query], rows.clone(), false);
        for k in [1, 3, 255] {
            configurations += 1;
            for mode in [Mode::Full, Mode::Pruned] {
                audit_pair(&fixture, k, &tables, mode);
            }
        }
    }
    assert_eq!(configurations, 765);
}

#[test]
fn compact_two_frozen_panels_every_frontier_and_projected_cost() {
    let oracle = Oracle::new();
    let tables = Tables::new();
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
                    let result = audit_pair(&fixture, k, &tables, mode);
                    for (variant, selection) in ["branch", "mask"].into_iter().zip(result.variants)
                    {
                        let cost = &selection.cost;
                        println!(
                            "ABP02_COMPACT panel={panel} seed={initial_seed:016x} width={width} n=12 k={k} mode={mode:?} variant={variant} nonzero={} visits={} terminal_zero_edges={} prefix_products={} dense_products={} delta_products={} compact_products={} compact_additions={} mask_shifts={} mask_ands={} mask_nots={} root_abs={} root_sum={} root_shifts={} initial_assignments={} zero_query_skips={} zero_delta_skips={} candidate_words={} prefix_updates={} interval_lookups={} query_value_bytes={} prefix_state_bytes={} active_state_bytes={} threshold_peak_bytes={} output_bytes={} output_capacity_bytes={}",
                            fixture.nonzero, result.reference.visits, result.reference.terminal_zero_edges,
                            result.reference.prefix_products, 12 * width,
                            result.reference.selection.cost.common.bound_products,
                            cost.base.common.bound_products, cost.base.common.bound_additions,
                            cost.mask_shifts, cost.mask_ands, cost.mask_nots,
                            cost.base.root_abs_values, cost.base.root_sum_additions,
                            cost.base.root_shifts, cost.base.initial_bound_assignments,
                            cost.base.zero_query_skips, cost.base.zero_delta_skips,
                            cost.base.common.candidate_words, cost.base.common.prefix_updates,
                            cost.base.common.interval_lookups, cost.base.common.query_value_bytes,
                            cost.base.common.prefix_state_bytes, cost.base.common.active_state_bytes,
                            cost.base.common.threshold_peak_bytes, cost.base.output_bytes,
                            cost.base.retained_output_capacity_bytes
                        );
                    }
                }
            }
        }
    }
    assert_eq!(configurations, 54);
}

#[test]
fn compact_ragged_words_both_admissions_and_final_coordinates() {
    let oracle = Oracle::new();
    let tables = Tables::new();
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
                    audit_pair(&fixture, k, &tables, mode);
                }
            }
        }
        if width != 0 {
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
                    audit_pair(&fixture, 2, &tables, mode);
                }
            }
        }
    }
}

#[test]
fn compact_sign_cancellation_zeros_and_stable_late_ties() {
    let oracle = Oracle::new();
    let tables = Tables::new();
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
            audit_pair(&fixture, k, &tables, mode);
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
                        let result = audit_pair(&fixture, k, &tables, mode);
                        assert_eq!(result.reference.active_counts, vec![4; 8]);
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
            let result = audit_pair(&fixture, 3, &tables, mode);
            assert_eq!(result.reference.active_counts, vec![4; 8]);
            for selection in result.variants {
                assert_eq!(selection.ranked, vec![(0, 0), (1, 0), (2, 0)]);
                assert_eq!(selection.cost.base.common.bound_products, 0);
                assert_eq!(selection.cost.base.common.bound_additions, 0);
                assert_eq!(selection.cost.base.zero_query_skips, 8 * 4 * width);
                assert_eq!(selection.cost.base.zero_delta_skips, 0);
                assert_eq!(selection.cost.mask_shifts, 0);
                assert_eq!(selection.cost.mask_ands, 0);
                assert_eq!(selection.cost.mask_nots, 0);
            }
        }
    }
}

#[test]
fn compact_product_floor_and_disjoint_skips_are_preserved() {
    let oracle = Oracle::new();
    let tables = Tables::new();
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
                for mode in [Mode::Full, Mode::Pruned] {
                    let result = audit_pair(&fixture, k, &tables, mode);
                    let visits = if mode == Mode::Pruned {
                        count + 7 * k
                    } else {
                        8 * count
                    };
                    let products = fixture.nonzero * (visits - k);
                    assert_eq!(result.reference.visits, visits);
                    for selection in result.variants {
                        assert_eq!(selection.cost.base.common.bound_products, products);
                        assert_eq!(selection.cost.base.zero_delta_skips, fixture.nonzero * k);
                        assert_eq!(
                            selection.cost.base.zero_query_skips,
                            (width - fixture.nonzero) * visits
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn compact_maximum_score_capacity_and_empty_width() {
    let oracle = Oracle::new();
    let tables = Tables::new();
    let rows = (0..MAX_CANDIDATES)
        .map(|id| vec![if id % 2 == 0 { 0x7f } else { 0x81 }; MAX_WIDTH])
        .collect();
    let fixture = Fixture::new(&oracle, vec![0x7f; MAX_WIDTH], rows, true);
    assert_eq!(fixture.scores[0], 1_i128 << 108);
    assert_eq!(fixture.scores[1], -(1_i128 << 108));
    for mode in [Mode::Full, Mode::Pruned] {
        let result = audit_pair(&fixture, MAX_CANDIDATES, &tables, mode);
        assert_eq!(result.reference.active_counts, vec![MAX_CANDIDATES; 8]);
    }
    audit_pair(&fixture, 3, &tables, Mode::Pruned);
    let empty = Fixture::new(&oracle, vec![], vec![vec![]; MAX_CANDIDATES], true);
    for k in [1, 3, MAX_CANDIDATES] {
        for mode in [Mode::Full, Mode::Pruned] {
            let result = audit_pair(&empty, k, &tables, mode);
            assert_eq!(result.reference.visits, 0);
            for selection in result.variants {
                let mut expected = CompactCost::default();
                expected.base.output_bytes = k * std::mem::size_of::<(usize, i128)>();
                expected.base.retained_output_capacity_bytes =
                    selection.ranked.capacity() * std::mem::size_of::<(usize, i128)>();
                assert_eq!(selection.cost, expected);
            }
        }
    }
}

fn reject_variant<const MASKED: bool>(
    query: &Planes,
    rows: &[Planes],
    k: usize,
    table: &CompactTable,
    mode: Mode,
    expected: Error,
) {
    match select_compact_traced::<MASKED>(
        query,
        rows,
        k,
        table,
        mode,
        |_| panic!("invalid compact input reached a frontier"),
        |_| panic!("invalid compact input reached a rejection frontier"),
    ) {
        Err(actual) => assert_eq!(actual, expected),
        Ok(_) => panic!("invalid compact input was accepted"),
    }
}

#[test]
fn compact_invalid_selection_preserves_admission_errors() {
    let table = CompactTable::new().unwrap();
    let one = Planes::from_codes(&[0x40]).unwrap();
    let empty = Planes::from_codes(&[]).unwrap();
    for mode in [Mode::Full, Mode::Pruned] {
        let check = |query: &Planes, rows: &[Planes], k, expected| {
            reject_variant::<false>(query, rows, k, &table, mode, expected);
            reject_variant::<true>(query, rows, k, &table, mode, expected);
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
    // Constructors are shared with P1/P3. Their inherited exhaustive rejection
    // test covers NaR at first/last coordinates, every tail plane and oversized
    // widths before either compact selector can receive a Planes value.
    super::delta_invalid_selection_preserves_admission_errors();
}

#[path = "abp02_shift_qualification.rs"]
mod shift_qualification;

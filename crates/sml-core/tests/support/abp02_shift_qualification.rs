//! Qualification of packed signed-shift deltas against independent signed
//! Posit completions, P1/P3 frontiers, the P4 branch control and dense scores.
//! The digit oracle uses 3*n bit masks and an independent optimal recurrence;
//! it does not repeat the engine's greedy signed-digit construction.

use super::super::super::compact::shift::{
    select_shift_traced, shift_adjustment, ShiftCode, ShiftCost, ShiftFrontier, ShiftSelection,
    ShiftTable,
};
use super::*;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SignedTerm {
    exponent: u32,
    negative: bool,
}

fn oracle_terms(delta: i128) -> Vec<SignedTerm> {
    // The positions where n and 3*n differ, shifted down once, give the
    // non-adjacent signed digits. Their direction supplies the digit sign.
    // This closed bit-mask construction is separate from the engine's loop.
    let magnitude = delta.unsigned_abs();
    assert!(magnitude <= 1_u128 << 49);
    let triple = magnitude * 3;
    let positive = (triple & !magnitude) >> 1;
    let negative = (magnitude & !triple) >> 1;
    assert_eq!(positive & negative, 0);
    let mut remaining = positive | negative;
    let mut terms = Vec::new();
    while remaining != 0 {
        let exponent = remaining.trailing_zeros();
        terms.push(SignedTerm {
            exponent,
            negative: (negative & (1_u128 << exponent) != 0) ^ (delta < 0),
        });
        remaining &= remaining - 1;
    }
    assert!(terms
        .windows(2)
        .all(|pair| pair[0].exponent + 1 < pair[1].exponent));
    let reconstructed: i128 = terms
        .iter()
        .map(|term| {
            let value = 1_i128 << term.exponent;
            if term.negative {
                -value
            } else {
                value
            }
        })
        .sum();
    assert_eq!(reconstructed, delta);
    terms
}

fn minimum_terms(magnitude: u128, memo: &mut BTreeMap<u128, usize>) -> usize {
    if let Some(&known) = memo.get(&magnitude) {
        return known;
    }
    // Cancel opposite digits at a repeated exponent, or combine equal ones.
    // An optimum therefore has at most one signed digit at each exponent.
    // Parity fixes the lowest digit of an even value; explore BOTH choices
    // for an odd value instead of using the production NAF digit decision.
    let result = if magnitude <= 1 {
        magnitude as usize
    } else if magnitude % 2 == 0 {
        minimum_terms(magnitude / 2, memo)
    } else {
        1 + minimum_terms((magnitude - 1) / 2, memo).min(minimum_terms(magnitude.div_ceil(2), memo))
    };
    memo.insert(magnitude, result);
    result
}

fn assert_descriptor(code: ShiftCode, delta: i128) -> Vec<SignedTerm> {
    let terms = oracle_terms(delta);
    assert!(terms.len() <= 4);
    let mut expected = (terms.len() as u32) << 28;
    for (slot, term) in terms.iter().enumerate() {
        assert!(term.exponent <= 48);
        expected |= (term.exponent | (u32::from(term.negative) << 6)) << (7 * slot);
        assert_eq!(code.term(slot), (term.exponent, term.negative));
    }
    assert_eq!(code.encoded(), expected);
    assert_eq!(code.encoded() >> 31, 0);
    assert_eq!(code.term_count(), terms.len());
    let used = (1_u32 << (7 * terms.len())) - 1;
    assert_eq!((code.encoded() & 0x0fff_ffff) & !used, 0);
    terms
}

#[derive(Clone, Copy, Debug, Default)]
struct OracleWork {
    adjustments: usize,
    terms: usize,
    additions: usize,
    subtractions: usize,
}

impl OracleWork {
    fn for_delta(delta: i128) -> Self {
        let terms = oracle_terms(delta);
        Self {
            adjustments: usize::from(delta != 0),
            terms: terms.len(),
            additions: terms.iter().filter(|term| !term.negative).count(),
            subtractions: terms.iter().filter(|term| term.negative).count(),
        }
    }

    fn append(&mut self, edge: Self) {
        self.adjustments += edge.adjustments;
        self.terms += edge.terms;
        self.additions += edge.additions;
        self.subtractions += edge.subtractions;
    }
}

struct ShiftTables {
    reference: Tables,
    shift: ShiftTable,
    work: Vec<Vec<Option<OracleWork>>>,
}

impl ShiftTables {
    fn new(oracle: &Oracle) -> Self {
        let work = (0..=8)
            .map(|depth| {
                (0..(1 << depth))
                    .map(|prefix| {
                        if depth == 0 {
                            return None;
                        }
                        oracle.prefixes[depth][prefix].map(|child| {
                            let parent = oracle.prefixes[depth - 1][prefix / 2].unwrap();
                            OracleWork::for_delta((child.0 - parent.0) + (child.1 - parent.1))
                        })
                    })
                    .collect()
            })
            .collect();
        Self {
            reference: Tables::new(),
            shift: ShiftTable::new().unwrap(),
            work,
        }
    }
}

struct ShiftSnapshot {
    depth: usize,
    active: Vec<Candidate>,
    threshold: i128,
    cost: ShiftCost,
}

impl From<ShiftFrontier<'_>> for ShiftSnapshot {
    fn from(frontier: ShiftFrontier<'_>) -> Self {
        Self {
            depth: frontier.depth,
            active: frontier.active.to_vec(),
            threshold: frontier.threshold,
            cost: frontier.cost.clone(),
        }
    }
}

fn assert_shift_cost(actual: &ShiftCost, reference: &DeltaCost, work: OracleWork) {
    assert_eq!(reference.common.bound_products, work.adjustments);
    let mut expected = reference.clone();
    expected.common.bound_products = 0;
    // Term accumulation is counted separately; each final signed adjustment
    // still changes exactly one interval endpoint, as in the P4 branch arm.
    expected.common.bound_additions = work.adjustments;
    expected.retained_output_capacity_bytes = actual.base.retained_output_capacity_bytes;
    assert_eq!(actual.base, expected);
    assert_eq!(actual.descriptor_terms, work.terms);
    assert_eq!(actual.descriptor_shifts, work.adjustments + work.terms);
    assert_eq!(actual.descriptor_ands, work.adjustments + 2 * work.terms);
    assert_eq!(actual.term_shifts, work.terms);
    assert_eq!(actual.term_additions, work.additions);
    assert_eq!(actual.term_subtractions, work.subtractions);
    assert_eq!(actual.term_additions + actual.term_subtractions, work.terms);
}

struct ShiftAudit {
    reference: Audited,
    selection: ShiftSelection,
    work: OracleWork,
}

fn audit_shift(fixture: &Fixture, k: usize, tables: &ShiftTables, mode: Mode) -> ShiftAudit {
    // The existing audit checks P1, original P3 and dense against independently
    // enumerated signed completions. Also execute the unchanged P4 branch arm.
    let reference = Reference::new(fixture, k, &tables.reference, mode);
    let compact = audit_variant::<false>(fixture, k, &tables.reference.compact, mode, &reference);
    let mut before = Vec::new();
    let mut after = Vec::new();
    let selection = select_shift_traced(
        &fixture.query,
        &fixture.candidates,
        k,
        &tables.shift,
        mode,
        |frontier| before.push(ShiftSnapshot::from(frontier)),
        |frontier| after.push(ShiftSnapshot::from(frontier)),
    )
    .unwrap();
    assert_eq!(selection.ranked, fixture.ranked[..k]);
    assert_eq!(selection.ranked, reference.audited.selection.ranked);
    assert_eq!(selection.ranked, compact.ranked);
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
    let mut work = OracleWork::default();
    for index in 0..frontier_count {
        let depth = index + 1;
        // Count the actual survivor prefixes from the independently generated
        // raw codes and query values, without calling the engine descriptor.
        for &id in &ids {
            for (&q, &code) in fixture.query_values.iter().zip(&fixture.raw_rows[id]) {
                if q != 0 {
                    let prefix = usize::from(code) >> (8 - depth);
                    work.append(tables.work[depth][prefix].unwrap());
                }
            }
        }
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
        let survivors: Vec<_> = expected
            .into_iter()
            .filter(|row| mode == Mode::Full || row.high >= threshold)
            .collect();
        assert_eq!(after[index].active, survivors);
        assert!(survivors.len() >= k);
        for (actual, old) in [
            (&before[index], &reference.before[index]),
            (&after[index], &reference.after[index]),
        ] {
            assert_eq!(actual.depth, depth);
            assert_eq!(actual.threshold, threshold);
            assert_eq!(actual.depth, old.depth);
            assert_eq!(actual.threshold, old.threshold);
            assert_eq!(actual.active, old.active);
            assert_shift_cost(&actual.cost, &old.cost, work);
            assert_eq!(actual.cost.base.output_bytes, 0);
            assert_eq!(actual.cost.base.retained_output_capacity_bytes, 0);
        }
        ids = survivors.iter().map(|row| row.id).collect();
        assert!(fixture.ranked[..k].iter().all(|&(id, _)| ids.contains(&id)));
    }
    assert_shift_cost(&selection.cost, &reference.audited.selection.cost, work);
    ShiftAudit {
        reference: reference.audited,
        selection,
        work,
    }
}

#[test]
fn shift_descriptors_exhaust_finite_edges_and_independent_minimum_weights() {
    let oracle = Oracle::new();
    let table = ShiftTable::new().unwrap();
    let compact = CompactTable::new().unwrap();
    let mut histogram = [0; 5];
    let mut distinct_histogram = [0; 5];
    let mut distinct = BTreeSet::new();
    let mut memo = BTreeMap::new();
    let (mut finite, mut empty, mut zero) = (0, 0, 0);
    let mut max_exponent = 0;
    let mut four_term_edges = Vec::new();
    for depth in 1..=8 {
        for prefix in 0..(1 << depth) {
            let actual = table.step(depth, prefix as u8).unwrap();
            match oracle.prefixes[depth][prefix] {
                Some(child) => {
                    finite += 1;
                    let parent = oracle.prefixes[depth - 1][prefix / 2].unwrap();
                    assert!(parent.0 <= child.0 && child.1 <= parent.1);
                    assert!(child.0 == parent.0 || child.1 == parent.1);
                    let delta = (child.0 - parent.0) + (child.1 - parent.1);
                    assert_eq!(
                        compact.step(depth, prefix as u8).unwrap().map(i128::from),
                        Some(delta)
                    );
                    let actual = actual.unwrap();
                    let terms = assert_descriptor(actual, delta);
                    assert_eq!(
                        ShiftCode::from_delta(i64::try_from(delta).unwrap()).unwrap(),
                        actual
                    );
                    assert_eq!(terms.len(), minimum_terms(delta.unsigned_abs(), &mut memo));
                    histogram[terms.len()] += 1;
                    if distinct.insert(delta) {
                        distinct_histogram[terms.len()] += 1;
                    }
                    for term in &terms {
                        max_exponent = max_exponent.max(term.exponent);
                    }
                    if terms.len() == 4 {
                        four_term_edges.push((depth, prefix, delta));
                    }
                    if delta == 0 {
                        zero += 1;
                        assert_eq!((depth, prefix), (8, 0x81));
                        assert_eq!(actual.encoded(), 0);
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
    assert_eq!(histogram, [1, 401, 87, 15, 5]);
    assert_eq!(distinct.len(), 166);
    assert_eq!(distinct_histogram, [1, 67, 78, 15, 5]);
    assert_eq!(max_exponent, 48);
    assert_eq!(memo.len(), 939);
    assert_eq!(
        four_term_edges,
        vec![
            (3, 0x04, -316_669_952),
            (4, 0x00, -868_352),
            (4, 0x02, -11_796_480),
            (4, 0x04, -188_743_680),
            (4, 0x08, -6_106_906_624),
        ]
    );
    for depth in [0, 9, usize::MAX] {
        assert_eq!(table.step(depth, 0), Err(Error::Prefix));
    }
    for depth in 1..8 {
        for prefix in [1 << depth, 255] {
            assert_eq!(table.step(depth, prefix), Err(Error::Prefix));
        }
    }
    // Exponent and term-count bounds matter even for constructor calls which
    // are not actual prefix edges. None may silently truncate its descriptor.
    for delta in [
        i64::MIN,
        i64::MAX,
        1_i64 << 49,
        -(1_i64 << 49),
        (1_i64 << 49) + 1,
        -((1_i64 << 49) + 1),
        341,
        -341,
    ] {
        assert_eq!(ShiftCode::from_delta(delta), Err(Error::Prefix));
    }
    for delta in [
        0,
        1,
        -1,
        1_i64 << 48,
        -(1_i64 << 48),
        (1_i64 << 48) + 1,
        -((1_i64 << 48) + 1),
    ] {
        assert_descriptor(ShiftCode::from_delta(delta).unwrap(), i128::from(delta));
    }
    assert_eq!(std::mem::size_of::<ShiftCode>(), 4);
    println!(
        "ABP02_SHIFT_TABLE prefixes=511 finite_edges={finite} empty_edges={empty} zero_edges={zero} max_terms=4 max_exponent={max_exponent} minimum_states={} term_histogram=1,401,87,15,5 distinct_deltas=166 descriptor_bytes={} shift_table_bytes={} compact_table_bytes={}",
        memo.len(), std::mem::size_of::<ShiftCode>(), std::mem::size_of::<ShiftTable>(), std::mem::size_of::<CompactTable>()
    );
}

#[test]
fn shift_helper_exhausts_signed_query_edge_products_and_intermediates() {
    let oracle = Oracle::new();
    let table = ShiftTable::new().unwrap();
    let mut pairs = 0;
    let mut zero_adjustments = 0;
    let mut crosses_i64 = 0;
    let mut max_shift_abs = 0_i128;
    let mut max_partial_abs = 0_i128;
    let mut max_product_abs = 0_i128;
    for q in oracle.values.iter().flatten().copied() {
        for depth in 1..=8 {
            for prefix in 0..(1 << depth) {
                let Some(child) = oracle.prefixes[depth][prefix] else {
                    continue;
                };
                let parent = oracle.prefixes[depth - 1][prefix / 2].unwrap();
                let delta = (child.0 - parent.0) + (child.1 - parent.1);
                let terms = oracle_terms(delta);
                let mut expected_partial = 0_i128;
                for term in &terms {
                    // checked_shl checks only the shift count. This independent
                    // checked multiplication also excludes discarded high bits.
                    let shifted = q.checked_mul(1_i128 << term.exponent).unwrap();
                    assert_eq!(q.checked_shl(term.exponent), Some(shifted));
                    max_shift_abs = max_shift_abs.max(shifted.abs());
                    expected_partial = if term.negative {
                        expected_partial.checked_sub(shifted).unwrap()
                    } else {
                        expected_partial.checked_add(shifted).unwrap()
                    };
                    max_partial_abs = max_partial_abs.max(expected_partial.abs());
                }
                let expected = q.checked_mul(delta).unwrap();
                assert_eq!(expected_partial, expected);
                let mut cost = ShiftCost::default();
                let actual = shift_adjustment(
                    i64::try_from(q).unwrap(),
                    table.step(depth, prefix as u8).unwrap().unwrap(),
                    &mut cost,
                );
                assert_eq!(actual, expected, "q={q} depth={depth} prefix={prefix}");
                let expected_cost = ShiftCost {
                    descriptor_terms: terms.len(),
                    descriptor_shifts: 1 + terms.len(),
                    descriptor_ands: 1 + 2 * terms.len(),
                    term_shifts: terms.len(),
                    term_additions: terms.iter().filter(|term| !term.negative).count(),
                    term_subtractions: terms.iter().filter(|term| term.negative).count(),
                    ..ShiftCost::default()
                };
                assert_eq!(cost, expected_cost);
                pairs += 1;
                zero_adjustments += usize::from(expected == 0);
                crosses_i64 += usize::from(i64::try_from(expected).is_err());
                max_product_abs = max_product_abs.max(expected.abs());
            }
        }
    }
    assert_eq!(pairs, 255 * 509);
    assert_eq!(zero_adjustments, 509 + 254);
    assert_eq!(crosses_i64, 10_864);
    assert_eq!(max_shift_abs, 1_i128 << 96);
    assert_eq!(max_partial_abs, (1_i128 << 96) + (1_i128 << 48));
    assert_eq!(max_product_abs, (1_i128 << 96) + (1_i128 << 48));
    println!(
        "ABP02_SHIFT_COMPONENT pairs={pairs} zero_adjustments={zero_adjustments} crosses_i64={crosses_i64} max_shift_abs={max_shift_abs} max_partial_abs={max_partial_abs} max_product_abs={max_product_abs}"
    );
}

#[test]
fn shift_exhaustive_scalar_rankings_and_frontiers() {
    let oracle = Oracle::new();
    let tables = ShiftTables::new(&oracle);
    let finite: Vec<_> = (0..=255_u8).filter(|&code| code != 0x80).collect();
    let rows: Vec<_> = finite.iter().map(|&code| vec![code]).collect();
    let mut configurations = 0;
    for query in finite {
        let fixture = Fixture::new(&oracle, vec![query], rows.clone(), false);
        for k in [1, 3, 255] {
            configurations += 1;
            for mode in [Mode::Full, Mode::Pruned] {
                audit_shift(&fixture, k, &tables, mode);
            }
        }
    }
    assert_eq!(configurations, 765);
}

#[test]
fn shift_two_frozen_panels_every_frontier_and_projected_cost() {
    let oracle = Oracle::new();
    let tables = ShiftTables::new(&oracle);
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
                    let result = audit_shift(&fixture, k, &tables, mode);
                    let cost = &result.selection.cost;
                    println!(
                        "ABP02_SHIFT panel={panel} seed={initial_seed:016x} width={width} n=12 k={k} mode={mode:?} nonzero={} visits={} terminal_zero_edges={} prefix_products={} dense_products={} compact_products={} shift_products={} endpoint_additions={} descriptor_terms={} descriptor_shifts={} descriptor_ands={} term_shifts={} term_additions={} term_subtractions={} root_abs={} root_sum={} root_shifts={} initial_assignments={} zero_query_skips={} zero_delta_skips={} candidate_words={} prefix_updates={} interval_lookups={} query_value_bytes={} prefix_state_bytes={} active_state_bytes={} threshold_peak_bytes={} output_bytes={} output_capacity_bytes={}",
                        fixture.nonzero, result.reference.visits, result.reference.terminal_zero_edges,
                        result.reference.prefix_products, 12 * width,
                        result.reference.selection.cost.common.bound_products,
                        cost.base.common.bound_products, cost.base.common.bound_additions,
                        cost.descriptor_terms, cost.descriptor_shifts, cost.descriptor_ands,
                        cost.term_shifts, cost.term_additions, cost.term_subtractions,
                        cost.base.root_abs_values, cost.base.root_sum_additions,
                        cost.base.root_shifts, cost.base.initial_bound_assignments,
                        cost.base.zero_query_skips, cost.base.zero_delta_skips,
                        cost.base.common.candidate_words, cost.base.common.prefix_updates,
                        cost.base.common.interval_lookups, cost.base.common.query_value_bytes,
                        cost.base.common.prefix_state_bytes, cost.base.common.active_state_bytes,
                        cost.base.common.threshold_peak_bytes, cost.base.output_bytes,
                        cost.base.retained_output_capacity_bytes
                    );
                    assert_eq!(result.work.adjustments, cost.base.common.bound_additions);
                }
            }
        }
    }
    assert_eq!(configurations, 54);
}

#[test]
fn shift_ragged_words_both_admissions_and_final_coordinates() {
    let oracle = Oracle::new();
    let tables = ShiftTables::new(&oracle);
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
                    audit_shift(&fixture, k, &tables, mode);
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
                    audit_shift(&fixture, 2, &tables, mode);
                }
            }
        }
    }
}

#[test]
fn shift_sign_cancellation_zeros_and_stable_late_ties() {
    let oracle = Oracle::new();
    let tables = ShiftTables::new(&oracle);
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
            audit_shift(&fixture, k, &tables, mode);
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
                        let result = audit_shift(&fixture, k, &tables, mode);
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
            let result = audit_shift(&fixture, 3, &tables, mode);
            assert_eq!(result.reference.active_counts, vec![4; 8]);
            let selection = result.selection;
            assert_eq!(selection.ranked, vec![(0, 0), (1, 0), (2, 0)]);
            assert_eq!(selection.cost.base.common.bound_products, 0);
            assert_eq!(selection.cost.base.common.bound_additions, 0);
            assert_eq!(selection.cost.base.zero_query_skips, 8 * 4 * width);
            assert_eq!(selection.cost.base.zero_delta_skips, 0);
            assert_eq!(selection.cost.descriptor_terms, 0);
            assert_eq!(selection.cost.descriptor_shifts, 0);
            assert_eq!(selection.cost.descriptor_ands, 0);
            assert_eq!(selection.cost.term_shifts, 0);
            assert_eq!(selection.cost.term_additions, 0);
            assert_eq!(selection.cost.term_subtractions, 0);
        }
    }
}

#[test]
fn shift_term_work_and_disjoint_skips_follow_the_same_survivor_prefixes() {
    let oracle = Oracle::new();
    let tables = ShiftTables::new(&oracle);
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
                    let result = audit_shift(&fixture, k, &tables, mode);
                    let visits = if mode == Mode::Pruned {
                        count + 7 * k
                    } else {
                        8 * count
                    };
                    let adjustments = fixture.nonzero * (visits - k);
                    let cost = &result.selection.cost;
                    assert_eq!(result.reference.visits, visits);
                    assert_eq!(cost.base.common.bound_products, 0);
                    assert_eq!(cost.base.common.bound_additions, adjustments);
                    assert_eq!(cost.base.zero_delta_skips, fixture.nonzero * k);
                    assert_eq!(
                        cost.base.zero_query_skips,
                        (width - fixture.nonzero) * visits
                    );
                    assert_eq!(
                        adjustments + cost.base.zero_delta_skips + cost.base.zero_query_skips,
                        width * visits
                    );
                    assert!(cost.descriptor_terms >= adjustments);
                    assert!(cost.descriptor_terms <= 4 * adjustments);
                }
            }
        }
    }
}

#[test]
fn shift_maximum_score_capacity_and_empty_width() {
    let oracle = Oracle::new();
    let tables = ShiftTables::new(&oracle);
    let rows = (0..MAX_CANDIDATES)
        .map(|id| vec![if id % 2 == 0 { 0x7f } else { 0x81 }; MAX_WIDTH])
        .collect();
    let fixture = Fixture::new(&oracle, vec![0x7f; MAX_WIDTH], rows, true);
    assert_eq!(fixture.scores[0], 1_i128 << 108);
    assert_eq!(fixture.scores[1], -(1_i128 << 108));
    for mode in [Mode::Full, Mode::Pruned] {
        let result = audit_shift(&fixture, MAX_CANDIDATES, &tables, mode);
        assert_eq!(result.reference.active_counts, vec![MAX_CANDIDATES; 8]);
    }
    audit_shift(&fixture, 3, &tables, Mode::Pruned);
    let empty = Fixture::new(&oracle, vec![], vec![vec![]; MAX_CANDIDATES], true);
    for k in [1, 3, MAX_CANDIDATES] {
        for mode in [Mode::Full, Mode::Pruned] {
            let result = audit_shift(&empty, k, &tables, mode);
            assert_eq!(result.reference.visits, 0);
            let mut expected = ShiftCost::default();
            expected.base.output_bytes = k * std::mem::size_of::<(usize, i128)>();
            expected.base.retained_output_capacity_bytes =
                result.selection.ranked.capacity() * std::mem::size_of::<(usize, i128)>();
            assert_eq!(result.selection.cost, expected);
        }
    }
}

#[test]
fn shift_invalid_selection_preserves_admission_errors() {
    let table = ShiftTable::new().unwrap();
    let one = Planes::from_codes(&[0x40]).unwrap();
    let empty = Planes::from_codes(&[]).unwrap();
    for mode in [Mode::Full, Mode::Pruned] {
        let check = |query: &Planes, rows: &[Planes], k, expected| match select_shift_traced(
            query,
            rows,
            k,
            &table,
            mode,
            |_| panic!("invalid shift input reached a frontier"),
            |_| panic!("invalid shift input reached a rejection frontier"),
        ) {
            Err(actual) => assert_eq!(actual, expected),
            Ok(_) => panic!("invalid shift input was accepted"),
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
    // NaR, padding and over-capacity inputs must be rejected during Planes
    // construction, before this selector can receive them. Reuse that full
    // independent admission test, including first/last coordinates and tails.
    super::super::delta_invalid_selection_preserves_admission_errors();
}

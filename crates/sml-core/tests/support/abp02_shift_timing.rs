//! Fixed, opt-in P5 three-arm diagnostic on the complete retained P2 corpus.
//! Ordinary tests cover execution, verification and schedule without a clock.
//! Protocol: docs/research/ABP02_SHIFT_PROTOCOL.md.

use super::super::super::super::delta::compact::shift::{
    select_shift_traced, ShiftCost, ShiftSelection, ShiftTable,
};
use super::*;

const WARMUP_TRIPLES5: usize = 2;
const MEASURED_TRIPLES5: usize = 12;
const PHASES5: [(&str, usize); 2] = [("warmup", WARMUP_TRIPLES5), ("measured", MEASURED_TRIPLES5)];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Arm5 {
    CompactBranch,
    ShiftBranch,
    Dense,
}

impl Arm5 {
    const ALL: [Self; 3] = [Self::CompactBranch, Self::ShiftBranch, Self::Dense];

    fn name(self) -> &'static str {
        match self {
            Self::CompactBranch => "compact_branch",
            Self::ShiftBranch => "shift_branch",
            Self::Dense => "dense",
        }
    }

    fn index(self) -> usize {
        match self {
            Self::CompactBranch => 0,
            Self::ShiftBranch => 1,
            Self::Dense => 2,
        }
    }
}

// Every permutation occurs twice during the measured phase. Position, pair
// precedence and directed adjacency are balanced within triples; transitions
// across consecutive triples are not controlled by this schedule.
const ORDERS5: [([Arm5; 3], &str); 6] = [
    ([Arm5::CompactBranch, Arm5::ShiftBranch, Arm5::Dense], "ABC"),
    ([Arm5::CompactBranch, Arm5::Dense, Arm5::ShiftBranch], "ACB"),
    ([Arm5::ShiftBranch, Arm5::CompactBranch, Arm5::Dense], "BAC"),
    ([Arm5::ShiftBranch, Arm5::Dense, Arm5::CompactBranch], "BCA"),
    ([Arm5::Dense, Arm5::CompactBranch, Arm5::ShiftBranch], "CAB"),
    ([Arm5::Dense, Arm5::ShiftBranch, Arm5::CompactBranch], "CBA"),
];

fn triple_order5(
    process: usize,
    cell: usize,
    scenario: usize,
    sample: usize,
) -> ([Arm5; 3], &'static str) {
    ORDERS5[(process + cell + scenario + sample) % ORDERS5.len()]
}

// All arms write directly into the same enum-sized preallocated container.
// No conversion goes through P2/P3/P4's historical output containers.
// Full selections, including every logical counter, outlive the measured call.
enum Captured5 {
    CompactBranch(CompactSelection),
    ShiftBranch(ShiftSelection),
    Dense(DenseSelection),
}

impl Captured5 {
    fn arm(&self) -> Arm5 {
        match self {
            Self::CompactBranch(_) => Arm5::CompactBranch,
            Self::ShiftBranch(_) => Arm5::ShiftBranch,
            Self::Dense(_) => Arm5::Dense,
        }
    }

    fn ranked(&self) -> &[(usize, i128)] {
        match self {
            Self::CompactBranch(selection) => &selection.ranked,
            Self::ShiftBranch(selection) => &selection.ranked,
            Self::Dense(selection) => &selection.ranked,
        }
    }
}

fn compact5(query: &Planes, bank: &[Planes], k: usize, table: &CompactTable) -> Captured5 {
    let selection = select_compact_traced::<false>(
        black_box(query),
        black_box(bank),
        black_box(k),
        black_box(table),
        Mode::Pruned,
        |_| {},
        |_| {},
    )
    .expect("finite, shape-validated fixture");
    Captured5::CompactBranch(black_box(selection))
}

fn shift5(query: &Planes, bank: &[Planes], k: usize, table: &ShiftTable) -> Captured5 {
    let selection = select_shift_traced(
        black_box(query),
        black_box(bank),
        black_box(k),
        black_box(table),
        Mode::Pruned,
        |_| {},
        |_| {},
    )
    .expect("finite, shape-validated fixture");
    Captured5::ShiftBranch(black_box(selection))
}

fn dense5(query: &Planes, bank: &[Planes], k: usize, table: &DecodeTable) -> Captured5 {
    let selection = select_dense(
        black_box(query),
        black_box(bank),
        black_box(k),
        black_box(table),
    )
    .expect("finite, shape-validated fixture");
    Captured5::Dense(black_box(selection))
}

struct Prepared5<'a> {
    source: &'a Fixture,
    query: Planes,
    bank: Vec<Planes>,
    compact_table: CompactTable,
    shift_table: ShiftTable,
    decode_table: DecodeTable,
}

impl<'a> Prepared5<'a> {
    fn new(source: &'a Fixture) -> Self {
        Self {
            source,
            query: Planes::from_codes(&source.queries[0]).expect("finite fixture query"),
            bank: pack_bank(&source.bank),
            compact_table: CompactTable::new().expect("finite compact differential prefix table"),
            shift_table: ShiftTable::new().expect("finite signed-shift prefix table"),
            decode_table: DecodeTable::new(),
        }
    }

    // Lifecycle arms construct only their own table, pack one bank, and then
    // pack/select/drop each query. Constructors and input destruction are in
    // this boundary. Selectors' result-vector allocations remain inside it.
    // Only the common output container is preallocated outside; its complete
    // selections are verified and destroyed by callers after the timer.
    #[inline(never)]
    fn execute(&self, arm: Arm5, scenario: Scenario, k: usize, outputs: &mut Vec<Captured5>) {
        if scenario == Scenario::PreparedR1 {
            outputs.push(match arm {
                Arm5::CompactBranch => compact5(&self.query, &self.bank, k, &self.compact_table),
                Arm5::ShiftBranch => shift5(&self.query, &self.bank, k, &self.shift_table),
                Arm5::Dense => dense5(&self.query, &self.bank, k, &self.decode_table),
            });
            return;
        }
        match arm {
            Arm5::CompactBranch => {
                let table = CompactTable::new().expect("finite compact differential prefix table");
                let bank = pack_bank(black_box(&self.source.bank));
                for raw_query in &self.source.queries[..scenario.reuse()] {
                    let query = Planes::from_codes(black_box(raw_query)).expect("finite query");
                    outputs.push(compact5(&query, &bank, k, &table));
                    drop(query);
                }
                drop(bank);
            }
            Arm5::ShiftBranch => {
                let table = ShiftTable::new().expect("finite signed-shift prefix table");
                let bank = pack_bank(black_box(&self.source.bank));
                for raw_query in &self.source.queries[..scenario.reuse()] {
                    let query = Planes::from_codes(black_box(raw_query)).expect("finite query");
                    outputs.push(shift5(&query, &bank, k, &table));
                    drop(query);
                }
                drop(bank);
            }
            Arm5::Dense => {
                let table = DecodeTable::new();
                let bank = pack_bank(black_box(&self.source.bank));
                for raw_query in &self.source.queries[..scenario.reuse()] {
                    let query = Planes::from_codes(black_box(raw_query)).expect("finite query");
                    outputs.push(dense5(&query, &bank, k, &table));
                    drop(query);
                }
                drop(bank);
            }
        }
    }
}

fn verify_outputs5(
    outputs: &[Captured5],
    expected: &[Vec<(usize, i128)>],
    arm: Arm5,
    k: usize,
    reuse: usize,
) -> Result<u64, &'static str> {
    if outputs.len() != reuse {
        return Err("wrong number of complete query outputs");
    }
    let mut digest = FNV_OFFSET;
    fold_bytes(&mut digest, &(reuse as u64).to_le_bytes());
    fold_bytes(&mut digest, &(k as u64).to_le_bytes());
    for (index, output) in outputs.iter().enumerate() {
        let wanted = expected
            .get(index)
            .and_then(|ranked| ranked.get(..k))
            .ok_or("missing independent query oracle")?;
        if output.arm() != arm || output.ranked() != wanted {
            return Err("complete ranked output differs from signed-field oracle");
        }
        // Full ids and i128 scores were compared above. This digest is only a
        // noncryptographic trace, with P2's exact fold and serialization.
        fold_bytes(&mut digest, &(index as u64).to_le_bytes());
        for &(id, score) in output.ranked() {
            fold_bytes(&mut digest, &(id as u64).to_le_bytes());
            fold_bytes(&mut digest, &score.to_le_bytes());
        }
    }
    Ok(digest)
}

struct Observation5<'a> {
    process: usize,
    cell: usize,
    fixture: &'a Fixture,
    k: usize,
    scenario: Scenario,
    phase: &'static str,
    sample: usize,
    order: &'static str,
    position: usize,
    arm: Arm5,
    elapsed_ns: u128,
    digest: u64,
}

impl std::fmt::Display for Observation5<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "ABP02_P5_TIME process={} cell={} panel={} seed=0x{:016x} width={} n={} k={} \
             scenario={} reuse={} phase={} sample={} order={} position={} arm={} \
             elapsed_ns={} verified_calls={} digest_fnv64={:016x}",
            self.process,
            self.cell,
            self.fixture.panel,
            self.fixture.seed,
            self.fixture.width,
            self.fixture.bank.len(),
            self.k,
            self.scenario.name(),
            self.scenario.reuse(),
            self.phase,
            self.sample,
            self.order,
            self.position,
            self.arm.name(),
            self.elapsed_ns,
            self.scenario.reuse(),
            self.digest,
        )
    }
}

const COST_FIELDS5: [&str; 29] = [
    "query_words",
    "query_decodes",
    "query_lookups",
    "candidate_words",
    "candidate_lookups",
    "prefix_visits",
    "prefix_updates",
    "interval_lookups",
    "products",
    "endpoint_additions",
    "score_additions",
    "root_abs_values",
    "root_sum_additions",
    "root_shifts",
    "initial_bound_assignments",
    "zero_query_skips",
    "zero_delta_skips",
    "descriptor_terms",
    "descriptor_shifts",
    "descriptor_ands",
    "term_shifts",
    "term_additions",
    "term_subtractions",
    "frontier_checks",
    "threshold_values",
    "threshold_comparisons",
    "rejection_comparisons",
    "ranking_comparisons",
    "ranking_tie_comparisons",
];

const PAYLOAD_FIELDS5: [&str; 7] = [
    "max_query_value_bytes",
    "max_prefix_state_bytes",
    "max_active_state_bytes",
    "max_threshold_peak_bytes",
    "max_output_bytes",
    "max_retained_output_capacity_bytes",
    "max_dense_score_state_bytes",
];

#[derive(Clone, Copy, Debug, Default)]
struct CostRecord5 {
    // Sum of the actual selected query outputs in one R1/R16 invocation.
    logical: [usize; COST_FIELDS5.len()],
    // Maximum for any one query, never a sum or an asserted process peak.
    payload: [usize; PAYLOAD_FIELDS5.len()],
}

fn costs5(outputs: &[Captured5], width: usize) -> CostRecord5 {
    assert!(width > 0, "timing cells have positive widths");
    let stride = width.div_ceil(64);
    let mut total = CostRecord5::default();
    for output in outputs {
        let mut logical = [0; COST_FIELDS5.len()];
        let payload;
        match output {
            Captured5::CompactBranch(_) | Captured5::ShiftBranch(_) => {
                // Filled below without converting either selection type.
                let base = match output {
                    Captured5::CompactBranch(selection) => &selection.cost.base,
                    Captured5::ShiftBranch(selection) => &selection.cost.base,
                    Captured5::Dense(_) => unreachable!(),
                };
                let common = &base.common;
                assert_eq!(common.candidate_words % stride, 0);
                logical = [
                    common.query_words,
                    common.query_decodes,
                    0,
                    common.candidate_words,
                    0,
                    common.candidate_words / stride,
                    common.prefix_updates,
                    common.interval_lookups,
                    common.bound_products,
                    common.bound_additions,
                    0,
                    base.root_abs_values,
                    base.root_sum_additions,
                    base.root_shifts,
                    base.initial_bound_assignments,
                    base.zero_query_skips,
                    base.zero_delta_skips,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    common.frontier_checks,
                    common.threshold_values,
                    common.threshold_comparisons,
                    common.rejection_comparisons,
                    common.ranking_comparisons,
                    common.ranking_tie_comparisons,
                ];
                if let Captured5::ShiftBranch(selection) = output {
                    let cost = &selection.cost;
                    logical[17..23].copy_from_slice(&[
                        cost.descriptor_terms,
                        cost.descriptor_shifts,
                        cost.descriptor_ands,
                        cost.term_shifts,
                        cost.term_additions,
                        cost.term_subtractions,
                    ]);
                }
                payload = [
                    common.query_value_bytes,
                    common.prefix_state_bytes,
                    common.active_state_bytes,
                    common.threshold_peak_bytes,
                    base.output_bytes,
                    base.retained_output_capacity_bytes,
                    0,
                ];
            }
            Captured5::Dense(selection) => {
                let cost = &selection.cost;
                logical[0] = cost.query_words;
                logical[2] = cost.query_lookups;
                logical[3] = cost.candidate_words;
                logical[4] = cost.candidate_lookups;
                logical[8] = cost.products;
                logical[10] = cost.additions;
                logical[27] = cost.ranking_comparisons;
                logical[28] = cost.ranking_tie_comparisons;
                payload = [
                    cost.query_value_bytes,
                    0,
                    0,
                    0,
                    cost.output_bytes,
                    cost.retained_score_capacity_bytes,
                    cost.score_state_bytes,
                ];
            }
        }
        for (sum, value) in total.logical.iter_mut().zip(logical) {
            *sum += value;
        }
        for (maximum, value) in total.payload.iter_mut().zip(payload) {
            *maximum = (*maximum).max(value);
        }
    }
    total
}

struct CostObservation5<'a> {
    process: usize,
    cell: usize,
    fixture: &'a Fixture,
    k: usize,
    scenario: Scenario,
    arm: Arm5,
    cost: &'a CostRecord5,
}

impl std::fmt::Display for CostObservation5<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "ABP02_P5_COST process={} cell={} panel={} seed=0x{:016x} width={} n={} k={} \
             scenario={} reuse={} arm={} logical_reference=warmup0 \
             repeats_verified={} payload_max_scope=all_observations_per_query",
            self.process,
            self.cell,
            self.fixture.panel,
            self.fixture.seed,
            self.fixture.width,
            self.fixture.bank.len(),
            self.k,
            self.scenario.name(),
            self.scenario.reuse(),
            self.arm.name(),
            WARMUP_TRIPLES5 + MEASURED_TRIPLES5,
        )?;
        for (name, value) in COST_FIELDS5.iter().zip(self.cost.logical) {
            write!(f, " {name}={value}")?;
        }
        for (name, value) in PAYLOAD_FIELDS5.iter().zip(self.cost.payload) {
            write!(f, " {name}={value}")?;
        }
        Ok(())
    }
}

fn process_index_p5(value: Option<&str>) -> Result<usize, &'static str> {
    match value {
        Some("0") => Ok(0),
        Some("1") => Ok(1),
        Some("2") => Ok(2),
        _ => Err("explicit ABP02_P5_PROCESS_INDEX=0, 1 or 2 is required for capture"),
    }
}

#[test]
#[ignore = "explicit fixed-protocol opt-level=3 local diagnostic; never ordinary CI timing"]
fn capture() {
    let requested = std::env::var("ABP02_P5_PROCESS_INDEX").ok();
    let process = process_index_p5(requested.as_deref()).expect("capture is opt-in");
    println!(
        "ABP02_P5_META protocol=ABP02-P5-v1 process={} cells=18 scenarios=3 \
         warmup_triples={} measured_triples={} \
         compact_table_bytes={} shift_table_bytes={} dense_table_bytes={} \
         compact_cost_bytes={} shift_cost_bytes={} dense_cost_bytes={} \
         output_slot_bytes={} output_container=preallocated_outside_clock counters=retained \
         shift_general_products=0 max_terms_per_adjustment=4 max_shift_exponent=48 \
         digest=fnv64_noncryptographic arch={} os={}",
        process,
        WARMUP_TRIPLES5,
        MEASURED_TRIPLES5,
        std::mem::size_of::<CompactTable>(),
        std::mem::size_of::<ShiftTable>(),
        std::mem::size_of::<DecodeTable>(),
        std::mem::size_of::<CompactCost>(),
        std::mem::size_of::<ShiftCost>(),
        std::mem::size_of::<DenseCost>(),
        std::mem::size_of::<Captured5>(),
        std::env::consts::ARCH,
        std::env::consts::OS,
    );
    let fixtures = fixtures();
    assert_eq!(fixtures.len(), 6);
    let mut cell = 0;
    let mut measured = 0;
    let mut warmup = 0;
    let mut verified_calls = 0;
    for fixture in &fixtures {
        let prepared = Prepared5::new(fixture);
        for k in K_VALUES {
            for (scenario_index, scenario) in Scenario::ALL.into_iter().enumerate() {
                let mut cost_records = [CostRecord5::default(); 3];
                for (phase, triples) in PHASES5 {
                    // This local sample counter deliberately restarts after
                    // warmup; its first two orders match the measured phase.
                    for sample in 0..triples {
                        let (arms, order) = triple_order5(process, cell, scenario_index, sample);
                        for (position, arm) in arms.into_iter().enumerate() {
                            let mut outputs = Vec::with_capacity(scenario.reuse());
                            let start = Instant::now();
                            prepared.execute(arm, scenario, k, &mut outputs);
                            let end = Instant::now();
                            let elapsed = end
                                .checked_duration_since(start)
                                .expect("clock moved backwards; capture invalid");
                            assert!(!elapsed.is_zero(), "zero duration; capture invalid");
                            let elapsed_ns = elapsed.as_nanos();
                            let digest = verify_outputs5(
                                &outputs,
                                &fixture.expected,
                                arm,
                                k,
                                scenario.reuse(),
                            )
                            .unwrap_or_else(|reason| {
                                panic!(
                                    "ABP02_P5_FAILURE process={process} cell={cell} \
                                     scenario={} phase={phase} sample={sample} arm={} \
                                     elapsed_ns={elapsed_ns}: {reason}",
                                    scenario.name(),
                                    arm.name(),
                                )
                            });
                            let actual_cost = costs5(&outputs, fixture.width);
                            let stored_cost = &mut cost_records[arm.index()];
                            if phase == "warmup" && sample == 0 {
                                stored_cost.logical = actual_cost.logical;
                            } else {
                                assert_eq!(
                                    stored_cost.logical, actual_cost.logical,
                                    "logical work changed between identical repeated inputs"
                                );
                            }
                            for (maximum, value) in
                                stored_cost.payload.iter_mut().zip(actual_cost.payload)
                            {
                                *maximum = (*maximum).max(value);
                            }
                            println!(
                                "{}",
                                Observation5 {
                                    process,
                                    cell,
                                    fixture,
                                    k,
                                    scenario,
                                    phase,
                                    sample,
                                    order,
                                    position,
                                    arm,
                                    elapsed_ns,
                                    digest,
                                }
                            );
                            if phase == "measured" {
                                measured += 1;
                            } else {
                                warmup += 1;
                            }
                            verified_calls += outputs.len();
                            drop(outputs);
                        }
                    }
                }
                for arm in Arm5::ALL {
                    println!(
                        "{}",
                        CostObservation5 {
                            process,
                            cell,
                            fixture,
                            k,
                            scenario,
                            arm,
                            cost: &cost_records[arm.index()],
                        }
                    );
                }
            }
            cell += 1;
        }
    }
    assert_eq!(
        (cell, measured, warmup, verified_calls),
        (18, 1944, 324, 13608)
    );
    println!(
        "ABP02_P5_COMPLETE process={process} cells={cell} measured={measured} \
         warmup={warmup} observations={} verified_calls={verified_calls}",
        measured + warmup,
    );
}

#[test]
fn lifecycle_and_verifier_cover_complete_outputs_without_timing() {
    let fixtures = fixtures();
    assert_eq!(fixtures.len(), 6);
    let mut cells = 0;
    let mut verified = 0;
    for (index, fixture) in fixtures.iter().enumerate() {
        assert_eq!(fixture.panel, index / 3 + 1);
        assert_eq!(fixture.width, TIMED_WIDTHS[index % 3]);
        assert_eq!(fixture.bank.len(), 12);
        assert_eq!(fixture.queries.len(), REUSED_QUERIES);
        assert_eq!(fixture.expected.len(), REUSED_QUERIES);
        let prepared = Prepared5::new(fixture);
        for k in K_VALUES {
            for scenario in Scenario::ALL {
                let mut digests = Vec::new();
                let mut cost_records = [CostRecord5::default(); 3];
                for arm in Arm5::ALL {
                    let mut outputs = Vec::with_capacity(scenario.reuse());
                    let capacity = outputs.capacity();
                    prepared.execute(arm, scenario, k, &mut outputs);
                    assert_eq!(outputs.capacity(), capacity);
                    digests.push(
                        verify_outputs5(&outputs, &fixture.expected, arm, k, scenario.reuse())
                            .unwrap(),
                    );
                    cost_records[arm.index()] = costs5(&outputs, fixture.width);
                    verified += outputs.len();
                }
                assert!(digests.iter().all(|&digest| digest == digests[0]));
                let [compact, shift, dense] = cost_records;
                for (index, name) in COST_FIELDS5.iter().enumerate() {
                    if index != 8 && !(17..23).contains(&index) {
                        assert_eq!(compact.logical[index], shift.logical[index], "{name}");
                    }
                }
                let adjustments = compact.logical[8];
                let terms = shift.logical[17];
                assert_eq!(shift.logical[8], 0);
                assert_eq!(compact.logical[9], adjustments);
                assert_eq!(shift.logical[9], adjustments);
                assert!((adjustments..=4 * adjustments).contains(&terms));
                assert_eq!(shift.logical[18], adjustments + terms);
                assert_eq!(shift.logical[19], adjustments + 2 * terms);
                assert_eq!(shift.logical[20], terms);
                assert_eq!(shift.logical[21] + shift.logical[22], terms);
                assert_eq!(compact.logical[17..23], [0; 6]);
                assert_eq!(dense.logical[17..23], [0; 6]);
                let products = fixture.width * fixture.bank.len() * scenario.reuse();
                assert_eq!(dense.logical[8], products);
                assert_eq!(dense.logical[10], products);
                assert_eq!(dense.logical[4], products);
                assert_eq!(dense.logical[5..8], [0; 3]);
                assert_eq!(dense.logical[9], 0);
                assert_eq!(dense.logical[1], 0);
                assert_eq!(dense.logical[2], fixture.width * scenario.reuse());
                for record in cost_records {
                    assert_eq!(
                        record.payload[0],
                        fixture.width * std::mem::size_of::<i64>()
                    );
                    assert_eq!(record.payload[4], k * std::mem::size_of::<(usize, i128)>());
                    assert!(record.payload[5] >= record.payload[4]);
                }
                assert_eq!(compact.payload[..5], shift.payload[..5]);
                assert_eq!(dense.payload[1..4], [0; 3]);
                assert_eq!(
                    dense.payload[6],
                    fixture.bank.len() * std::mem::size_of::<(usize, i128)>()
                );
            }
            cells += 1;
        }
    }
    assert_eq!((cells, verified), (18, 972));

    let fixture = &fixtures[0];
    let prepared = Prepared5::new(fixture);
    for arm in Arm5::ALL {
        let mut outputs = Vec::with_capacity(REUSED_QUERIES);
        prepared.execute(arm, Scenario::LifecycleR16, 3, &mut outputs);
        let wrong_arm = Arm5::ALL[(arm.index() + 1) % Arm5::ALL.len()];
        assert!(verify_outputs5(&outputs, &fixture.expected, wrong_arm, 3, 16).is_err());
        assert!(verify_outputs5(&outputs[..15], &fixture.expected, arm, 3, 16).is_err());
        assert!(verify_outputs5(&outputs, &fixture.expected[..15], arm, 3, 16).is_err());
        let expected_cost = costs5(&outputs, fixture.width);
        let changed_counter = match &mut outputs[15] {
            Captured5::CompactBranch(selection) => {
                selection.cost.base.common.bound_additions += 1;
                9
            }
            Captured5::ShiftBranch(selection) => {
                selection.cost.term_shifts += 1;
                20
            }
            Captured5::Dense(selection) => {
                selection.cost.products += 1;
                8
            }
        };
        let actual_cost = costs5(&outputs, fixture.width);
        assert_eq!(
            actual_cost.logical[changed_counter],
            expected_cost.logical[changed_counter] + 1
        );
        let ranked = match &mut outputs[15] {
            Captured5::CompactBranch(selection) => &mut selection.ranked,
            Captured5::ShiftBranch(selection) => &mut selection.ranked,
            Captured5::Dense(selection) => &mut selection.ranked,
        };
        ranked[2].1 += 1; // Last score of last query: not just a top-id check.
        assert!(verify_outputs5(&outputs, &fixture.expected, arm, 3, 16).is_err());
    }
}

#[test]
fn capture_schedule_and_record_schema_are_fixed_without_timing() {
    assert_eq!(process_index_p5(Some("0")), Ok(0));
    assert_eq!(process_index_p5(Some("1")), Ok(1));
    assert_eq!(process_index_p5(Some("2")), Ok(2));
    for invalid in [
        None,
        Some(""),
        Some("3"),
        Some("-1"),
        Some("00"),
        Some(" 0"),
        Some("0\n"),
    ] {
        assert!(process_index_p5(invalid).is_err());
    }
    assert_eq!(PHASES5, [("warmup", 2), ("measured", 12)]);
    let expected_orders = ["ABC", "ACB", "BAC", "BCA", "CAB", "CBA"];
    let mut global = [0; 3];
    for process in 0..3 {
        let mut totals = [0; 3];
        for cell in 0..18 {
            for (scenario_index, scenario) in Scenario::ALL.into_iter().enumerate() {
                let mut phase_orders = [Vec::new(), Vec::new()];
                let mut position_counts = [[0; 3]; 3];
                let mut pair_precedes = [[0; 3]; 3];
                let mut adjacent_counts = [[0; 3]; 3];
                for (phase_index, (_, triples)) in PHASES5.into_iter().enumerate() {
                    for sample in 0..triples {
                        let (arms, order) = triple_order5(process, cell, scenario_index, sample);
                        assert_eq!(
                            order,
                            expected_orders[(process + cell + scenario_index + sample) % 6]
                        );
                        phase_orders[phase_index].push(order);
                        let mut positions = [0; 3];
                        let mut visits = [0; 3];
                        for (position, arm) in arms.into_iter().enumerate() {
                            positions[arm.index()] = position;
                            visits[arm.index()] += 1;
                            assert_eq!(order.as_bytes()[position], b'A' + arm.index() as u8);
                            if phase_index == 1 {
                                position_counts[arm.index()][position] += 1;
                            }
                        }
                        assert_eq!(visits, [1; 3]);
                        if phase_index == 1 {
                            for left in 0..3 {
                                for right in 0..3 {
                                    pair_precedes[left][right] +=
                                        usize::from(positions[left] < positions[right]);
                                }
                            }
                            for pair in arms.windows(2) {
                                adjacent_counts[pair[0].index()][pair[1].index()] += 1;
                            }
                        }
                        totals[phase_index] += 3;
                        totals[2] += 3 * scenario.reuse();
                    }
                }
                assert_eq!(phase_orders[0], phase_orders[1][..2]);
                for order in expected_orders {
                    assert_eq!(phase_orders[1].iter().filter(|&&s| s == order).count(), 2);
                }
                assert_eq!(position_counts, [[4; 3]; 3]);
                assert_eq!(pair_precedes, [[0, 6, 6], [6, 0, 6], [6, 6, 0]]);
                assert_eq!(adjacent_counts, [[0, 4, 4], [4, 0, 4], [4, 4, 0]]);
            }
        }
        assert_eq!(totals, [324, 1944, 13608]);
        for (sum, total) in global.iter_mut().zip(totals) {
            *sum += total;
        }
    }
    assert_eq!(global, [972, 5832, 40824]);

    let fixture = Fixture {
        panel: 1,
        seed: SEEDS[0],
        width: 64,
        queries: Vec::new(),
        bank: vec![Vec::new(); 12],
        expected: Vec::new(),
    };
    // Literal duration is a serialization fixture, not a timing observation.
    let record = Observation5 {
        process: 0,
        cell: 0,
        fixture: &fixture,
        k: 3,
        scenario: Scenario::LifecycleR16,
        phase: "measured",
        sample: 11,
        order: "CBA",
        position: 1,
        arm: Arm5::ShiftBranch,
        elapsed_ns: 123,
        digest: 0xabc,
    };
    assert_eq!(
        record.to_string(),
        "ABP02_P5_TIME process=0 cell=0 panel=1 seed=0x4142503032000001 width=64 n=12 k=3 \
         scenario=lifecycle_r16 reuse=16 phase=measured sample=11 order=CBA position=1 \
         arm=shift_branch elapsed_ns=123 verified_calls=16 digest_fnv64=0000000000000abc"
    );
    let cost_record = CostRecord5 {
        logical: [7; COST_FIELDS5.len()],
        payload: [11; PAYLOAD_FIELDS5.len()],
    };
    let cost_line = CostObservation5 {
        process: 2,
        cell: 1,
        fixture: &fixture,
        k: 3,
        scenario: Scenario::LifecycleR16,
        arm: Arm5::ShiftBranch,
        cost: &cost_record,
    }
    .to_string();
    let mut expected = String::from(
        "ABP02_P5_COST process=2 cell=1 panel=1 seed=0x4142503032000001 width=64 n=12 k=3 \
         scenario=lifecycle_r16 reuse=16 arm=shift_branch logical_reference=warmup0 \
         repeats_verified=14 payload_max_scope=all_observations_per_query",
    );
    for name in COST_FIELDS5 {
        expected.push_str(&format!(" {name}=7"));
    }
    for name in PAYLOAD_FIELDS5 {
        expected.push_str(&format!(" {name}=11"));
    }
    assert_eq!(cost_line, expected);
    assert_eq!(cost_line.split_whitespace().count(), 50);
}

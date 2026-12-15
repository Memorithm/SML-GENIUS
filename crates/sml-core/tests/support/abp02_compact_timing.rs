//! Fixed, opt-in four-arm local diagnostic, reusing the complete P2 corpus.
//! Ordinary tests cover execution and verification without reading a clock.
//! Protocol: docs/research/ABP02_COMPACT_PROTOCOL.md.

use super::super::super::delta::{
    compact::{select_compact_traced, CompactCost, CompactSelection, CompactTable},
    DeltaCost,
};
use super::*;

const WARMUP_QUARTETS: usize = 2;
const MEASURED_QUARTETS: usize = 8;
const PHASES4: [(&str, usize); 2] = [("warmup", WARMUP_QUARTETS), ("measured", MEASURED_QUARTETS)];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Arm4 {
    Delta,
    CompactBranch,
    CompactMask,
    Dense,
}

impl Arm4 {
    const ALL: [Self; 4] = [
        Self::Delta,
        Self::CompactBranch,
        Self::CompactMask,
        Self::Dense,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Delta => "delta",
            Self::CompactBranch => "compact_branch",
            Self::CompactMask => "compact_mask",
            Self::Dense => "dense",
        }
    }

    fn index(self) -> usize {
        match self {
            Self::Delta => 0,
            Self::CompactBranch => 1,
            Self::CompactMask => 2,
            Self::Dense => 3,
        }
    }
}

// Four balanced orders, not all 24 permutations. Across a complete cycle,
// each arm occupies each position once and every directed adjacent pair
// occurs once within quartets. The measured phase uses two complete cycles.
// Carryover across boundaries between quartets is not controlled here.
const ORDERS4: [([Arm4; 4], &str); 4] = [
    (
        [
            Arm4::Delta,
            Arm4::CompactBranch,
            Arm4::Dense,
            Arm4::CompactMask,
        ],
        "ABDC",
    ),
    (
        [
            Arm4::CompactBranch,
            Arm4::CompactMask,
            Arm4::Delta,
            Arm4::Dense,
        ],
        "BCAD",
    ),
    (
        [
            Arm4::CompactMask,
            Arm4::Dense,
            Arm4::CompactBranch,
            Arm4::Delta,
        ],
        "CDBA",
    ),
    (
        [
            Arm4::Dense,
            Arm4::Delta,
            Arm4::CompactMask,
            Arm4::CompactBranch,
        ],
        "DACB",
    ),
];

fn quartet_order(
    process: usize,
    cell: usize,
    scenario: usize,
    sample: usize,
) -> ([Arm4; 4], &'static str) {
    ORDERS4[(process + cell + scenario + sample) % ORDERS4.len()]
}

// All arms write directly into the same enum-sized preallocated container.
// There is no conversion through either historical Captured or Captured3.
// Complete selections, including every counter, outlive the measured call.
enum Captured4 {
    Delta(DeltaSelection),
    CompactBranch(CompactSelection),
    CompactMask(CompactSelection),
    Dense(DenseSelection),
}

impl Captured4 {
    fn arm(&self) -> Arm4 {
        match self {
            Self::Delta(_) => Arm4::Delta,
            Self::CompactBranch(_) => Arm4::CompactBranch,
            Self::CompactMask(_) => Arm4::CompactMask,
            Self::Dense(_) => Arm4::Dense,
        }
    }

    fn ranked(&self) -> &[(usize, i128)] {
        match self {
            Self::Delta(selection) => &selection.ranked,
            Self::CompactBranch(selection) | Self::CompactMask(selection) => &selection.ranked,
            Self::Dense(selection) => &selection.ranked,
        }
    }
}

fn delta4(query: &Planes, bank: &[Planes], k: usize, table: &DeltaTable) -> Captured4 {
    let selection = select_delta_traced(
        black_box(query),
        black_box(bank),
        black_box(k),
        black_box(table),
        Mode::Pruned,
        |_| {},
        |_| {},
    )
    .expect("finite, shape-validated fixture");
    Captured4::Delta(black_box(selection))
}

fn compact4<const MASKED: bool>(
    query: &Planes,
    bank: &[Planes],
    k: usize,
    table: &CompactTable,
) -> Captured4 {
    let selection = select_compact_traced::<MASKED>(
        black_box(query),
        black_box(bank),
        black_box(k),
        black_box(table),
        Mode::Pruned,
        |_| {},
        |_| {},
    )
    .expect("finite, shape-validated fixture");
    if MASKED {
        Captured4::CompactMask(black_box(selection))
    } else {
        Captured4::CompactBranch(black_box(selection))
    }
}

fn dense4(query: &Planes, bank: &[Planes], k: usize, table: &DecodeTable) -> Captured4 {
    let selection = select_dense(
        black_box(query),
        black_box(bank),
        black_box(k),
        black_box(table),
    )
    .expect("finite, shape-validated fixture");
    Captured4::Dense(black_box(selection))
}

struct Prepared4<'a> {
    source: &'a Fixture,
    query: Planes,
    bank: Vec<Planes>,
    delta_table: DeltaTable,
    compact_table: CompactTable,
    decode_table: DecodeTable,
}

impl<'a> Prepared4<'a> {
    fn new(source: &'a Fixture) -> Self {
        Self {
            source,
            query: Planes::from_codes(&source.queries[0]).expect("finite fixture query"),
            bank: pack_bank(&source.bank),
            delta_table: DeltaTable::new().expect("finite differential prefix table"),
            compact_table: CompactTable::new().expect("finite compact differential prefix table"),
            decode_table: DecodeTable::new(),
        }
    }

    // Each lifecycle arm constructs only its own table, packs the bank once,
    // then packs/selects/drops each query and drops the packed bank. All table
    // constructors and packed-input destruction occur before this returns.
    // The common output container is allocated and later destroyed by callers,
    // outside this boundary and therefore outside the measured interval.
    #[inline(never)]
    fn execute(&self, arm: Arm4, scenario: Scenario, k: usize, outputs: &mut Vec<Captured4>) {
        if scenario == Scenario::PreparedR1 {
            outputs.push(match arm {
                Arm4::Delta => delta4(&self.query, &self.bank, k, &self.delta_table),
                Arm4::CompactBranch => {
                    compact4::<false>(&self.query, &self.bank, k, &self.compact_table)
                }
                Arm4::CompactMask => {
                    compact4::<true>(&self.query, &self.bank, k, &self.compact_table)
                }
                Arm4::Dense => dense4(&self.query, &self.bank, k, &self.decode_table),
            });
            return;
        }
        match arm {
            Arm4::Delta => {
                let table = DeltaTable::new().expect("finite differential prefix table");
                let bank = pack_bank(black_box(&self.source.bank));
                for raw_query in &self.source.queries[..scenario.reuse()] {
                    let query = Planes::from_codes(black_box(raw_query)).expect("finite query");
                    outputs.push(delta4(&query, &bank, k, &table));
                    drop(query);
                }
                drop(bank);
            }
            Arm4::CompactBranch => {
                let table = CompactTable::new().expect("finite compact differential prefix table");
                let bank = pack_bank(black_box(&self.source.bank));
                for raw_query in &self.source.queries[..scenario.reuse()] {
                    let query = Planes::from_codes(black_box(raw_query)).expect("finite query");
                    outputs.push(compact4::<false>(&query, &bank, k, &table));
                    drop(query);
                }
                drop(bank);
            }
            Arm4::CompactMask => {
                let table = CompactTable::new().expect("finite compact differential prefix table");
                let bank = pack_bank(black_box(&self.source.bank));
                for raw_query in &self.source.queries[..scenario.reuse()] {
                    let query = Planes::from_codes(black_box(raw_query)).expect("finite query");
                    outputs.push(compact4::<true>(&query, &bank, k, &table));
                    drop(query);
                }
                drop(bank);
            }
            Arm4::Dense => {
                let table = DecodeTable::new();
                let bank = pack_bank(black_box(&self.source.bank));
                for raw_query in &self.source.queries[..scenario.reuse()] {
                    let query = Planes::from_codes(black_box(raw_query)).expect("finite query");
                    outputs.push(dense4(&query, &bank, k, &table));
                    drop(query);
                }
                drop(bank);
            }
        }
    }
}

fn verify_outputs4(
    outputs: &[Captured4],
    expected: &[Vec<(usize, i128)>],
    arm: Arm4,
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
        // noncryptographic trace, using exactly P2's fold and serialization.
        fold_bytes(&mut digest, &(index as u64).to_le_bytes());
        for &(id, score) in output.ranked() {
            fold_bytes(&mut digest, &(id as u64).to_le_bytes());
            fold_bytes(&mut digest, &score.to_le_bytes());
        }
    }
    Ok(digest)
}

struct Observation4<'a> {
    process: usize,
    cell: usize,
    fixture: &'a Fixture,
    k: usize,
    scenario: Scenario,
    phase: &'static str,
    sample: usize,
    order: &'static str,
    position: usize,
    arm: Arm4,
    elapsed_ns: u128,
    digest: u64,
}

impl std::fmt::Display for Observation4<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "ABP02_P4_TIME process={} cell={} panel={} seed=0x{:016x} width={} n={} k={} \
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

fn process_index_p4(value: Option<&str>) -> Result<usize, &'static str> {
    match value {
        Some("0") => Ok(0),
        Some("1") => Ok(1),
        Some("2") => Ok(2),
        _ => Err("explicit ABP02_P4_PROCESS_INDEX=0, 1 or 2 is required for capture"),
    }
}

#[test]
#[ignore = "explicit fixed-protocol opt-level=3 local diagnostic; never ordinary CI timing"]
fn capture() {
    let requested = std::env::var("ABP02_P4_PROCESS_INDEX").ok();
    let process = process_index_p4(requested.as_deref()).expect("capture is opt-in");
    println!(
        "ABP02_P4_META protocol=ABP02-P4-v1 process={} cells=18 scenarios=3 \
         warmup_quartets={} measured_quartets={} \
         delta_table_bytes={} compact_table_bytes={} dense_table_bytes={} \
         delta_cost_bytes={} compact_cost_bytes={} dense_cost_bytes={} \
         output_slot_bytes={} output_container=preallocated_outside_clock counters=retained \
         mask_additions_per_nonzero_product=2 mask_shifts_per_nonzero_product=1 \
         mask_ands_per_nonzero_product=2 mask_nots_per_nonzero_product=1 \
         digest=fnv64_noncryptographic arch={} os={}",
        process,
        WARMUP_QUARTETS,
        MEASURED_QUARTETS,
        std::mem::size_of::<DeltaTable>(),
        std::mem::size_of::<CompactTable>(),
        std::mem::size_of::<DecodeTable>(),
        std::mem::size_of::<DeltaCost>(),
        std::mem::size_of::<CompactCost>(),
        std::mem::size_of::<DenseCost>(),
        std::mem::size_of::<Captured4>(),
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
        let prepared = Prepared4::new(fixture);
        for k in K_VALUES {
            for (scenario_index, scenario) in Scenario::ALL.into_iter().enumerate() {
                for (phase, quartets) in PHASES4 {
                    // This local sample counter deliberately restarts after
                    // warmup; its first two orders match the measured phase.
                    for sample in 0..quartets {
                        let (arms, order) = quartet_order(process, cell, scenario_index, sample);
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
                            let digest = verify_outputs4(
                                &outputs,
                                &fixture.expected,
                                arm,
                                k,
                                scenario.reuse(),
                            )
                            .unwrap_or_else(|reason| {
                                panic!(
                                    "ABP02_P4_FAILURE process={process} cell={cell} \
                                     scenario={} phase={phase} sample={sample} arm={} \
                                     elapsed_ns={elapsed_ns}: {reason}",
                                    scenario.name(),
                                    arm.name(),
                                )
                            });
                            println!(
                                "{}",
                                Observation4 {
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
            }
            cell += 1;
        }
    }
    assert_eq!(
        (cell, measured, warmup, verified_calls),
        (18, 1728, 432, 12960)
    );
    println!(
        "ABP02_P4_COMPLETE process={process} cells={cell} measured={measured} \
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
        let prepared = Prepared4::new(fixture);
        for k in K_VALUES {
            for scenario in Scenario::ALL {
                let mut digests = Vec::new();
                for arm in Arm4::ALL {
                    let mut outputs = Vec::with_capacity(scenario.reuse());
                    let capacity = outputs.capacity();
                    prepared.execute(arm, scenario, k, &mut outputs);
                    assert_eq!(outputs.capacity(), capacity);
                    digests.push(
                        verify_outputs4(&outputs, &fixture.expected, arm, k, scenario.reuse())
                            .unwrap(),
                    );
                    verified += outputs.len();
                }
                assert!(digests.iter().all(|&digest| digest == digests[0]));
            }
            cells += 1;
        }
    }
    assert_eq!((cells, verified), (18, 1296));

    let fixture = &fixtures[0];
    let prepared = Prepared4::new(fixture);
    for arm in Arm4::ALL {
        let mut outputs = Vec::with_capacity(REUSED_QUERIES);
        prepared.execute(arm, Scenario::LifecycleR16, 3, &mut outputs);
        let wrong_arm = Arm4::ALL[(arm.index() + 1) % Arm4::ALL.len()];
        assert!(verify_outputs4(&outputs, &fixture.expected, wrong_arm, 3, 16).is_err());
        assert!(verify_outputs4(&outputs[..15], &fixture.expected, arm, 3, 16).is_err());
        assert!(verify_outputs4(&outputs, &fixture.expected[..15], arm, 3, 16).is_err());
        let ranked = match &mut outputs[15] {
            Captured4::Delta(selection) => &mut selection.ranked,
            Captured4::CompactBranch(selection) | Captured4::CompactMask(selection) => {
                &mut selection.ranked
            }
            Captured4::Dense(selection) => &mut selection.ranked,
        };
        ranked[2].1 += 1; // Last score of last query: not just a top-id check.
        assert!(verify_outputs4(&outputs, &fixture.expected, arm, 3, 16).is_err());
    }
}

#[test]
fn capture_schedule_and_record_schema_are_fixed_without_timing() {
    assert_eq!(process_index_p4(Some("0")), Ok(0));
    assert_eq!(process_index_p4(Some("1")), Ok(1));
    assert_eq!(process_index_p4(Some("2")), Ok(2));
    for invalid in [
        None,
        Some(""),
        Some("3"),
        Some("-1"),
        Some("00"),
        Some(" 0"),
        Some("0\n"),
    ] {
        assert!(process_index_p4(invalid).is_err());
    }
    assert_eq!(PHASES4, [("warmup", 2), ("measured", 8)]);
    let expected_orders = ["ABDC", "BCAD", "CDBA", "DACB"];
    let mut global = [0; 3];
    for process in 0..3 {
        let mut totals = [0; 3];
        for cell in 0..18 {
            for (scenario_index, scenario) in Scenario::ALL.into_iter().enumerate() {
                let mut phase_orders = [Vec::new(), Vec::new()];
                let mut position_counts = [[0; 4]; 4];
                let mut pair_precedes = [[0; 4]; 4];
                let mut adjacent_counts = [[0; 4]; 4];
                for (phase_index, (_, quartets)) in PHASES4.into_iter().enumerate() {
                    for sample in 0..quartets {
                        let (arms, order) = quartet_order(process, cell, scenario_index, sample);
                        assert_eq!(
                            order,
                            expected_orders[(process + cell + scenario_index + sample) % 4]
                        );
                        phase_orders[phase_index].push(order);
                        let mut positions = [0; 4];
                        let mut visits = [0; 4];
                        for (position, arm) in arms.into_iter().enumerate() {
                            positions[arm.index()] = position;
                            visits[arm.index()] += 1;
                            assert_eq!(order.as_bytes()[position], b'A' + arm.index() as u8);
                            if phase_index == 1 {
                                position_counts[arm.index()][position] += 1;
                            }
                        }
                        assert_eq!(visits, [1; 4]);
                        if phase_index == 1 {
                            for left in 0..4 {
                                for right in 0..4 {
                                    pair_precedes[left][right] +=
                                        usize::from(positions[left] < positions[right]);
                                }
                            }
                            for pair in arms.windows(2) {
                                adjacent_counts[pair[0].index()][pair[1].index()] += 1;
                            }
                        }
                        totals[phase_index] += 4;
                        totals[2] += 4 * scenario.reuse();
                    }
                }
                assert_eq!(phase_orders[0], phase_orders[1][..2]);
                for order in expected_orders {
                    assert_eq!(phase_orders[1].iter().filter(|&&s| s == order).count(), 2);
                }
                assert_eq!(position_counts, [[2; 4]; 4]);
                assert_eq!(
                    pair_precedes,
                    [[0, 4, 4, 4], [4, 0, 4, 4], [4, 4, 0, 4], [4, 4, 4, 0]]
                );
                assert_eq!(
                    adjacent_counts,
                    [[0, 2, 2, 2], [2, 0, 2, 2], [2, 2, 0, 2], [2, 2, 2, 0]]
                );
            }
        }
        assert_eq!(totals, [432, 1728, 12960]);
        for (sum, total) in global.iter_mut().zip(totals) {
            *sum += total;
        }
    }
    assert_eq!(global, [1296, 5184, 38880]);

    let fixture = Fixture {
        panel: 1,
        seed: SEEDS[0],
        width: 64,
        queries: Vec::new(),
        bank: vec![Vec::new(); 12],
        expected: Vec::new(),
    };
    // Literal duration is a serialization fixture, not a timing observation.
    let record = Observation4 {
        process: 0,
        cell: 0,
        fixture: &fixture,
        k: 3,
        scenario: Scenario::LifecycleR16,
        phase: "measured",
        sample: 7,
        order: "DACB",
        position: 2,
        arm: Arm4::CompactMask,
        elapsed_ns: 123,
        digest: 0xabc,
    };
    assert_eq!(
        record.to_string(),
        "ABP02_P4_TIME process=0 cell=0 panel=1 seed=0x4142503032000001 width=64 n=12 k=3 \
         scenario=lifecycle_r16 reuse=16 phase=measured sample=7 order=DACB position=2 \
         arm=compact_mask elapsed_ns=123 verified_calls=16 digest_fnv64=0000000000000abc"
    );
}

// P5 keeps the complete historical capture above unchanged.
#[path = "abp02_shift_timing.rs"]
mod shift_timing;

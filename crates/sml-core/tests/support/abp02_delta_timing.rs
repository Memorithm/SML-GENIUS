//! Fixed, opt-in three-arm local diagnostic, reusing the complete P2 corpus.
//! Ordinary tests below exercise the lifecycle and verifier without a clock.
//! Protocol: docs/research/ABP02_DELTA_PROTOCOL.md.

use super::super::delta::{select_delta_traced, DeltaSelection, DeltaTable};
use super::*;

const WARMUP_TRIOS: usize = 2;
const MEASURED_TRIOS: usize = 6;
const PHASES: [(&str, usize); 2] = [("warmup", WARMUP_TRIOS), ("measured", MEASURED_TRIOS)];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Arm3 {
    Pruned,
    Dense,
    Delta,
}

impl Arm3 {
    const ALL: [Self; 3] = [Self::Pruned, Self::Dense, Self::Delta];

    fn name(self) -> &'static str {
        match self {
            Self::Pruned => "pruned",
            Self::Dense => "dense",
            Self::Delta => "delta",
        }
    }

    fn index(self) -> usize {
        match self {
            Self::Pruned => 0,
            Self::Dense => 1,
            Self::Delta => 2,
        }
    }
}

const ORDERS: [([Arm3; 3], &str); 6] = [
    ([Arm3::Pruned, Arm3::Dense, Arm3::Delta], "ABC"),
    ([Arm3::Pruned, Arm3::Delta, Arm3::Dense], "ACB"),
    ([Arm3::Dense, Arm3::Pruned, Arm3::Delta], "BAC"),
    ([Arm3::Dense, Arm3::Delta, Arm3::Pruned], "BCA"),
    ([Arm3::Delta, Arm3::Pruned, Arm3::Dense], "CAB"),
    ([Arm3::Delta, Arm3::Dense, Arm3::Pruned], "CBA"),
];

fn trio_order(
    process: usize,
    cell: usize,
    scenario: usize,
    sample: usize,
) -> ([Arm3; 3], &'static str) {
    ORDERS[(process + cell + scenario + sample) % ORDERS.len()]
}

// Every arm writes directly into this same enum-sized preallocated container.
// No control-arm output is converted through P2's two-arm Captured container.
// Complete selections, including every counter, stay alive beyond the timer.
enum Captured3 {
    Pruned(Selection),
    Dense(DenseSelection),
    Delta(DeltaSelection),
}

impl Captured3 {
    fn arm(&self) -> Arm3 {
        match self {
            Self::Pruned(_) => Arm3::Pruned,
            Self::Dense(_) => Arm3::Dense,
            Self::Delta(_) => Arm3::Delta,
        }
    }

    fn ranked(&self) -> &[(usize, i128)] {
        match self {
            Self::Pruned(selection) => &selection.ranked,
            Self::Dense(selection) => &selection.ranked,
            Self::Delta(selection) => &selection.ranked,
        }
    }
}

fn pruned3(query: &Planes, bank: &[Planes], k: usize, table: &PrefixTable) -> Captured3 {
    let selection = select_traced(
        black_box(query),
        black_box(bank),
        black_box(k),
        black_box(table),
        Mode::Pruned,
        |_| {},
        |_| {},
    )
    .expect("finite, shape-validated fixture");
    Captured3::Pruned(black_box(selection))
}

fn dense3(query: &Planes, bank: &[Planes], k: usize, table: &DecodeTable) -> Captured3 {
    let selection = select_dense(
        black_box(query),
        black_box(bank),
        black_box(k),
        black_box(table),
    )
    .expect("finite, shape-validated fixture");
    Captured3::Dense(black_box(selection))
}

fn delta3(query: &Planes, bank: &[Planes], k: usize, table: &DeltaTable) -> Captured3 {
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
    Captured3::Delta(black_box(selection))
}

struct Prepared3<'a> {
    baseline: Prepared<'a>,
    delta_table: DeltaTable,
}

impl<'a> Prepared3<'a> {
    fn new(source: &'a Fixture) -> Self {
        Self {
            baseline: Prepared::new(source),
            delta_table: DeltaTable::new().expect("finite differential prefix table"),
        }
    }

    // P1 and dense follow exactly their P2 lifecycle: create a table, pack the
    // bank once, then pack/select/drop each query, and drop the packed bank.
    // Delta follows the same scope. All three tables have only stack payloads.
    // The common output container is allocated and later destroyed by callers,
    // outside this boundary and therefore outside the measured interval.
    #[inline(never)]
    fn execute(&self, arm: Arm3, scenario: Scenario, k: usize, outputs: &mut Vec<Captured3>) {
        let prepared = &self.baseline;
        if scenario == Scenario::PreparedR1 {
            outputs.push(match arm {
                Arm3::Pruned => pruned3(&prepared.query, &prepared.bank, k, &prepared.prefix_table),
                Arm3::Dense => dense3(&prepared.query, &prepared.bank, k, &prepared.decode_table),
                Arm3::Delta => delta3(&prepared.query, &prepared.bank, k, &self.delta_table),
            });
            return;
        }
        match arm {
            Arm3::Pruned => {
                let table = PrefixTable::new();
                let bank = pack_bank(black_box(&prepared.source.bank));
                for raw_query in &prepared.source.queries[..scenario.reuse()] {
                    let query = Planes::from_codes(black_box(raw_query)).expect("finite query");
                    outputs.push(pruned3(&query, &bank, k, &table));
                    drop(query);
                }
                drop(bank);
            }
            Arm3::Dense => {
                let table = DecodeTable::new();
                let bank = pack_bank(black_box(&prepared.source.bank));
                for raw_query in &prepared.source.queries[..scenario.reuse()] {
                    let query = Planes::from_codes(black_box(raw_query)).expect("finite query");
                    outputs.push(dense3(&query, &bank, k, &table));
                    drop(query);
                }
                drop(bank);
            }
            Arm3::Delta => {
                let table = DeltaTable::new().expect("finite differential prefix table");
                let bank = pack_bank(black_box(&prepared.source.bank));
                for raw_query in &prepared.source.queries[..scenario.reuse()] {
                    let query = Planes::from_codes(black_box(raw_query)).expect("finite query");
                    outputs.push(delta3(&query, &bank, k, &table));
                    drop(query);
                }
                drop(bank);
            }
        }
    }
}

fn verify_outputs3(
    outputs: &[Captured3],
    expected: &[Vec<(usize, i128)>],
    arm: Arm3,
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

struct Observation3<'a> {
    process: usize,
    cell: usize,
    fixture: &'a Fixture,
    k: usize,
    scenario: Scenario,
    phase: &'static str,
    sample: usize,
    order: &'static str,
    position: usize,
    arm: Arm3,
    elapsed_ns: u128,
    digest: u64,
}

impl std::fmt::Display for Observation3<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "ABP02_P3_TIME process={} cell={} panel={} seed=0x{:016x} width={} n={} k={} \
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

fn process_index_p3(value: Option<&str>) -> Result<usize, &'static str> {
    match value {
        Some("0") => Ok(0),
        Some("1") => Ok(1),
        Some("2") => Ok(2),
        _ => Err("explicit ABP02_P3_PROCESS_INDEX=0, 1 or 2 is required for capture"),
    }
}

#[test]
#[ignore = "explicit fixed-protocol opt-level=3 local diagnostic; never ordinary CI timing"]
fn capture() {
    let requested = std::env::var("ABP02_P3_PROCESS_INDEX").ok();
    let process = process_index_p3(requested.as_deref()).expect("capture is opt-in");
    println!(
        "ABP02_P3_META protocol=ABP02-P3-v1 process={} cells=18 scenarios=3 \
         warmup_trios={} measured_trios={} prefix_table_bytes={} dense_table_bytes={} \
         delta_table_bytes={} output_slot_bytes={} \
         output_container=preallocated_outside_clock counters=retained \
         digest=fnv64_noncryptographic arch={} os={}",
        process,
        WARMUP_TRIOS,
        MEASURED_TRIOS,
        std::mem::size_of::<PrefixTable>(),
        std::mem::size_of::<DecodeTable>(),
        std::mem::size_of::<DeltaTable>(),
        std::mem::size_of::<Captured3>(),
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
        let prepared = Prepared3::new(fixture);
        for k in K_VALUES {
            for (scenario_index, scenario) in Scenario::ALL.into_iter().enumerate() {
                for (phase, trios) in PHASES {
                    // This local sample counter deliberately restarts after
                    // warmup; its first two orders match the measured phase.
                    for sample in 0..trios {
                        let (arms, order) = trio_order(process, cell, scenario_index, sample);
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
                            let digest = verify_outputs3(
                                &outputs,
                                &fixture.expected,
                                arm,
                                k,
                                scenario.reuse(),
                            )
                            .unwrap_or_else(|reason| {
                                panic!(
                                    "ABP02_P3_FAILURE process={process} cell={cell} \
                                     scenario={} phase={phase} sample={sample} arm={} \
                                     elapsed_ns={elapsed_ns}: {reason}",
                                    scenario.name(),
                                    arm.name(),
                                )
                            });
                            println!(
                                "{}",
                                Observation3 {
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
        (18, 972, 324, 7776)
    );
    println!(
        "ABP02_P3_COMPLETE process={process} cells={cell} measured={measured} \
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
        let prepared = Prepared3::new(fixture);
        for k in K_VALUES {
            for scenario in Scenario::ALL {
                let mut digests = Vec::new();
                for arm in Arm3::ALL {
                    let mut outputs = Vec::with_capacity(scenario.reuse());
                    let capacity = outputs.capacity();
                    prepared.execute(arm, scenario, k, &mut outputs);
                    assert_eq!(outputs.capacity(), capacity);
                    digests.push(
                        verify_outputs3(&outputs, &fixture.expected, arm, k, scenario.reuse())
                            .unwrap(),
                    );
                    verified += outputs.len();
                }
                assert!(digests.iter().all(|&digest| digest == digests[0]));
            }
            cells += 1;
        }
    }
    assert_eq!((cells, verified), (18, 972));

    let fixture = &fixtures[0];
    let prepared = Prepared3::new(fixture);
    for arm in Arm3::ALL {
        let mut outputs = Vec::with_capacity(REUSED_QUERIES);
        prepared.execute(arm, Scenario::LifecycleR16, 3, &mut outputs);
        let wrong_arm = Arm3::ALL[(arm.index() + 1) % Arm3::ALL.len()];
        assert!(verify_outputs3(&outputs, &fixture.expected, wrong_arm, 3, 16).is_err());
        assert!(verify_outputs3(&outputs[..15], &fixture.expected, arm, 3, 16).is_err());
        assert!(verify_outputs3(&outputs, &fixture.expected[..15], arm, 3, 16).is_err());
        let ranked = match &mut outputs[15] {
            Captured3::Pruned(selection) => &mut selection.ranked,
            Captured3::Dense(selection) => &mut selection.ranked,
            Captured3::Delta(selection) => &mut selection.ranked,
        };
        ranked[2].1 += 1; // Last score of last query: not just a top-id check.
        assert!(verify_outputs3(&outputs, &fixture.expected, arm, 3, 16).is_err());
    }
}

#[test]
fn capture_schedule_and_record_schema_are_fixed_without_timing() {
    assert_eq!(process_index_p3(Some("0")), Ok(0));
    assert_eq!(process_index_p3(Some("1")), Ok(1));
    assert_eq!(process_index_p3(Some("2")), Ok(2));
    for invalid in [
        None,
        Some(""),
        Some("3"),
        Some("-1"),
        Some("00"),
        Some(" 0"),
        Some("0\n"),
    ] {
        assert!(process_index_p3(invalid).is_err());
    }
    assert_eq!(PHASES, [("warmup", 2), ("measured", 6)]);
    let expected_orders = ["ABC", "ACB", "BAC", "BCA", "CAB", "CBA"];
    let mut global = [0; 3];
    for process in 0..3 {
        let mut totals = [0; 3];
        for cell in 0..18 {
            for (scenario_index, scenario) in Scenario::ALL.into_iter().enumerate() {
                let mut phase_orders = [Vec::new(), Vec::new()];
                let mut position_counts = [[0; 3]; 3];
                let mut pair_precedes = [[0; 3]; 3];
                for (phase_index, (_, trios)) in PHASES.into_iter().enumerate() {
                    for sample in 0..trios {
                        let (arms, order) = trio_order(process, cell, scenario_index, sample);
                        assert_eq!(
                            order,
                            expected_orders[(process + cell + scenario_index + sample) % 6]
                        );
                        phase_orders[phase_index].push(order);
                        let mut positions = [0; 3];
                        for (position, arm) in arms.into_iter().enumerate() {
                            positions[arm.index()] = position;
                            assert_eq!(order.as_bytes()[position], b'A' + arm.index() as u8);
                            if phase_index == 1 {
                                position_counts[arm.index()][position] += 1;
                            }
                        }
                        assert_ne!(arms[0], arms[1]);
                        assert_ne!(arms[0], arms[2]);
                        assert_ne!(arms[1], arms[2]);
                        if phase_index == 1 {
                            for left in 0..3 {
                                for right in 0..3 {
                                    pair_precedes[left][right] +=
                                        usize::from(positions[left] < positions[right]);
                                }
                            }
                        }
                        totals[phase_index] += 3;
                        totals[2] += 3 * scenario.reuse();
                    }
                }
                assert_eq!(phase_orders[0], phase_orders[1][..2]);
                for order in expected_orders {
                    assert_eq!(phase_orders[1].iter().filter(|&&s| s == order).count(), 1);
                }
                assert_eq!(position_counts, [[2; 3]; 3]);
                assert_eq!(pair_precedes, [[0, 3, 3], [3, 0, 3], [3, 3, 0]]);
            }
        }
        assert_eq!(totals, [324, 972, 7776]);
        for (sum, total) in global.iter_mut().zip(totals) {
            *sum += total;
        }
    }
    assert_eq!(global, [972, 2916, 23328]);

    let fixture = Fixture {
        panel: 1,
        seed: SEEDS[0],
        width: 64,
        queries: Vec::new(),
        bank: vec![Vec::new(); 12],
        expected: Vec::new(),
    };
    // Literal duration is a serialization fixture, not a timing observation.
    let record = Observation3 {
        process: 0,
        cell: 0,
        fixture: &fixture,
        k: 3,
        scenario: Scenario::LifecycleR16,
        phase: "measured",
        sample: 5,
        order: "CBA",
        position: 2,
        arm: Arm3::Pruned,
        elapsed_ns: 123,
        digest: 0xabc,
    };
    assert_eq!(
        record.to_string(),
        "ABP02_P3_TIME process=0 cell=0 panel=1 seed=0x4142503032000001 width=64 n=12 k=3 \
         scenario=lifecycle_r16 reuse=16 phase=measured sample=5 order=CBA position=2 \
         arm=pruned elapsed_ns=123 verified_calls=16 digest_fnv64=0000000000000abc"
    );
}

// P4 adds compact-table controls; the complete P3 harness above is unchanged.
#[path = "abp02_compact_timing.rs"]
mod compact_timing;

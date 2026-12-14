//! Fixed, opt-in local diagnostic. The ordinary tests below exercise the
//! lifecycle and output verifier without reading a clock or running capture.
//! Protocol: docs/research/ABP02_DENSE_PROTOCOL.md, issue #1244/7711479688.

use super::*;
use std::cmp::Reverse;
use std::hint::black_box;
use std::time::Instant;

const SEEDS: [u64; 2] = [0x4142_5030_3200_0001, 0x4142_5030_3200_0002];
const SOURCE_WIDTHS: [usize; 9] = [0, 1, 63, 64, 65, 127, 128, 129, 4096];
const TIMED_WIDTHS: [usize; 3] = [64, 129, 4096];
const K_VALUES: [usize; 3] = [1, 3, 12];
const REUSED_QUERIES: usize = 16;
const WARMUP_PAIRS: usize = 2;
const MEASURED_PAIRS: usize = 6;
const FNV_OFFSET: u64 = 14_695_981_039_346_656_037;
const FNV_PRIME: u64 = 1_099_511_628_211;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Arm {
    Pruned,
    Dense,
}

impl Arm {
    fn name(self) -> &'static str {
        match self {
            Self::Pruned => "pruned",
            Self::Dense => "dense",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scenario {
    PreparedR1,
    LifecycleR1,
    LifecycleR16,
}

impl Scenario {
    const ALL: [Self; 3] = [Self::PreparedR1, Self::LifecycleR1, Self::LifecycleR16];

    fn name(self) -> &'static str {
        match self {
            Self::PreparedR1 => "prepared_r1",
            Self::LifecycleR1 => "lifecycle_r1",
            Self::LifecycleR16 => "lifecycle_r16",
        }
    }

    fn reuse(self) -> usize {
        if self == Self::LifecycleR16 {
            REUSED_QUERIES
        } else {
            1
        }
    }
}

fn arm_order(process: usize, cell: usize, scenario: usize, sample: usize) -> [Arm; 2] {
    if (process + cell + scenario + sample) % 2 == 0 {
        [Arm::Pruned, Arm::Dense]
    } else {
        [Arm::Dense, Arm::Pruned]
    }
}

fn finite_code(state: &mut u64) -> u8 {
    loop {
        *state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        let code = (*state >> 56) as u8;
        if code != 0x80 {
            return code;
        }
    }
}

struct Fixture {
    panel: usize,
    seed: u64,
    width: usize,
    queries: Vec<Vec<u8>>,
    bank: Vec<Vec<u8>>,
    // Complete independently ranked banks, one for each of the 16 queries.
    expected: Vec<Vec<(usize, i128)>>,
}

fn fixtures() -> Vec<Fixture> {
    let oracle: [Option<i128>; 256] =
        std::array::from_fn(|code| signed_oracle::decode_units(code as u8));
    let mut fixtures = Vec::new();
    for (panel, seed) in SEEDS.into_iter().enumerate() {
        let mut state = seed;
        for width in SOURCE_WIDTHS {
            // Generate every P1 width in its original order, including widths
            // not timed here. Filtering must not change the LCG stream.
            let query: Vec<_> = (0..width).map(|_| finite_code(&mut state)).collect();
            let bank: Vec<Vec<_>> = (0..12)
                .map(|_| (0..width).map(|_| finite_code(&mut state)).collect())
                .collect();
            if !TIMED_WIDTHS.contains(&width) {
                continue;
            }
            let mut query_state = seed ^ 0x5032_0000_0000_0000 ^ width as u64;
            let mut queries = vec![query];
            queries.extend((1..REUSED_QUERIES).map(|_| {
                (0..width)
                    .map(|_| finite_code(&mut query_state))
                    .collect::<Vec<_>>()
            }));
            let expected = queries
                .iter()
                .map(|query| {
                    let mut ranked: Vec<_> = bank
                        .iter()
                        .enumerate()
                        .map(|(id, row)| {
                            let score = query
                                .iter()
                                .zip(row)
                                .map(|(&q, &x)| {
                                    oracle[usize::from(q)].unwrap()
                                        * oracle[usize::from(x)].unwrap()
                                })
                                .sum::<i128>();
                            (id, score)
                        })
                        .collect();
                    ranked.sort_by_key(|&(id, score)| (Reverse(score), id));
                    ranked
                })
                .collect();
            fixtures.push(Fixture {
                panel: panel + 1,
                seed,
                width,
                queries,
                bank,
                expected,
            });
        }
    }
    fixtures
}

// The same enum-sized output container is preallocated outside each timer for
// both arms. Every returned Selection, including all of its counters, remains
// alive until after the timer and the complete-output verification.
enum Captured {
    Pruned(Selection),
    Dense(DenseSelection),
}

impl Captured {
    fn arm(&self) -> Arm {
        match self {
            Self::Pruned(_) => Arm::Pruned,
            Self::Dense(_) => Arm::Dense,
        }
    }

    fn ranked(&self) -> &[(usize, i128)] {
        match self {
            Self::Pruned(result) => &result.ranked,
            Self::Dense(result) => &result.ranked,
        }
    }
}

fn pruned(query: &Planes, bank: &[Planes], k: usize, table: &PrefixTable) -> Captured {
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
    Captured::Pruned(black_box(selection))
}

fn dense(query: &Planes, bank: &[Planes], k: usize, table: &DecodeTable) -> Captured {
    let selection = select_dense(
        black_box(query),
        black_box(bank),
        black_box(k),
        black_box(table),
    )
    .expect("finite, shape-validated fixture");
    Captured::Dense(black_box(selection))
}

fn pack_bank(bank: &[Vec<u8>]) -> Vec<Planes> {
    bank.iter()
        .map(|row| Planes::from_codes(black_box(row)).expect("finite fixture bank"))
        .collect()
}

struct Prepared<'a> {
    source: &'a Fixture,
    query: Planes,
    bank: Vec<Planes>,
    prefix_table: PrefixTable,
    decode_table: DecodeTable,
}

impl<'a> Prepared<'a> {
    fn new(source: &'a Fixture) -> Self {
        Self {
            source,
            query: Planes::from_codes(&source.queries[0]).expect("finite fixture query"),
            bank: pack_bank(&source.bank),
            prefix_table: PrefixTable::new(),
            decode_table: DecodeTable::new(),
        }
    }

    // Keep the entire lifecycle behind this call boundary: table creation,
    // bank/query packing, selection, and packed-input destruction happen
    // before return. The output-container allocation and its later destruction
    // are outside this method and therefore outside the measurement.
    #[inline(never)]
    fn execute(&self, arm: Arm, scenario: Scenario, k: usize, outputs: &mut Vec<Captured>) {
        if scenario == Scenario::PreparedR1 {
            outputs.push(match arm {
                Arm::Pruned => pruned(&self.query, &self.bank, k, &self.prefix_table),
                Arm::Dense => dense(&self.query, &self.bank, k, &self.decode_table),
            });
            return;
        }
        match arm {
            Arm::Pruned => {
                let table = PrefixTable::new();
                let bank = pack_bank(black_box(&self.source.bank));
                for raw_query in &self.source.queries[..scenario.reuse()] {
                    let query = Planes::from_codes(black_box(raw_query)).expect("finite query");
                    outputs.push(pruned(&query, &bank, k, &table));
                    drop(query);
                }
                drop(bank);
                // table has only a stack payload; its lifetime ends here.
            }
            Arm::Dense => {
                let table = DecodeTable::new();
                let bank = pack_bank(black_box(&self.source.bank));
                for raw_query in &self.source.queries[..scenario.reuse()] {
                    let query = Planes::from_codes(black_box(raw_query)).expect("finite query");
                    outputs.push(dense(&query, &bank, k, &table));
                    drop(query);
                }
                drop(bank);
                // table has only a stack payload; its lifetime ends here.
            }
        }
    }
}

fn fold_bytes(digest: &mut u64, bytes: &[u8]) {
    for &byte in bytes {
        *digest = (*digest ^ u64::from(byte)).wrapping_mul(FNV_PRIME);
    }
}

fn verify_outputs(
    outputs: &[Captured],
    expected: &[Vec<(usize, i128)>],
    arm: Arm,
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
        // This trace is deliberately not a cryptographic proof. Correctness
        // above compares every returned id and every full i128 score.
        fold_bytes(&mut digest, &(index as u64).to_le_bytes());
        for &(id, score) in output.ranked() {
            fold_bytes(&mut digest, &(id as u64).to_le_bytes());
            fold_bytes(&mut digest, &score.to_le_bytes());
        }
    }
    Ok(digest)
}

struct Observation<'a> {
    process: usize,
    cell: usize,
    fixture: &'a Fixture,
    k: usize,
    scenario: Scenario,
    phase: &'static str,
    sample: usize,
    order: &'static str,
    position: usize,
    arm: Arm,
    elapsed_ns: u128,
    digest: u64,
}

impl std::fmt::Display for Observation<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "ABP02_P2_TIME process={} cell={} panel={} seed=0x{:016x} width={} n={} k={} \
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

fn process_index(value: Option<&str>) -> Result<usize, &'static str> {
    match value {
        Some("0") => Ok(0),
        Some("1") => Ok(1),
        Some("2") => Ok(2),
        _ => Err("explicit ABP02_PROCESS_INDEX=0, 1 or 2 is required for capture"),
    }
}

#[test]
#[ignore = "explicit fixed-protocol opt-level=3 local diagnostic; never ordinary CI timing"]
fn capture() {
    let requested = std::env::var("ABP02_PROCESS_INDEX").ok();
    let process = process_index(requested.as_deref()).expect("capture is opt-in");
    println!(
        "ABP02_P2_META protocol=ABP02-P2-v1 process={} cells=18 scenarios=3 \
         warmup_pairs={} measured_pairs={} prefix_table_bytes={} dense_table_bytes={} \
         output_container=preallocated_outside_clock counters=retained \
         digest=fnv64_noncryptographic arch={} os={}",
        process,
        WARMUP_PAIRS,
        MEASURED_PAIRS,
        std::mem::size_of::<PrefixTable>(),
        std::mem::size_of::<DecodeTable>(),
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
        let prepared = Prepared::new(fixture);
        for k in K_VALUES {
            for (scenario_index, scenario) in Scenario::ALL.into_iter().enumerate() {
                for (phase, pairs) in [("warmup", WARMUP_PAIRS), ("measured", MEASURED_PAIRS)] {
                    for sample in 0..pairs {
                        let arms = arm_order(process, cell, scenario_index, sample);
                        let order = if arms[0] == Arm::Pruned { "AB" } else { "BA" };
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
                            let digest = verify_outputs(
                                &outputs,
                                &fixture.expected,
                                arm,
                                k,
                                scenario.reuse(),
                            )
                            .unwrap_or_else(|reason| {
                                panic!(
                                    "ABP02_P2_FAILURE process={process} cell={cell} \
                                     scenario={} phase={phase} sample={sample} arm={} \
                                     elapsed_ns={elapsed_ns}: {reason}",
                                    scenario.name(),
                                    arm.name(),
                                )
                            });
                            println!(
                                "{}",
                                Observation {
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
        (18, 648, 216, 5184)
    );
    println!(
        "ABP02_P2_COMPLETE process={process} cells={cell} measured={measured} \
         warmup={warmup} observations={} verified_calls={verified_calls}",
        measured + warmup,
    );
}

#[test]
fn lifecycle_and_verifier_cover_complete_outputs_without_timing() {
    let fixtures = fixtures();
    assert_eq!(fixtures.len(), 6);
    let mut verified = 0;
    for (index, fixture) in fixtures.iter().enumerate() {
        assert_eq!(fixture.panel, index / 3 + 1);
        assert_eq!(fixture.width, TIMED_WIDTHS[index % 3]);
        assert_eq!(fixture.queries.len(), REUSED_QUERIES);
        assert_eq!(fixture.expected.len(), REUSED_QUERIES);
        let prepared = Prepared::new(fixture);
        for k in K_VALUES {
            for scenario in Scenario::ALL {
                let mut digests = Vec::new();
                for arm in [Arm::Pruned, Arm::Dense] {
                    let mut outputs = Vec::with_capacity(scenario.reuse());
                    prepared.execute(arm, scenario, k, &mut outputs);
                    digests.push(
                        verify_outputs(&outputs, &fixture.expected, arm, k, scenario.reuse())
                            .unwrap(),
                    );
                    verified += outputs.len();
                }
                assert_eq!(digests[0], digests[1]);
            }
        }
    }
    assert_eq!(verified, 648);

    let fixture = &fixtures[0];
    let prepared = Prepared::new(fixture);
    let mut outputs = Vec::with_capacity(REUSED_QUERIES);
    prepared.execute(Arm::Dense, Scenario::LifecycleR16, 3, &mut outputs);
    assert!(verify_outputs(&outputs, &fixture.expected, Arm::Pruned, 3, 16).is_err());
    assert!(verify_outputs(&outputs[..15], &fixture.expected, Arm::Dense, 3, 16).is_err());
    assert!(verify_outputs(&outputs, &fixture.expected[..15], Arm::Dense, 3, 16).is_err());
    if let Captured::Dense(last) = &mut outputs[15] {
        last.ranked[2].1 += 1; // Last output, last rank: not just a top-id check.
    } else {
        panic!("expected dense output");
    }
    assert!(verify_outputs(&outputs, &fixture.expected, Arm::Dense, 3, 16).is_err());
}

#[test]
fn capture_schedule_and_record_schema_are_fixed_without_timing() {
    assert_eq!(process_index(Some("0")), Ok(0));
    assert_eq!(process_index(Some("1")), Ok(1));
    assert_eq!(process_index(Some("2")), Ok(2));
    for invalid in [None, Some(""), Some("3"), Some("-1"), Some("00")] {
        assert!(process_index(invalid).is_err());
    }
    for process in 0..3 {
        for cell in 0..18 {
            for scenario in 0..3 {
                for pairs in [WARMUP_PAIRS, MEASURED_PAIRS] {
                    let mut pruned_first = 0;
                    for sample in 0..pairs {
                        let order = arm_order(process, cell, scenario, sample);
                        assert_ne!(order[0], order[1]);
                        assert_ne!(order[0], arm_order(process, cell, scenario, sample + 1)[0]);
                        pruned_first += usize::from(order[0] == Arm::Pruned);
                    }
                    assert_eq!(pruned_first, pairs / 2);
                }
            }
        }
    }
    let fixture = Fixture {
        panel: 1,
        seed: SEEDS[0],
        width: 64,
        queries: Vec::new(),
        bank: vec![Vec::new(); 12],
        expected: Vec::new(),
    };
    // Literal duration is a serialization fixture, not a timing observation.
    let record = Observation {
        process: 0,
        cell: 0,
        fixture: &fixture,
        k: 3,
        scenario: Scenario::LifecycleR16,
        phase: "measured",
        sample: 5,
        order: "BA",
        position: 1,
        arm: Arm::Pruned,
        elapsed_ns: 123,
        digest: 0xabc,
    };
    assert_eq!(
        record.to_string(),
        "ABP02_P2_TIME process=0 cell=0 panel=1 seed=0x4142503032000001 width=64 n=12 k=3 \
         scenario=lifecycle_r16 reuse=16 phase=measured sample=5 order=BA position=1 \
         arm=pruned elapsed_ns=123 verified_calls=16 digest_fnv64=0000000000000abc"
    );
}

// P3 reuses this corpus and verifier in a new three-arm orchestration.
#[path = "abp02_delta_timing.rs"]
mod delta_timing;

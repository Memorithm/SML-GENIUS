//! PCEQ-3 controlled native CPU microbenchmark: same trusted source and bounds.
//!
//! Dense PCEQ-2 and sparse PCEQ-3 receive the same block recipe, quantization
//! envelopes and weight vector. Measures end-to-end production + quantization +
//! signed weighted-sum, including producer metadata callback. Does not measure
//! physical DDR bytes. See docs/research/PCEQ3_SPARSE_PAYLOAD.md.
//!
//! `--with-pceq4` adds a third arm, `versioned_pceq4`: the same sparse
//! encoding through `pceq4::quantize_sparse_versioned`, measuring the cost of
//! its producer identity/revision checks (docs/research/
//! PCEQ4_EPOCH_CERTIFICATE_CONTRACT.md). Its preflight also proves that a
//! revision change during quantization discards the snapshot. Without the
//! flag the protocol and output are unchanged.

use sml_core::pceq0::{quantize_streaming_bounded, ProducerBound};
use sml_core::pceq3::quantize_sparse_bounded;
use sml_core::pceq4::{quantize_sparse_versioned, Pceq4Error, VersionedBlockProducer};
use std::cell::Cell;
use std::hint::black_box;
use std::time::Instant;

const SEED: u64 = 0x3ce0_2026_1106_0019;
const WARMUPS: usize = 3;
const ROUNDS: usize = 9;

const PRODUCER_ID: u128 = 0x5ce4_2026_1203;

#[derive(Clone, Copy)]
enum Variant {
    Dense,
    Sparse,
    Versioned,
}

impl Variant {
    fn name(self) -> &'static str {
        match self {
            Self::Dense => "dense_pceq2",
            Self::Sparse => "sparse_pceq3",
            Self::Versioned => "versioned_pceq4",
        }
    }
}

/// The benchmark's trusted block recipe published as one immutable PCEQ-4
/// revision. `bump_after_reads` simulates a producer that publishes a new
/// revision after that many sample reads (preflight only).
struct RecipeProducer {
    block_size: usize,
    zero_pct: usize,
    revision: Cell<u64>,
    reads: Cell<usize>,
    bump_after_reads: Option<usize>,
}

impl RecipeProducer {
    fn new(block_size: usize, zero_pct: usize) -> Self {
        Self {
            block_size,
            zero_pct,
            revision: Cell::new(1),
            reads: Cell::new(0),
            bump_after_reads: None,
        }
    }
}

impl VersionedBlockProducer for RecipeProducer {
    fn producer_id(&self) -> u128 {
        PRODUCER_ID
    }

    fn revision(&self) -> u64 {
        self.revision.get()
    }

    fn block_bound(&self, block: usize) -> ProducerBound {
        block_bound(block, self.zero_pct)
    }

    fn sample(&self, index: usize) -> i16 {
        let reads = self.reads.get() + 1;
        self.reads.set(reads);
        if self.bump_after_reads == Some(reads) {
            self.revision.set(self.revision.get() + 1);
        }
        value(index, self.block_size)
    }
}

fn active_block(block: usize, zero_pct: usize) -> bool {
    (block.wrapping_mul(73).wrapping_add(41) % 100) >= zero_pct
}

fn block_bound(block: usize, zero_pct: usize) -> ProducerBound {
    if active_block(block, zero_pct) {
        ProducerBound::MaxAbs(32_768)
    } else {
        ProducerBound::CertifiedZero
    }
}

fn value(index: usize, block_size: usize) -> i16 {
    if index % block_size == 0 {
        i16::MIN
    } else {
        let mut v = (index as u64).wrapping_add(SEED);
        v = v.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        v ^= v >> 29;
        v as i16
    }
}

fn execute(
    variant: Variant,
    len: usize,
    block: usize,
    zero_pct: usize,
    weights: &[i16],
) -> (i128, u128, usize) {
    match variant {
        Variant::Dense => {
            let e = quantize_streaming_bounded(
                len,
                block,
                |i| value(i, block),
                |b| block_bound(b, zero_pct),
            )
            .expect("valid dense bounds");
            let result = (
                e.weighted_sum(weights).expect("weight shape"),
                e.logical_bytes(),
                e.metadata().iter().filter(|m| m.active()).count(),
            );
            black_box(result)
        }
        Variant::Sparse => {
            let e = quantize_sparse_bounded(
                len,
                block,
                |i| value(i, block),
                |b| block_bound(b, zero_pct),
            )
            .expect("valid sparse bounds");
            let result = (
                e.weighted_sum(weights).expect("weight shape"),
                e.logical_bytes(),
                e.active_blocks(),
            );
            black_box(result)
        }
        Variant::Versioned => {
            let producer = RecipeProducer::new(block, zero_pct);
            let v = quantize_sparse_versioned(len, block, &producer).expect("stable revision");
            let e = v.snapshot();
            let result = (
                e.weighted_sum(weights).expect("weight shape"),
                e.logical_bytes(),
                e.active_blocks(),
            );
            black_box(result)
        }
    }
}

/// PCEQ-4 preflight: the versioned snapshot is the PCEQ-3 snapshot bound to
/// the producer identity and revision, and a revision change during the
/// source reads discards the whole result.
fn preflight_pceq4(len: usize, block: usize, zero_pct: usize) {
    let sparse = quantize_sparse_bounded(
        len,
        block,
        |i| value(i, block),
        |b| block_bound(b, zero_pct),
    )
    .unwrap();
    let producer = RecipeProducer::new(block, zero_pct);
    let versioned = quantize_sparse_versioned(len, block, &producer).unwrap();
    assert_eq!(versioned.snapshot(), &sparse);
    assert_eq!(versioned.producer_id(), PRODUCER_ID);
    assert_eq!(versioned.revision(), 1);
    let expected_calls = (0..len)
        .filter(|&i| active_block(i / block, zero_pct))
        .count();
    assert_eq!(producer.reads.get(), expected_calls);
    if expected_calls > 0 {
        let racing = RecipeProducer {
            bump_after_reads: Some(expected_calls.div_ceil(2)),
            ..RecipeProducer::new(block, zero_pct)
        };
        assert!(matches!(
            quantize_sparse_versioned(len, block, &racing),
            Err(Pceq4Error::RevisionChanged { .. })
        ));
    }
}

fn preflight(len: usize, block: usize, zero_pct: usize, weights: &[i16]) {
    let mut dense_calls = 0;
    let d = quantize_streaming_bounded(
        len,
        block,
        |i| {
            dense_calls += 1;
            value(i, block)
        },
        |b| block_bound(b, zero_pct),
    )
    .unwrap();

    let mut sparse_calls = 0;
    let s = quantize_sparse_bounded(
        len,
        block,
        |i| {
            sparse_calls += 1;
            value(i, block)
        },
        |b| block_bound(b, zero_pct),
    )
    .unwrap();

    let expected_calls = (0..len)
        .filter(|&i| active_block(i / block, zero_pct))
        .count();
    assert_eq!(dense_calls, expected_calls);
    assert_eq!(sparse_calls, expected_calls);
    assert_eq!(s.reconstruct(), d.reconstruct());
    assert_eq!(s.weighted_sum(weights), d.weighted_sum(weights));
    assert_eq!(
        s.active_blocks(),
        d.metadata().iter().filter(|m| m.active()).count()
    );
    assert!(s.codes().len() <= d.codes().len());
}

fn benchmark(len: usize, block: usize, zero_pct: usize, with_pceq4: bool) {
    let weights = (0..len)
        .map(|i| ((i as u32).wrapping_mul(17) % 41) as i16 - 20)
        .collect::<Vec<_>>();
    preflight(len, block, zero_pct, &weights);

    let variants: &[Variant] = if with_pceq4 {
        preflight_pceq4(len, block, zero_pct);
        &[Variant::Dense, Variant::Sparse, Variant::Versioned]
    } else {
        &[Variant::Dense, Variant::Sparse]
    };
    let arms = variants.len();
    let mut samples = vec![Vec::with_capacity(ROUNDS); arms];
    let mut results = vec![(0_i128, 0_u128, 0_usize); arms];
    for trial in 0..WARMUPS + ROUNDS {
        for offset in 0..arms {
            let slot = (trial + offset) % arms;
            let started = Instant::now();
            let result = execute(variants[slot], len, block, zero_pct, &weights);
            let duration = started.elapsed();
            results[slot] = result;
            if trial >= WARMUPS {
                samples[slot].push(duration.as_nanos());
            }
        }
    }
    for result in &results[1..] {
        assert_eq!(results[0].0, result.0);
        assert_eq!(results[0].2, result.2);
    }
    for i in 0..arms {
        let v = variants[i];
        samples[i].sort_unstable();
        let median_ns = samples[i][ROUNDS / 2];
        let p95_index = (ROUNDS * 95).div_ceil(100) - 1;
        let p95_ns = samples[i][p95_index];
        println!(
            "PCEQ3_RESULT_V1,len={len},block={block},zero_percent={zero_pct},variant={},seed={SEED:#x},samples={ROUNDS},warmups={WARMUPS},median_ns={median_ns},p95_ns={p95_ns},logical_bytes={},active_blocks={},checksum={},drambytes=UNMEASURED",
            v.name(), results[i].1, results[i].2, results[i].0
        );
    }
}

fn main() {
    let with_pceq4 = match std::env::args().nth(1).as_deref() {
        None => false,
        Some("--with-pceq4") => true,
        Some(_) => {
            eprintln!("usage: sml-pceq3-bench [--with-pceq4]");
            std::process::exit(2);
        }
    };
    println!(
        "PCEQ3_PROTOCOL_V1,source=trusted_block_recipe,measured=producer_bound_quantization_consumer,drambytes=UNMEASURED,model_quality=NOT_EVALUATED"
    );
    for len in [4_096, 65_536, 262_144] {
        for block in [32, 64, 128] {
            for zero_pct in [0, 50, 90, 100] {
                benchmark(len, block, zero_pct, with_pceq4);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn producer_and_sparse_dense_oracles_are_identical() {
        for len in [0, 1, 31, 32, 33, 63, 64, 65, 129, 1025] {
            for block in [32, 64, 128] {
                for zero_pct in [0, 50, 90, 100] {
                    let weights = vec![2_i16; len];
                    preflight(len, block, zero_pct, &weights);
                    let dense = execute(Variant::Dense, len, block, zero_pct, &weights);
                    let sparse = execute(Variant::Sparse, len, block, zero_pct, &weights);
                    assert_eq!(dense.0, sparse.0);
                    assert!(sparse.1 <= dense.1 + len.div_ceil(block).div_ceil(64) as u128 * 8);
                    preflight_pceq4(len, block, zero_pct);
                    let versioned = execute(Variant::Versioned, len, block, zero_pct, &weights);
                    assert_eq!(versioned, sparse);
                }
            }
        }
    }
}

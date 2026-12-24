//! Bounded physical qualification surface. Do not execute on a shared device
//! without its separate RemoteOps admission. No CPU/virtual adapter fallback.
use sml_core::anf_native_program::{
    NativeAnfGpuLimits, NativeAnfOp, NativeAnfProgram, NativeProgramLimits,
};
use sml_core::anf_wide_sparse::{WideAnfGate, WideAnfLimits, WideAnfPruningPolicy};
use sml_core::train::TruthTable2;
use sml_native_kernels::portable_gpu::{PortableAnfLimits, PortableGpu};
use std::time::Instant;
const K: usize = 256;
const REPEATS: usize = 9;
const CAP: usize = 256 << 20;
fn next(s: &mut u64) -> u64 {
    *s = s.wrapping_add(0x9e3779b97f4a7c15);
    let mut z = *s;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    z ^ (z >> 31)
}
fn fixture() -> NativeAnfProgram {
    let terms = (0..4)
        .flat_map(|j| (32..K).map(move |i| vec![0, 1, 2 + j, i]))
        .collect();
    let wide = WideAnfGate::from_monomials(
        (0..K).collect(),
        terms,
        K,
        WideAnfLimits::new(1024, 1024, 4096, 4096, 4096),
    )
    .expect("wide");
    let dense = WideAnfGate::from_monomials(
        vec![K, 7],
        vec![vec![], vec![0], vec![0, 1]],
        K + 1,
        WideAnfLimits::new(8, 256, 1024, 256, 1024),
    )
    .expect("dense");
    NativeAnfProgram::new(
        K,
        vec![
            NativeAnfOp::Wide(wide),
            NativeAnfOp::Wide(dense),
            NativeAnfOp::Truth2 {
                left: K + 1,
                right: 8,
                table: TruthTable2::new(11).expect("truth"),
            },
        ],
        K + 2,
        NativeProgramLimits {
            max_inputs: K,
            max_operations: 3,
            max_program_payload_bytes: 1 << 24,
            max_scratch_words: 1 << 20,
        },
    )
    .expect("program")
}
fn panel(blocks: usize, kind: &str) -> Vec<u64> {
    let mut state = 0x9b4e7a12;
    let mut data = Vec::with_capacity(K * blocks);
    for i in 0..blocks {
        let mut b = (0..K)
            .map(|_| match kind {
                "dense" => next(&mut state),
                "sparse" => next(&mut state) & next(&mut state) & next(&mut state),
                "mixed" if i % 2 == 1 => next(&mut state) & next(&mut state) & next(&mut state),
                _ => next(&mut state),
            })
            .collect::<Vec<_>>();
        if kind == "matched" {
            let a = 255u64.rotate_left((i % 64) as u32);
            b[0] = a;
            b[1] = if i % 2 == 0 { a } else { a.rotate_left(8) };
            for v in &mut b[2..6] {
                *v = if i % 2 == 0 { a } else { a.rotate_left(16) };
            }
        }
        data.extend(b);
    }
    data
}
fn q(mut x: Vec<u128>) -> (u128, u128) {
    x.sort_unstable();
    (x[x.len() / 2], x[(x.len() * 95).div_ceil(100) - 1])
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let blocks = std::env::args()
        .nth(1)
        .map(|v| v.parse::<usize>())
        .transpose()?
        .unwrap_or(256);
    if !(1..=4096).contains(&blocks) {
        return Err("blocks must be 1..=4096".into());
    }
    let n = fixture();
    let t = Instant::now();
    let plan = n.prepare_gpu_plan(NativeAnfGpuLimits {
        max_records: 16384,
        max_plan_bytes: 1 << 20,
        max_pruning_temp_bytes: 1 << 20,
        max_scratch_words: 1 << 20,
    })?;
    let compile_ns = t.elapsed().as_nanos();
    let t = Instant::now();
    let mut device = PortableGpu::open()?;
    let open_ns = t.elapsed().as_nanos();
    let t = Instant::now();
    let mut prepared = device.prepare_anf(
        &plan,
        PortableAnfLimits {
            max_blocks: blocks,
            max_device_payload_bytes: CAP,
            require_physical_adapter: true,
        },
    )?;
    let prepare_ns = t.elapsed().as_nanos();
    println!("ANF_GPU_V1,adapter={:?},blocks={blocks},compile_ns={compile_ns},open_ns={open_ns},prepare_ns={prepare_ns},device_logical_bytes={},physical_rss=UNMEASURED",prepared.identity(),prepared.device_payload_bytes());
    for kind in ["dense", "sparse", "mixed", "matched"] {
        let data = panel(blocks, kind);
        let order = (0..blocks)
            .filter(|i| i % 2 == 0)
            .chain((0..blocks).filter(|i| i % 2 == 1))
            .collect::<Vec<_>>();
        for policy in [
            WideAnfPruningPolicy::Unconditional,
            WideAnfPruningPolicy::ZeroSubtree,
            WideAnfPruningPolicy::Adaptive,
        ] {
            let native = n.prepare(policy, 1 << 20)?;
            let mut scratch = vec![0; n.scratch_words()];
            let mut cpu_times = Vec::with_capacity(REPEATS);
            let mut expected = Vec::with_capacity(blocks);
            for i in 0..REPEATS {
                expected.clear();
                let start = Instant::now();
                for x in data.chunks_exact(K) {
                    expected.push(native.evaluate_lanes(x, &mut scratch)?);
                }
                std::hint::black_box(&expected);
                cpu_times.push(start.elapsed().as_nanos());
                assert_eq!(expected.len(), blocks, "CPU {i}");
            }
            let (cpu50, cpu95) = q(cpu_times);
            let modes: &[bool] = if kind == "matched" {
                &[false, true]
            } else {
                &[false]
            };
            for &grouped in modes {
                let mut timings = Vec::with_capacity(REPEATS);
                let mut skipped = 0u64;
                let mut pruned = 0u64;
                let mut sampled = 0u64;
                let mut first_ns = 0u128;
                for rep in 0..=REPEATS {
                    let start = Instant::now();
                    let reordered = grouped.then(|| {
                        order
                            .iter()
                            .flat_map(|&i| data[i * K..(i + 1) * K].iter().copied())
                            .collect::<Vec<_>>()
                    });
                    let got = prepared.execute(reordered.as_deref().unwrap_or(&data), policy)?;
                    let ordered = if grouped {
                        let mut v = vec![got[0]; blocks];
                        for (i, &id) in order.iter().enumerate() {
                            v[id] = got[i];
                        }
                        v
                    } else {
                        got
                    };
                    let elapsed = start.elapsed().as_nanos();
                    if rep == 0 {
                        first_ns = elapsed;
                    } else {
                        timings.push(elapsed);
                    }
                    skipped = 0;
                    pruned = 0;
                    sampled = 0;
                    for (a, b) in ordered.iter().zip(&expected) {
                        assert_eq!(a.output, b.output);
                        assert_eq!(a.truth2_nodes as usize, b.truth2_nodes);
                        assert_eq!(a.wide_nodes as usize, b.wide_nodes);
                        assert_eq!(a.pruned_wide_nodes as usize, b.pruned_wide_nodes);
                        assert_eq!(a.skipped_prefix_nodes as usize, b.skipped_prefix_nodes);
                        assert_eq!(a.sampled_ands as usize, b.sampled_ands);
                        skipped += u64::from(a.skipped_prefix_nodes);
                        pruned += u64::from(a.pruned_wide_nodes);
                        sampled += u64::from(a.sampled_ands);
                    }
                }
                let (gpu50, gpu95) = q(timings);
                println!("ANF_GPU_PANEL_V1,kind={kind},policy={policy:?},grouped={grouped},blocks={blocks},cpu_p50_ns={cpu50},cpu_p95_ns={cpu95},gpu_first_ns={first_ns},gpu_p50_ns={gpu50},gpu_p95_ns={gpu95},logical_bit_decisions={},pruned={pruned},skipped={skipped},sampled_ands={sampled},parity=EXACT",blocks*64);
            }
        }
    }
    println!("ANF_GPU_V1_COMPLETE=true");
    Ok(())
}

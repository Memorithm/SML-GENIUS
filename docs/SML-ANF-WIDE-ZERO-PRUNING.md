# WIDE-ZERO-01 — opt-in exact zero-subtree evaluation

Reference: main `32e051a593abe1780e1f8758b1cd3b55c366506d`.
Entry points: `WideAnfGate::prepare_pruning`,
`WideAnfNetwork::prepare_pruned_network`; the existing evaluator and
checkpoint representations remain unchanged. No default activation.

The native sparse ANF builds a canonical lexically ordered prefix tree.
If a prefix AND word is zero, every descendant is zero across its 64 lanes.
The prepared plan verifies preorder contiguity and can jump to the end of
that subtree; terminals are XORed only when visited. This is exact
arithmetic, not a learned router or a deletion of dormant experts.
A plan borrows the actual gate, eliminating cross-gate reuse errors.
The opt-in network runs the same state/readout transition as the reference.
The adaptive mode samples up to 16 depth-three prefixes, uniformly spaced
in the fixed preorder; for sparse backends with at least 256 nodes and four
probes, at least half the probes must be zero to use subtree skipping.
Otherwise use the original evaluator. This is an explicit heuristic,
not an optimal policy or a guarantee of speed.

The extra logical payload is bounded separately (end indexes, terminal
flags and sampled triples); excludes allocator metadata and network
plan headers. Count prefix ANDs, skipped nodes and sample ANDs separately.
The original scratch capacity is unchanged. No per-lane allocation.
This does not qualify SIMD/SIMT GPUs. Warp divergence can make a CPU
policy inappropriate; a device-specialized selection and matched
GPU measurement are separate gates.

## Local synthetic control (24 December 2026)

Rust 1.89, standalone compilation of the exact native module plus its
unchanged dependencies, three additional native-module tests; 10/10
module tests passed, including poisoned scratch, constants, varied widths,
reversed wiring, source/scratch/budget rejection and actual recurrent
OFF/ON over 513 steps. This is not a full workspace gate.

A fresh seeded CPU experiment with 1,024 terms per gate, 256/1,024
inputs, six distributions and 1,024 packed batches each: 786,432
Boolean lane decisions identical to the native reference. Native prefix
nodes 4,829 / 5,085. Extra logical plan payload 43,845 / 46,149 bytes.
In the mixed half/eighth cohort adaptive selected precisely 512 of
1,024 batches for pruning, skipped ~48% prefix nodes. On half-density
uniform input it selected no pruning; on eighth-density uniform input
it chose all batches, skipped ~97%. Quarter-density selected 185/197
of 1,024, dense input selected none. Fixed forced pruning slowed
half-density to 0.44x; adaptive CPU timing was approximately reference.
Eighth-density measured 8.4–9.1x and mixed 1.77–1.84x, on isolated local
CPU with five alternating-order measurements, medians. These figures
are prototype fixture measurements, not real model or GPU timings.
The test records negative conditions and extra logical plan bytes.

Reproduce: `cargo run --locked --release -p sml-core --example sml_wide_pruning_bench`.
Run all project gates and independent held-out distributions before
considering promotion. No claims about language comprehension or
production inference. GPU comparison should use the same gate, masks,
batch size, outputs, resident input/model data and end-to-end transfer
costs; report p50/p95, throughput and memory.

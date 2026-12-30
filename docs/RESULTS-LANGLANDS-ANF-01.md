# Langlands ANF 01 — result on Lean byte windows

30 December 2026. **Rejected for promotion** under the [frozen protocol](LANGLANDS-ANF-01.md).
The first two seeds improve 5 of 8 blocks each. Both miss the minimum of 6.
The learned order is available for explicit experiments only. The existing
training, inference defaults and weights are unchanged.

## Paired EVAL results

Each line scores the same 130,560 target bytes in eight 64-file blocks from
the Dedekind zeta route. Positive gain is original loss minus reordered loss.
SD is the sample standard deviation over the eight paired block differences.
Top-1 is the exact next-byte argmax over 256 candidates. Numbers on either side
of an arrow are original and reordered.

| Snapshot | Original bits/byte | SWAP bits/byte | Gain | Wins | SD | Top-1 % | Stored prefixes |
|---|---:|---:|---:|---:|---:|---:|---:|
| s0_f64 | 3.4560771 | 3.4556383 | +0.0004389 | 5/8 | 0.001724 | 37.9825 → 38.0369 | 88534 → 87071 |
| s1_f64 | 3.4560771 | 3.4556383 | +0.0004389 | 5/8 | 0.001724 | 37.9825 → 38.0369 | 88534 → 87071 |
| s2_f64 | 3.4629754 | 3.4629071 | +0.0000683 | 5/8 | 0.001610 | 37.8983 → 37.9419 | 88416 → 86893 |
| s0_f0 | 3.4560771 | 3.4556383 | +0.0004389 | 5/8 | 0.001724 | 37.9825 → 38.0369 | 88534 → 87071 |

Witten–Bell order 4 scores **3.2123363 bits/byte** with **50.8961%**
top-1 and 108,026 stored context/follower pairs. It wins on both quality
measures. Its entries have a different representation. RNN comparison remains
inconclusive. These experiments measure byte prediction on Lean, without a
theorem-proving or general-language benchmark.

The 64-free-gate seeds have respectively 0, 0 and 1 direct free-gate inputs
in their eight readouts. Seeds 0 and 1 produced identical readout specs and
count tables in a TRAIN replay. Their scores and the zero-free-gate control
coincide. Treating the seeds as independent repetitions would overstate the
evidence. The result gives no basis to increase the gate budget.

## Cost and controls

Linux x86_64, shared CPU reporting AMD EPYC 9V74, Rust 1.89.0 release build.
Times are milliseconds for one local run. The two values per column follow
original / reordered order. Scoring includes exact argmax. Both arms share
the dense fit. SWAP adds the reordering time to its own sparse fit.

| Snapshot | Dense KT bits/byte | Dense top-1 % | Swaps | Common fit | Reorder | Sparse fits | EVAL scores |
|---|---:|---:|---:|---:|---:|---:|---:|
| s0_f64 | 3.504077 | 38.2521 | 40 | 4780.513 | 85.638 | 553.124 / 485.383 | 65694.252 / 52382.487 |
| s1_f64 | 3.504077 | 38.2521 | 40 | 5852.569 | 94.288 | 687.796 / 806.428 | 69480.764 / 40102.069 |
| s2_f64 | 3.511373 | 38.1595 | 44 | 3712.804 | 83.395 | 509.061 / 990.114 | 54608.068 / 80050.043 |
| s0_f0 | 3.504077 | 38.2521 | 40 | 2264.657 | 83.191 | 535.148 / 1678.488 | 77333.659 / 113003.708 |

The process peaked at 76204 KiB RSS with multiple models and data
resident. This is a joint peak. Fewer stored contexts do not establish a
physical memory saving. Concurrent compilation varied the CPU load, so these
single-pass times cannot establish a speed advantage. See the [complete
block-level TSV](research/LANGLANDS-ANF-01.tsv) for ordering and timings.
Lines beginning with `#` contain metadata. The dense fit is in `#fit`, so zero
in the dense rows means no *additional* fit.

The dense scores match exactly before and after the permutation on all 32
paired blocks. A separate TRAIN/VAL audit reproduced the count tables from
the frozen trajectories and verified the address map over 323,584 bins per
snapshot, including unseen bins. All eight heads changed order in each run.
The main runs read 534 input bits per token and the history-only run reads
150, unchanged within each pair. The readout still uses floating-point
interpolation and logarithms.

## Provenance and replay

SML base [0716e006](https://github.com/Memorithm/SML-GENIUS/commit/0716e0068d377a0195109789038cb0e265e5a959).
The source archive, license, local permutation definition, split hashes and
decision criteria are pinned in the protocol. A separate overlap check took
all within-window substrings at each length and tested membership in the set
of TRAIN substrings. Six EVAL windows shared a 32-byte substring and none
shared a 64-byte substring. Shorter syntax recurs across both routes.

Run from the root of SML-GENIUS with Python 3, Git and Rust 1.89.0. The output
directory must be new. No Lean compilation or remote machines are needed.

```bash
work=$(mktemp -d)
git clone --no-checkout https://github.com/constantterm/gln.git "$work/gln"
git -C "$work/gln" reset --soft 9924a353b78b2920c20fdf585ae0e302d6206451
python3 scripts/langlands_anf_windows.py "$work/gln" "$work/windows"
cargo run --release --locked -p sml-core --example langlands_anf -- "$work/windows" --audit
cargo run --release --locked -p sml-core --example langlands_anf -- "$work/windows"
```

The audit is a separate verification mode added after the scoring client.
It exits before opening EVAL. To reproduce the model intervention in Rust,
clone the TRAIN snapshot, call
`sml_core::anf_sparse_byte::reorder_for_sparse_backoff(&mut candidate)?`,
then call `SparseByteReadouts::fit(&candidate, &train)?` before evaluation.
Always use the same wiring for fit and prediction. To roll back, keep the
original model and its own readout together.

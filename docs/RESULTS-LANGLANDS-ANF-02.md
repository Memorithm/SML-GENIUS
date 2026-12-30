# Langlands ANF 02 — CPU inference result

30 December 2026. **Passed the [component performance gate](LANGLANDS-ANF-02.md).**
The fixed-alpha trie took less time on 6/6 paired runs. The median of
the six ratios (reference time divided by compiled time) was **8.38×**.
This is a time measurement of `SparseByteReadouts::evaluate` with exact
256-way argmax, including the recurrent trajectory. It excludes training
and one-time compilation. No quality change is intended or observed.

## Equality and budget

- Every one of the 323,584 possible binary readout addresses gave
  the same f64 probability bits, including unobserved addresses.
- All runs on 16,320 VAL targets matched the reference bit for bit
  (3.174048417130 bits/byte and 40.759803922% exact top-1).
- There were 88,534 observed prefix contexts before and after compilation.
  Each compiled node holds two 32-bit child offsets and an f64 probability.
  Live node payload was 1,416,544 bytes (1.351 MiB). The benchmark held both
  readers, the model and the data in memory. Whole-process peak RSS was
  20,904 KiB. Payload excludes vector headers, allocator overhead and slack.
  No claim of lower total memory use follows from these numbers.
- Fixed-alpha compilation took 12.313 ms. The caller supplies a total node
  cap. Insufficient budget or invalid alpha returns an error. Recompile after
  changing alpha or refitting counts. Keep each table with its original wiring.

## Paired timings

Linux x86_64, shared CPU reporting AMD EPYC 9V74, Rust 1.89.0 release build,
one untimed pass per reader, alternating execution order. Other compilation
work shared the host. A is the original lookup and B the compiled lookup.
Use the paired ratios for this experiment only. End-to-end model and
production latency were not measured.

| Pair | Order | A (ms) | B (ms) | A/B |
|---:|:---:|---:|---:|---:|
| 1 | AB | 12565.225 | 2163.965 | 5.81× |
| 2 | BA | 10968.339 | 3107.389 | 3.53× |
| 3 | AB | 17708.018 | 968.385 | 18.29× |
| 4 | BA | 15532.053 | 712.325 | 21.80× |
| 5 | AB | 10844.094 | 2532.374 | 4.28× |
| 6 | BA | 10665.885 | 973.655 | 10.95× |

The separate medians were 11766.782 and 1568.810 ms. The median paired ratio
uses the middle two of the six sorted individual ratios. See [measurements
and exact configuration](research/LANGLANDS-ANF-02.tsv).

## Second run after compilation stopped

To check the effect of contention, the same release executable ran six
additional pairs after both local builds stopped. These [separate replay
measurements](research/LANGLANDS-ANF-02-REPLAY.tsv) do not replace the first
run. The replay used a directory containing only TRAIN and VAL.

All 323,584 binary probabilities matched exactly again. The compiled reader
won 6/6 pairs. Median paired speed ratio **6.61×**, range 4.70–7.64×.
The separate medians for 16,320 targets were **4,483.66 ms** and **686.21 ms**.
The ratio of those medians differs from the median of the paired ratios.
One-time preparation took 19.02 ms and process peak RSS was 20,700 KiB.
The variation between runs cautions against extrapolating either ratio to
other machines, datasets or the full model.

## Reproduce

Base [0716e006](https://github.com/Memorithm/SML-GENIUS/commit/0716e0068d377a0195109789038cb0e265e5a959).
Use the source revision and window builder from [Langlands ANF 01](LANGLANDS-ANF-01.md)
with the instructions in [its replay section](RESULTS-LANGLANDS-ANF-01.md#provenance-and-replay).
Only `train.bin` and `val.bin` are read. The benchmark checks sizes and SHA-256
before scoring. The order of the fitted inputs is the original one, with no
SWAP or other change in the training objective. EVAL is never accessed.

```bash
cargo run --release --locked -p sml-core --example langlands_anf_speed -- "$work/windows"
```

The [executable comparison](../crates/sml-core/examples/langlands_anf_speed.rs)
is also a use example. After fitting `sparse` with the original TRAIN data,
enable the alternative predictor explicitly.

```rust
let compiled = sparse.compile_with_alpha(4.0, 100_000)?;
let metrics = compiled.evaluate(&model, &val, true)?;
```

To roll back, call `sparse.evaluate(&model, &val, true)?`. The existing default
remains available and no trained weights or raw excerpts are distributed.

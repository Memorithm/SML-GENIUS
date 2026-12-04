# SML-BCD/32 — temporal checkpoints for selective causal queries

BCD-31 source-index lookup improved repeated queries, but a narrow depth
window still required reading every run of the selected source. This
phase introduces an explicit TemporalIndex over immutable BCD1/BCD2
bytes, with a fixed 16-cycle stride (not a calibrated optimum).

Construction validates the complete report through the shared parser.
Each present source gets ceil(horizon/16) checkpoints. Each checkpoint
contains the byte offset and original depth of the run covering the
block's first cycle (1,17,33,...). A run crossing several blocks may
supply several identical checkpoints. Source order is preserved via
a separate group-offset table. No checkpoint is exposed before complete
validation, including the suffix. Immutable borrowing excludes mutation
of the backing bytes during queries.

The query locates the checkpoint for its first depth in constant time,
reads from the genuine run boundary, and stops after the run covering
its last depth. The original horizon still bounds decoded run lengths.
The shared summary accumulator clips each run to the requested interval,
so partial runs and windows crossing checkpoint boundaries remain exact.
No per-cycle decompression, no change to the wire format, no inference
of causal mechanisms from temporal correlation.

The retained table cost is 3072 bytes plus 8 bytes per checkpoint at
the requested Vec capacity, excluding object metadata and borrowed
bytes. At the maximum structural dimensions the requested capacity is
131072 checkpoint bytes plus 3072 table bytes; the logical budget may
restrict admissible dimensions further. The index_bytes method reports
actual retained vector capacity. BCD-31 remains available with a smaller
2048-byte offset table. This is a memory/time trade-off, not a universal
replacement.

Tests compare all contiguous windows of a mixed 70-cycle report in
both formats with non-monotonic source order and long runs spanning
several checkpoints. Also test maximum horizon, singleton reports,
missing sources, invalid intervals and malformed suffixes.

Hosted qualification: 432 configurations, seven paired trials each
(3024 pairs). Widths 32/128/256, horizons 16/128/512, sources 1/16,
four controlled report patterns, BCD1/BCD2, 1/8/32 queries per group.
Mostly four-cycle windows in the latter half, every fourth query
whole horizon. Both arms build their own index; report construction
and query times separately, cold and warm ratios, actual retained
table capacity and checkpoint counts. Compare both against independent
aggregation of the original report on every trial. No speed threshold.
The workload is controlled synthetic report data, not SML inference.

Run:
    cargo test --locked -p sml-core --lib boolean_causal_compact
    cargo run --locked --release -p sml-core --example boolean_causal_temporal_index

No production default or physical target-host change. Associative
coordinate-to-source lookup remains a separate next phase. Any SBG/MOR
integration requires its own parity and physical resource qualification.

## Observed result

Hosted run 47304957172, job 144945493544: 432 cases, 3024 pairs,
exact summary parity. At 1/8/32 queries cold wins 27/46/90 of 144;
warm wins 112/132/128. Ratio of summed cold medians 0.68072/1.05920/
1.15510. No universal crossover; retain smaller source-only index.
Combined RSS 21372 KiB. 68 focused tests passed in job 144945494411;
rustfmt corrected. Controlled synthetic query timings only.

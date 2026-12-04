# SML-BCD/31 — validated immutable source index

BCD-30 showed that selective scanning avoids full report reconstruction.
BCD-31 removes repeated scans of unrelated sources for queries sharing
the same encoded report.

SourceIndex::new borrows the exact immutable BCD1 or BCD2 byte slice.
It walks the complete stream through the shared parser, validating
header, logical budget, source uniqueness, all runs, coordinates,
padding and end-of-stream. Only after successful full validation is
the index returned. It stores two u32 offset arrays of 256 entries
each (2048 bytes total, excluding metadata and the borrowed input).
The existing maximum encoded length fits in u32. Zero start marks
a missing source. Offsets bound the run payload, excluding the source
byte. Safe Rust's immutable borrow prevents mutation of the backing
bytes while the index remains usable.

Each query selects one source in constant-time offset lookup, then
scans that source's run sequence. The same run parser and summary
accumulator are used by indexed and linear queries. All coordinate
counts and first/last depths, state and readout counts, and peak
changed-coordinate counts remain exact. The index is not a per-depth
random-access structure: each query still walks that source's runs.
There is no full decoded report, trajectory cache or new wire format.
Missing sources and invalid depth intervals are refused.

Tests cover non-monotonic source order, both formats, all contiguous
windows of a mixed report, missing/out-of-range sources, invalid
windows, every truncation of the fixture and trailing bytes.

Hosted qualification replays the 48 controlled BCD-27 report cases,
two formats and groups of 1, 8 or 32 queries. Queries vary sources
and alternate whole horizon and four-cycle windows. Seven paired
trials per configuration: 288 cases, 2016 pairs. No fixed
query-throughput claim; report the actual group timings. Compare
linear full-stream selective summaries against indexed summaries
and independent aggregation of the original report. Record build
time and query time separately, cold time including one construction
per group, warm time excluding construction, and paired speedups.
Verify 2048-byte offset tables and complete source payload coverage.
No speed threshold in CI. Combined process RSS is not per-arm memory.

Run:
    cargo test --locked -p sml-core --lib boolean_causal_compact
    cargo run --locked --release -p sml-core --example boolean_causal_indexed

No production default or physical target-host change. Future work
should use the observed cold/warm crossover before adding finer
depth indexing, and qualify memory-associative integration separately.

## Observed result

Hosted run 47300118879, job 144929267276: 288 cases, 2016 paired
trials, exact summary parity. For 1/8/32 queries, cold wins were
14/57/88 of 96 cases, warm wins 91/91/91. Ratio of summed cold
medians 0.98824/1.51783/1.51505 respectively. No universal crossover;
linear remains useful for single queries. Combined RSS 8464 KiB.
66 focused tests passed in job 144929266229; rustfmt corrected.

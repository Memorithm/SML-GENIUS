# SML-BCD/30 — selective causal report reader

BCD-29 eliminated expansion relative to its declared raw comparator.
BCD-30 makes both BCD1 and BCD2 queryable without materializing the
entire decoded report.

CompactReport::summarize_source and summarize_bytes accept a source
coordinate and inclusive one-based depth interval. Return the number
of cycles with state changes and readout changes, first/last cycle
with either effect, maximum simultaneous affected coordinates, and
sorted affected coordinates with each one's count and first/last
depth. Counts represent changed cycles, not contiguous duration.
Empty steps are not evidence of permanent extinction or cancellation
between paths; these summaries alone cannot identify mechanisms.

Both full decoding and selective reading share the same bounded
header and run parser. Sparse and bitmap payloads are borrowed;
all dimensions, budget, source uniqueness, coordinates, run bounds,
padding and end-of-stream checks are preserved. For a valid query
the complete stream is validated even after the requested source.
Malformed unrelated suffixes cannot yield successful partial results.
No public callback can observe provisional summaries before validation.

Three fixed arrays bounded by MAX_STATE_BITS accumulate coordinates.
Each repeated run contributes its overlap with the requested interval,
without expansion into individual steps. The only variable-size
summary allocation is the returned coordinate list, bounded by width.
Time depends on encoded length and selected run contents; this is a
linear scan, not random access. No index or cache is required.

Tests compare all contiguous windows of a mixed sparse/dense/empty
12-cycle report at seven widths in both formats, and reject malformed
unselected suffixes and invalid queries. Full decoder tests remain.

Hosted timing uses the 48 controlled BCD-27 report cases, two formats,
two query windows (whole horizon and four middle cycles), seven paired
trials: 192 configurations and 1344 pairs. Compare full decode followed
by equivalent aggregation against the selective reader. Validate each
result against an independent aggregation of the original report.
Both arms include validation and summary construction, exclude
encoding and parity comparisons. Report wins and losses and process
RSS; RSS is combined, not a separate memory-arm measurement.

Run:
    cargo test --locked -p sml-core --lib boolean_causal_compact
    cargo run --locked --release -p sml-core --example boolean_causal_selective

No format change, no production routing or target-host dispatch.
The next phase can study a validated source-offset index for repeated
queries and direct BCD2 streaming, separately from this linear reader.

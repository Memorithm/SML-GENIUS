# SML-BCD/28 — direct compact intervention capture

BCD-27 reduced aggregate encoded size on controlled report fixtures,
but post-hoc compression still materialized the complete owned report.
BCD-28 shares the existing propagation kernel between two statically
dispatched capture implementations. The full report remains the default.

Direct capture stores current and previous 256-bit change maps per
active lane and its readout flag. It appends canonical BCD1 runs online,
extends identical runs in place and appends extinction as one run.
Completed lanes are concatenated in source order at each batch boundary.
No full per-step coordinate vectors or SourceEffect arrays are built
by direct capture. Final output and temporary per-lane byte vectors
still allocate. This is not a constant-memory or zero-copy codec.

PreparedHybrid::execute_compact and FrozenReference::execute_compact
are explicit opt-in APIs. Both validate the original logical budget
before touching scratch or constructing a report. Frozen references
retain the previous actual baseline-call accounting. The common
propagation logic, gate calls, frontier selection and work counters
remain unchanged. The full path also uses the shared kernel.

Tests compare exact canonical bytes, decoded reports, scalar oracle
and work counters across 1,8,63,64,65,128,256-bit networks, both
gather modes, fixed and unique-weighted frontier policies, multiple
batches, extinction, frozen references and budget rejection.

The hosted benchmark uses actual synthetic recurrent ANF trajectories:
64 configurations, seven paired trials each (448 pairs), alternating
order. Both arms share topology and warmed scratch; compare full
propagation plus encoding versus direct compact capture. Exact byte
equality and decoded scalar parity on every timed trial. Timing
includes fresh reference trajectory, report construction and encoding,
but excludes oracle and decoding.

Peak process RSS is measured in separate fresh processes on one
declared 256-bit, fan-in 8, 128-cycle, 128-source fixture, three runs
per arm with alternating order. No full decoding or oracle in the
isolated arms. Compare output files byte for byte and across repeats.
RSS includes executable, allocator, baseline, scratch, and output;
it is not a direct measurement of report heap allocation. No memory
or speed threshold in CI, no physical-host or production claim.

Run:
    cargo test --locked -p sml-core --lib boolean_causal_
    cargo run --locked --release -p sml-core --example boolean_causal_streaming

No change to the BCD1 external format. No new dependency. Cross-project
trace reuse requires separate qualification. Next: if direct capture
shows a useful memory advantage, study an adaptive raw-step escape
for alternating sparse data and a bounded streaming reader, without
changing the existing BCD1 decoding contract.

## Observed result

Hosted run 47241669067, job 144734115114: 64 cases, 448 paired trials,
complete canonical byte and scalar parity. Direct won 57 cases and
lost 7; paired median ratios 0.9527–3.2289. Ratio of summed case
medians 1.03978. Isolated full RSS 11736,11876,11692 KiB; direct
3424,3460,3292 KiB. Median reduction 70.82% on the declared fixture;
all six output files equal (318602 bytes). 61 focused tests passed
in job 144734115655; rustfmt corrections applied. Not model RSS.

# SML-BCD/24 — local ANF word gathering

BCD-23 measured useful amortization of immutable graph preparation.
This follow-up isolates another potential cost: reconstruction of the
full packed state before each state frontier and each affected readout.

PreparedHybrid::with_gather_mode selects Full or Local explicitly.
PreparedHybrid::new and the existing one-shot APIs still select Full.
Local reconstructs only a gate's wired inputs, in their original local
order, by broadcasting the reference bit and XORing its difference word.
The shared external input is broadcast unchanged. The native
evaluate_gathered kernel evaluates those words. All fan-in slots,
including functionally inactive ones, are gathered to preserve the
native gate ABI.

Local uses two difference buffers to keep the previous state immutable
until all affected state gates finish. Clear only the old active
coordinates and swap buffers and active lists. The readout sees the
new state. This preserves synchronous semantics, masked lanes, sorted
coordinates, extinction, budgets and all frontier policies. No
approximations or learned coefficient changes.

Gathered_words now counts reconstructed u64 values in either mode.
Local_gather_calls counts gate-local collections, zero for Full.
Neither count is a hardware instruction count. Local adds a W-word
difference buffer and another active list; repeated input collection
can be more expensive than one full gather on dense frontiers.

Tests cover state swaps and next-state readout (expected 20 versus 5
gathered words), and complete scalar parity at existing lane boundaries
for all frontier policies. No default change.

Paired hosted panel: 64 cases; widths 32,128,256; fan-in 3,8; horizons
4,24; source counts 1,16,64 subject to width; modular and dispersed
stride fixtures. Both arms use prepared fixed-sparse plans, identical
baseline semantics and complete reports. Seven paired repetitions per
case, alternating order; 448 pairs, 896 timed calls. Exclude preparation
and parity comparison, include per-execution allocation, evaluation and
report construction. Compare exact state/readout call counts and
gathered words. Publish per-case median timings, paired ratios, work
counters, host provenance and combined-process RSS. No timing pass
threshold; report losses as well as wins.

Reproduce:
    cargo test --locked -p sml-core --lib boolean_causal_sparse_packed
    cargo run --locked --release -p sml-core --example boolean_causal_local_gather

No target-host or model inference speed claim. Do not activate Local
automatically before fresh held-out and target-host measurement.
Potential next step: use measured collection costs and exact frontier
size to choose collection strategy, or investigate scratch reuse if
collection gains are limited. Cross-project reuse in synchronous
Boolean execution requires separate qualification.

## Observed result

Hosted run 47231802567, job 144700531409: 64 cases and 448 paired
trials with exact full-report parity. Local won 50 cases and lost 14;
paired median speedup ranged from 0.9619 to 1.1122. Only 32 cases
reconstructed fewer words locally. Thus gathered-word count alone
is not an adequate timing predictor. Combined process RSS 4316 KiB;
elapsed 0.91 s. 55 focused tests passed in job 144700530661, whose
remaining rustfmt failure was corrected. Full remains the default.

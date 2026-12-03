# SML-BCD/22 — deduplicated ANF-weighted frontier

BCD-21's weighted degree bound did not admit a global threshold.
The new opt-in policy unique_weighted counts each distinct affected
target once, using its ANF monomial slot count. Build the sparse
frontier while summing its unique weights; if the dense threshold is
reached, stop early, clear all partial marks and evaluate every state
gate. Otherwise reuse the already built frontier and sort it once.
No duplicate graph traversal for the unique sparse regime.

The threshold decision is exact relative to the union of functional
targets, not a measured runtime cost. Early termination establishes
only that the threshold was reached, not the complete unique cost.
Record unique weight lookups and duplicate target encounters; in
unique mode their sum equals actual edge visits. Old policy counters
and report semantics remain available. No state or lane mapping change.

A reconvergent test has two XOR gates reading the same two sources.
The repeated bound counts 16 slots versus a total of 12, whereas
the unique frontier contains 8 slots. At 100%, the former uses dense
and the latter sparse; exact full report parity is required. Across
two cycles the unique policy expects four state gate calls versus eight
for dense, excluding baseline/readout/setup. These are test expectations,
not measured physical performance. Tests also cover all existing lane
boundaries with unique thresholds 1, 50 and 100.

Matched fresh fixtures (seeds 7 and 17), 80 cases, 21 policies,
21 repetitions each: 35280 timed calls. Compare fixed sparse packed
(code 0), duplicated weighted thresholds 10..100, and unique weighted
thresholds 110..200 (subtract 100). The existing BCD-20 and BCD-21 CLI
modes are retained. The CSV adds unique_weight_lookups and
duplicate_targets. Validate exact scalar parity, balanced order,
counter identities and complete coverage. Use the same frozen
family-held-out 10% margin and fallback separately for both arms.

Reproduce:
    cargo test --locked -p sml-core --lib boolean_causal_sparse_packed
    cargo run --locked --release -p sml-core --example boolean_causal_thresholds -- --unique-comparison

This remains hosted synthetic qualification. No default activated,
no production change, no target-host dispatch. If no threshold
qualifies, prioritize eliminating graph construction and full-width
gather overhead over further global threshold sweeps. The unique
frontier design is reusable in synchronous Boolean scheduling,
but requires separate qualification there.

## Observed result

Hosted run 47229951369, job 144694101875: 80 cases, 35280 timed calls,
exact report parity. Neither weighted arm admitted any threshold in
any fold. Fixed sparse remains the fallback. Elapsed 13.27 s, combined
RSS 4092 KiB. 53 focused tests passed in job 144694090014; its remaining
formatting failure was corrected. Prioritize reusable graph preparation.

# SML-BCD/19 — dynamic sparse/dense frontier

Opt-in experimental mode in the BCD-16 sparse packed engine. Maintain
the same frozen scalar baseline and the same 64 intervention lanes
throughout each batch. Switch only at synchronous state boundaries.

For the current active set A of coordinates with nonzero difference
words, use the upper bound E = sum(outdegree(i), i in A), where degrees
come from reverse essential ANF adjacency. Compare E with ceil(W*p/100),
for an explicit policy percentage p in 1..=100. Stop degree summation
when the threshold is met. If met, evaluate all W state gates in
ascending order, without enumerating reverse edges or sorting targets.
Otherwise evaluate the deduplicated sparse frontier as in BCD-16.

The dense regime can evaluate gates unnecessarily but cannot skip an
affected gate. Both regimes consume the same frozen previous-state
words and reconstruct differences against the same next baseline.
Readout and extinction rules remain unchanged. Consequently switching
does not alter logical effects, lane mapping or logical budget. No
threshold is used to suppress nonzero differences.

Count degree lookups, sparse and dense batch steps, and mode switches
separately from existing actual edge visits and gate calls. Extinct
steps have neither regime; switches are counted only within a batch.
The original intervene_sparse_packed entry point retains its fixed
sparse policy. New intervene_dynamic requires an explicit valid policy.
The degree sum is a conservative structural bound, not a measured
causal density or a calibrated estimate of CPU time. No default
threshold is selected; 75% in transition fixtures is only a test value.

Tests cover switching in both directions, extinction, invalid policy,
and equality against the scalar oracle across lane boundaries and
topologies at thresholds 1, 50 and 100. No live routing change.
The complete report and original admission limit remain mandatory.

Reproduce: cargo test --locked -p sml-core --lib boolean_causal_sparse_packed

Next: preregister a threshold sweep using fresh topology instances,
measure selection overhead and elapsed time against fixed engines,
include hub degree duplication and heterogeneous gate costs. Hold out
topology families and physical hosts. Reuse the exact-boundary design
for synchronous Boolean parallelism after separate qualification.

Integration note: all 51 focused tests passed on job 144678972456
(run 47225609299); its remaining failure was rustfmt, now corrected.
The consolidated BCD-18–19 PR must pass protected-main CI before merge.

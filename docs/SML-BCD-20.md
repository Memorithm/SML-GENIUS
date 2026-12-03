# SML-BCD/20 — dynamic frontier threshold calibration

Evaluate fixed sparse packed (threshold 0, not a dynamic policy) and
dynamic frontier thresholds 10,20,...,100 percent. No default activated.
Four deterministic wiring families, two fresh seed values (3,11), widths
32 and 128, mixed per-gate fan-in 3 and 8, horizons 8 and 24, and source
counts 1,16,64 subject to width. 80 configurations; 11 policies and 11
repeats (9680 timed calls). Warm each policy once. Cyclic ordering places
each policy at every ordinal position once. Compare every full report to
the scalar oracle. Timings include graph construction, frontier decision
and report assembly, but not oracle comparison or fixture construction.

Record sparse/dense/extinct batch steps, switches, degree lookups, edge
visits, baseline and packed gate calls, gathered words, and changed
coordinates. These counters do not directly measure the time spent in
the decision alone. Measure that overhead separately before deployment.

Freeze one rule before the run: leave out an entire wiring family.
Choose a threshold only if its summed per-case median time is at most
90% of fixed sparse packed on EACH of the other three families. Minimize
the worst training-family ratio, breaking ties toward the smaller
threshold. If none qualifies, use fixed sparse packed. Report held-out
time and slower case count without retuning. This is a new workload
panel but related synthetic families on the same hosted environment,
not independent physical-host validation. Aggregate savings are not
application throughput. No timing-based pass threshold in CI.

Run:
    cargo build --locked --release -p sml-core --example boolean_causal_thresholds
    /usr/bin/time -v target/release/examples/boolean_causal_thresholds > bcd20.csv

Hosted workflow validates coverage, order, work counters and report
parity and publishes raw CSV, median table and resource/provenance
files. No target-host execution until protected main and RemoteOps
admission; no priority SML-TUTOR workload disruption.

Next: compare degree-bound policy with a cost-weighted frontier that
accounts for heterogeneous monomial counts and duplicate outgoing edges.
Use fresh held-out instances before any threshold change.

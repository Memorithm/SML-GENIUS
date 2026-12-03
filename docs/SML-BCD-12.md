# SML-BCD/12 — scalar/packed physical crossover panel

Run the actual BCD-3 and BCD-11 implementations in a single-threaded
release example. Four widths (16, 64, 128, 256), two fan-ins (3, 8),
two horizons (16, 64), source counts 1, 4, 16, 32, 63, 64, 128, 256
not exceeding width. 96 cases, seven timed pairs per case (672 rows).
Synthetic deterministic nonlinear wiring, fixed input and initial state.
One warmup pair per case. Alternate backend execution order by repeat,
starting with scalar. Compare complete reports on every pair; stop on
any discrepancy. Include output construction in timings, exclude fixture
creation, comparison, digest and printing. No tuning using TEST data.

Report width, fan-in, horizon, sources, repeat, first backend, individual
elapsed nanoseconds, logical and word gate counts, changed coordinate
count, and a deterministic diagnostic checksum. Summarize medians and
paired speed ratios separately per case; do not aggregate different
topologies into a universal threshold. Seven repeats quantify local
timing variation, not independent machine samples.

A hosted CI smoke runs the complete fixed panel in a bounded release
process and archives CSV, toolchain/CPU provenance and process resource
statistics. Hosted VM observations are not Dell or Thor qualification.
Maximum RSS is for the combined process, not per-backend memory.
No wall-time pass threshold; exact parity is mandatory.

For physical host evidence use RemoteOps, only approved SML main source,
explicit dispatch, shared resource admission, no displacement of the
priority tutor campaigns. No autonomous launch or production routing
change is authorized by this example.

Reproduce:
    cargo build --locked --release -p sml-core --example boolean_causal_physical
    /usr/bin/time -v target/release/examples/boolean_causal_physical > bcd12.csv

Next: determine the crossover with the actual measured cost, then test
different topologies, independent process RSS, CPU affinity and NUMA
profiles before enabling adaptive backend dispatch.

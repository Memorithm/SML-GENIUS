# SML-BCD/17 — four-backend physical comparison

Offline, single-threaded, fixed synthetic panel. Compare scalar, dense
packed, sparse scalar and sparse packed with identical full intervention
reports. Four wiring families (local, modular, dispersed stride, hub),
three widths (16, 64, 128), fan-in 3 and 8, horizons 8 and 32, source
counts 1, 4, 16, 63, 64, 128 not exceeding width. 224 configurations;
eight repetitions of each backend per configuration (7168 timed rows).
One warmup per backend. Four cyclic orders and their reversals balance
ordinal position (each backend occupies each position twice).

All backends must match the complete scalar oracle on every invocation.
Time includes the full backend call and construction of its report;
fixture construction, report comparison and CSV output are excluded.
Record scalar and word gate calls separately, reverse-edge visits,
copied coordinates or gathered words, and observed changed coordinates.
These work counters have different meanings; do not sum them into
CPU instructions or claim equivalent per-operation costs.

Report the observed density sum(|D_t|)/(W*H*S) as a retrospective
descriptor, not a feature available before running the intervention.
The median fastest backend is descriptive for each case; the panel
does not learn a dispatch threshold or establish out-of-family
generalization. The hosted runner smoke records CPU/toolchain
provenance, process RSS and full CSV; target-host measurements must
use RemoteOps after main admission. RSS is combined-process only.

Run:
    cargo build --locked --release -p sml-core --example boolean_causal_four_backends
    /usr/bin/time -v target/release/examples/boolean_causal_four_backends > bcd17.csv

The workflow checks complete case coverage, repeat/backend/position
balance, logical gate counts, density consistency and nonzero timings.
The Rust program enforces complete report parity, not merely a digest.
No timing-based CI pass threshold. No production dispatch or tutor
campaign change.

Next: evaluate a three-regime/four-engine dispatcher with pre-execution
features and a held-out family split, accounting for setup and dispatch
costs. Use an online per-depth policy only if switching semantics are
proved exact and measured overhead is justified. Physical runner
admission must not displace priority SML-TUTOR workloads.

## First hosted observation

Run 47221244470, job 144663749940, completed on December 3, 2026.
All 224 configurations and 7168 timed calls passed exact report parity.
Median-time winners: dense packed 132, hybrid 80, sparse 12, scalar 0.
Hybrid led 68 of 122 cases with observed density from 1% to below 10%;
dense packed led 84 of 102 cases at or above 10%. These density strata
are retrospective, not a pre-execution selection rule. Maximum observed
median-time ratio against scalar: 37.86 (modular, W=128, fan-in=8,
H=32, S=128). Maximum hybrid/packed speedup: 3.55 (modular, W=128,
fan-in=3, H=32, S=128). Combined process peak RSS 5464 KiB; elapsed
25.39 seconds. No independent host or held-out-family validation yet.

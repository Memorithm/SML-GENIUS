# SML-BCD/23 — reusable immutable topology preparation

Three threshold studies (BCD-20..22) failed the declared admission
margin. Rather than introduce another crossover threshold, separate
graph preparation from execution of repeated intervention panels.

PreparedHybrid<'a> borrows the exact immutable LocalAnfNetwork. It
constructs reverse essential adjacency and functional readout support
once and precomputes weights only for the chosen weighted policy.
The policy is immutable for the plan's lifetime; the unique policy
does not allocate the unused outgoing weight vector. Each execute
validates its own logical budget and computes a fresh baseline,
scratch space and complete intervention report. No trajectory or
mutable scratch cache is shared across calls. No hashing or equality
scan is needed to detect a stale network: safe Rust's borrow rules
prohibit mutation while the borrowed plan is still in use. A
compile-fail doctest exercises this property.

Existing one-shot APIs still validate before preparing and execute
the same kernel. Repeated-plan tests check complete reports and work
counters against one-shot and scalar oracles, varying initial state
and source lists, all policy types, invalid budgets and reconstruction
after learning modifies a coefficient.

Fixed repeated-panel experiment: 32 cases, seven paired trials per
case, eight different contexts per trial, alternating order. Widths
32/128, fan-in 3/8, horizon 4/16, source counts 1/16, fixed sparse and
explicit unique-weighted 50% policy. No threshold calibration or
default activation. Measure one-shot aggregate time, separate single
preparation, and eight executions with that plan. Include preparation
once in the cold comparison. Report median paired ratios, full parity
with scalar, and process RSS. There are 224 paired trials and 3584
timed panel executions across both arms, excluding warmup and oracle.
The benchmark does not include destruction of the prepared plan in
the measured total and retains both report sets for comparison.
No latency, throughput or memory conclusion beyond this synthetic
hosted workload is justified.

Run:
    cargo test --locked -p sml-core --doc PreparedHybrid
    cargo run --locked --release -p sml-core --example boolean_causal_prepared

Next: quantify setup amortization, then investigate local gate input
gathering instead of full-width gathering, with matched parity and
physical measurement. The immutable preparation API may also benefit
synchronous Boolean scheduling; no changes there until its own
qualification. Target-host execution still requires RemoteOps
admission and must not displace priority SML-TUTOR work.

## Observed result

Hosted run 47230646526, job 144696512344: all 32 cases and 224
paired trials passed complete parity, and the compile-fail doctest
passed. Median paired cold speedup (including one preparation) was
above 1 in every case, ranging from 1.0221 to 2.6119. Maximum at
width 128, fan-in 3, horizon 4, one source, unique50. For fixed
sparse the ratio of summed case medians was 1.0902; unique50 1.0845.
These are descriptive hosted synthetic results, not inference
throughput. Combined RSS 3532 KiB. 54 focused tests passed in job
144696511191; rustfmt corrections applied.

Integration note: BCD-22 and BCD-23 are consolidated in #1151.
Required protected-main checks must pass before automatic squash merge.

# SML-BCD/26 — frozen reference reuse

BCD-25 scratch reuse gave only a small aggregate timing advantage.
This phase targets repeated reference evaluation instead. Freeze a
reference for the exact prepared network, initial state and future
input sequence. FrozenReference borrows its immutable PreparedHybrid
and owns the reference states, outputs and input sequence. Caller
mutation of original context buffers cannot change this reference.
Intervention source sets alone vary; a new initial state or input
sequence requires a new frozen reference. No trajectory matching by
hash, approximation or stale network reuse.

The context is validated before preparation using the bounds of a
one-source panel. Preparation performs only the scalar reference
trajectory. Every execution independently validates its actual source
list and original logical budget, including the logical baseline
charge. It reuses the same exact intervention kernel and scratch API.
The logical report retains its original gate_evaluations semantics.
Actual baseline_gate_calls is zero in frozen execution; the reference
exposes preparation_gate_calls separately. Retained logical_entries
counts Boolean state, input and output entries, not allocated bytes.

Tests check both gather modes, partial batches, source order,
independence from caller-buffer changes, full scalar parity, logical
budget refusal and context shape rejection. Existing APIs still
recompute a reference per execution.

Matched hosted benchmark: 32 cases, eight distinct source lists per
trial with the SAME initial state and input sequence, seven paired
repetitions, alternating order. 224 paired trials / 3584 timed panel
executions. Both arms share topology preparation and use warmed
scratch. The frozen arm includes one reference construction and its
destruction in each timed group. Compare exact owned reports and all
work counters except actual baseline calls. Reference preparation
saves 7*H*(W+1) scalar gate calls per eight-panel trial by construction.
This is a work count, not a measured acceleration. The timing includes
report construction and per-execution admission. No claim for contexts
whose initial states or input sequences vary.

Run:
    cargo test --locked -p sml-core --lib boolean_causal_sparse_packed
    cargo run --locked --release -p sml-core --example boolean_causal_frozen

No dependency or production routing change; no target-host dispatch.
Compact lossless intervention reports remain a separate future phase.

## Observed result

Hosted run 47234137864, job 144708639549: 32 cases, 224 paired trials,
complete parity; all 32 cases faster with frozen reference. Paired
median ratios 1.1290–5.4323. Ratio of summed case medians: Full 1.88025,
Local 1.92922. Combined process RSS 3600 KiB, elapsed 0.65 s.
57 focused tests passed in job 144708639189; rustfmt corrections applied.
These are same-context hosted synthetic timings, not model throughput.

Integration note: BCD-24–26 are consolidated in #1154. Required
protected-main checks must pass before automatic squash merge.

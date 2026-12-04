# SML-BCD/25 — reusable intervention scratch

BCD-24 local gathering won 50 of 64 hosted cases but lost 14; Full
remains the default. This phase isolates repeated scratch allocation
from topology preparation and gather policy.

HybridWorkspace owns eight temporary vectors: full words, next
differences, next active coordinates, monomial products, current
differences, current active coordinates, affected targets and marks.
PreparedHybrid::execute_reusing admits each panel through the existing
logical validator before touching the supplied mutable workspace.
The workspace is resized and reset to the admitted network's dimensions
and mode. No coefficients, graph, previous baseline or report are cached.
The products and full input words are overwritten by the existing
native evaluation and gathering routines before use. Local double
buffer semantics remain unchanged.

The workspace can be shared sequentially across different prepared
plans, widths and modes. Exclusive mutable borrowing prevents concurrent
reuse of the same workspace. Reports own all their contents; a later
call cannot mutate earlier reports. Existing APIs create fresh scratch
and retain the same default gather mode. Capacity is retained until
workspace destruction; capacities are reported in elements, not bytes.
Baseline trajectories and owned reports still allocate per execution.
This is not a zero-allocation implementation.

Tests compare complete reports and counters against fresh execution
and the scalar oracle across widths 65,1,128,8,65 and both modes,
including partial batches, changing horizons and sources, retained
report independence and budget rejection without capacity changes.

Matched warm reuse benchmark: 32 cases, widths 32/128, fan-in 3/8,
horizons 4/16, source counts 1/16, Full and Local. Eight contexts per
trial, seven alternating-order paired trials per case. 224 paired
trials and 3584 timed panel executions. Prepare the same topology
before both arms. Warm both arms and retain the reused scratch across
trials; verify capacity stability, equality of all reports and scalar
parity. Timing includes execution, baseline, scratch reset and
report construction; excludes topology preparation, workspace warmup,
parity comparison and final destruction of retained scratch. Report
losses, wins and per-case ratios. Combined process RSS is not separate
arm memory. No timing threshold in CI.

Run:
    cargo test --locked -p sml-core --lib boolean_causal_sparse_packed
    cargo run --locked --release -p sml-core --example boolean_causal_workspace

No new dependency, no production activation, no target-host dispatch.
The next step should be driven by measured allocation and timing
evidence: reusable baseline storage or compact report assembly only
with independent exactness qualification. Reuse in other synchronous
Boolean engines requires separate tests.

## Observed result

Hosted run 47233366864, job 144705953216: 32 cases, 224 paired trials,
complete parity and stable scratch capacity. Reuse won 20 and lost 12;
paired median speedups 0.9757–1.2225. Ratio of summed case medians:
Full 1.00328, Local 1.00165. Combined process RSS 3388 KiB. No strong
aggregate timing benefit. 56 focused tests passed in job 144705953245;
rustfmt corrections applied. Retain the opt-in workspace API.

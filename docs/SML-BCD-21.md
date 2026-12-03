# SML-BCD/21 — ANF-slot weighted frontier

The BCD-20 degree-only sweep did not admit any global threshold at the
declared margin. Preserve fixed sparse packed as the fallback.

Native evaluate_lanes scans the full local monomial slot space, even
when coefficients are zero. Assign each state gate j the structural
weight w_j = 2^(fan_in_j). Precompute W_total = sum_j w_j and the sum of
target weights for each source coordinate in the reverse essential graph.
For the active difference set A, switch to dense when

    sum_{i in A} sum_{j in reverse[i]} w_j >= ceil(p * W_total / 100).

The sum deliberately counts repeated targets. It is an upper bound on
the weight of unique affected targets, not measured time. The comparison
can overestimate work in reconvergent graphs. It does not account for
readout, locality, coefficient branches, or report assembly. The
weighted precomputation is performed only for the explicit weighted
policy. Existing fixed and degree-only policies remain available.

Both regimes preserve identical logical results. Test a mixed network
where one 256-slot gate and seven two-slot gates give opposite regime
decisions under degree and weighted policies at 50%, and test weighted
parity at 1, 50 and 100 percent across lane boundaries.

Matched comparison on fresh deterministic seed values 5 and 13:
80 configurations, 21 policies (fixed, ten degree, ten weighted), 21
repeats per policy, 35280 timed calls. Each policy occupies each order
position once. Full scalar report equality on every warmup and timed
call. In the CSV policy column, 0 denotes fixed sparse packed, 10..100
degree thresholds, 110..200 weighted thresholds minus 100. The original
BCD-20 default CLI and its policy grid are unchanged.

Apply the same conservative family-held-out rule separately to each
policy arm, with fixed sparse as common fallback. Select only if each
of three training families shows >=10% saving in summed medians;
minimize worst training-family ratio, then smaller threshold. Record
all held-out results including failures. No tuning after collection.

Reproduce:
    cargo test --locked -p sml-core --lib boolean_causal_sparse_packed
    cargo run --locked --release -p sml-core --example boolean_causal_thresholds -- --weighted-comparison

Hosted evidence is not target-host qualification. No production policy
activation, no measured speed claim before execution. If weighting does
not pass, retain fixed sparse and investigate exact deduplicated
frontier costs, topology caching and report assembly separately.

## Observed result

Hosted run 47228373518, job 144688583906: 80 cases, 35280 timed calls,
exact report parity. Neither arm admitted any threshold in any fold.
Fixed sparse remains the fallback. Elapsed 12.07 s, combined RSS
3752 KiB. 52 focused tests passed in job 144688582871; its formatting
failure was corrected. No generalization or physical-host claim.

Integration: BCD-20 and BCD-21 are consolidated in #1149. Required
protected-main checks must pass before automatic squash merge.

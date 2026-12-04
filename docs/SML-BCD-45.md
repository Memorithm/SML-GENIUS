# SML-BCD/45 — differential batch qualification

Compare independent first- and second-order temporal ANF queries against
the shared BCD-43/44 kernels on the same already-built inverse index.
Both arms return identical per-derivative SourceHit summaries. The
first-order shared arm includes the cost of transposing its dense
signatures to summaries; the second-order arm includes regrouping sparse
upper-triangle summaries. Independent derivative preparation is outside
timing, deliberately favoring the repeated-query comparator. Index
construction and report encoding are excluded from both arms.

Frozen panel: 4/8/16 atoms, 16/128 depths, 1/8 sources, sparse/dense
changing and dense stationary coordinate patterns, quadratic-chain and
nested high-degree polynomial families, both BCD codecs, full admitted
window or four late anchors, first and second orders. This gives
576 cases and 1728 paired trials. Three trials per case alternate
the arm executed first (independent/shared/independent).
Before and after timing each result is compared to an independent scalar
subset-flip oracle over the explicit fixture polynomial and observed steps.
No timing threshold and no selective exclusion of losing cases.

Record all timings, median paired speedups, ratio of summed case medians,
wins by atom count and derivative order, report size, and result counts.
Retain exact source revision, Rust version, CPU information, and combined
process peak RSS. Combined RSS is not separate memory measurement of arms.
Hosted CPU results are synthetic warm-index measurements only, not a
claim of improvement on SML-25B inference or learning.

Run:
    cargo run --locked --release -p sml-core --example boolean_causal_differential

Any physical qualification on Dell or Thor must use RemoteOps, exact
admitted revision, resource limits and matched conditions. No production
activation or cross-project transfer is admitted from this panel alone.

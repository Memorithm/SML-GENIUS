# SML-BCD/18 — offline multiregime selection audit

For each of four held-out wiring families, use only the other three
families' median timings for the exact pre-execution shape (width,
fan-in, horizon, sources). Never use observed causal density or the
held-out timing for selection. Dense packed is the fixed fallback and
comparison baseline. A non-packed backend qualifies only if every
matching training family shows at least 10% lower median elapsed time
than dense packed. Select the qualifying backend with the smallest
worst training ratio; fixed backend order breaks ties. Missing evidence
abstains to packed. Twice-median integer nanoseconds and u128 ratio
comparisons avoid rounding. Reject duplicates, invalid shape/timing and
panels with fewer than four families. No live routing change.

The complete BCD17 CSV is replayed by a Rust example in hosted CI.
Report per-family selections, cases slower than packed, failures to
meet the margin, and summed per-case median times for packed, selected,
and hindsight fastest. Those sums weight the declared cases once each;
they are not an application throughput or a new wall-clock run.

Exploratory calculation on the already observed BCD17 hosted results
(run 47221244470, job 144663749940), prior to this implementation:
Local: 13 hybrid selections, 43 packed; no slowdown.
Modular: 13 hybrid, 43 packed; no slowdown.
Dispersed: 15 hybrid, 41 packed; no slowdown, two margin failures.
Hub: 14 hybrid, 1 sparse, 41 packed; one slowdown, two margin failures.
The rule was chosen after seeing this panel. Family holdout prevents
direct test timing access by the selector, but is NOT an independent
confirmatory test of the selected rule. No claim of transfer to Dell,
Thor or other topology families. Freeze the rule before collecting
a genuinely fresh independent panel. Measure dispatch overhead and
calibration provenance before any production activation.

Reproduce:
    cargo run --locked --release -p sml-core --example boolean_causal_multiregime -- bcd17.csv

No new dependency, no runtime integration, no physical target-host
dispatch. The previous RemoteOps workflow only accepts approved main
and remains subject to priority SML-TUTOR resource admission.

## First native Rust replay

Run 47224347804, job 144674562958, completed December 3, 2026.
A fresh timing run on the SAME fixed synthetic topology families gave
136 packed, 79 hybrid and 9 sparse median winners. The frozen audit
selected hybrid in 55 cases, sparse in one, packed in 168. One selected
case was slower than packed; four selected cases failed the 10% margin.
Sum of twice-median ns: packed 212677755, selected 196676530,
hindsight oracle 181737366. Ratio packed/selected about 1.0814.
This is a repeated timing observation, not an independent topology
family test or a model throughput gain. All 49 targeted tests passed
on the original BCD-18 revision; formatting corrections follow.

# SML-BCD/8 — reproducible native mechanism qualification

Frozen synthetic protocol, not a production or generalization benchmark.
Eight seeds (1, 7, 19, 41, 73, 101, 149, 211), three known one-bit recurrent
functions (cumulative XOR, input-masked feedback, toggle), two trial caps
(3 and 6): 48 trials. For each task and seed, permute the 128 distinct
(initial bit, six-input sequence) identities once without replacement,
split into 32 TRAIN, 32 DEV and 64 TEST episodes before selecting any
mutation. Splits are disjoint within each trial; across seeds the same
finite universe is reused, so these are not independent population samples.

Three arms share initialization, data, cap, first-tie rule and strict
TRAIN then DEV improvement gate: BCD-7 with nonbinding serving ceilings,
an independently implemented fixed-order unpruned single-flip search,
and an unpruned seeded shuffled-order search without replacement.
No TEST-based model selection. No gradient, external dependency, or
runtime deployment.

Report acceptance, trial counts, search gate evaluations, TEST errors
and denominator, unchanged baseline TEST errors, declared serving reads,
logical coefficient bits and packed coefficient words. BCD-7 native
gate-work accounting excludes cloning, certification and TEST; matching
the mutation budget does not guarantee matching elapsed time. The
shuffled reference has the same trial cap, but DEV work may differ if
no TRAIN winner exists.

Required mechanism checks: deterministic replay; disjoint within-trial
episode identities; BCD and fixed-order reference agree on acceptance,
search gate counts and TEST error; full training and pruned serving
agree on every TEST state/readout bit; serving cost does not increase;
full six-trial search solves all three known tasks. These requirements
are test assertions, not measured results until actually executed.

Run:
    cargo test --locked -p sml-core --lib boolean_causal_qualification
    cargo run --locked --release -p sml-core --example boolean_causal_panel > bcd8.csv

The example emits 144 arm rows plus header. This is a deliberately small
mechanism control; it cannot establish a 25B-scale benefit, inferential
statistics, physical memory savings, or superiority of causal learning.
A future physical experiment needs more complex multi-coefficient
targets, fixed independent workloads, measured elapsed time and RSS,
and RemoteOps admission without disrupting priority tutor campaigns.

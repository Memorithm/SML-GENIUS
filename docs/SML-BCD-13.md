# SML-BCD/13 — measured-cost adaptive dispatch

Experimental opt-in dispatch between native BCD-3 scalar and BCD-11
packed intervention engines. No live model changes.

A profile is bound by exact equality to the frozen native circuit
(including coefficient values and input wiring), initial state, future
input sequence and ordered list of perturbed state coordinates. No
generalization to another topology or context is assumed.

Offline timing input consists of seven paired nonzero elapsed times.
Select packed only if at least six pairs satisfy:

    10 * packed_ns <= 9 * scalar_ns

That is a declared engineering margin of at least ten percent less time,
not a confidence interval. Compare using u128 arithmetic. In the absence
of a matching profile or sufficient evidence, use scalar. Preserve
identical logical work limits and report semantics. Never time both
backends on the actual dispatch path.

The caller supplies timing evidence and must establish its provenance,
host identity, parity verification, freshness and isolation. The profile
does not authenticate measurements, automatically expire, persist,
or measure the cost of profile comparison. The exact context binding
intentionally limits reuse; it also prevents transfer of a calibrated
threshold to a different workload without new evidence.

Tests exercise margin boundaries, exact report parity, invalid timing,
changed coefficients and contexts, absent profile, and logical budget.

Reproduce: cargo test --locked -p sml-core --lib boolean_causal_dispatch

Next: connect the BCD-12 offline paired benchmark to profile construction,
measure dispatch overhead separately, validate on approved physical hosts
via RemoteOps, and only then consider a bounded topology-signature policy
using held-out workloads. Reuse the admission design for synchronous
Boolean parallelism after separate qualification.

Integration note: the consolidated BCD-5–13 changes must pass the full
protected-main CI, including fmt and rust, before squash merge. Hosted
focused checks are complementary evidence only.

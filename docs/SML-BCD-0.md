# SML-BCD — Boolean Causal Discovery

Status: BCD-0 reference implementation; qualification pending. No production
activation, learned model improvement, or general causal-identification claim.

## Scope and implementation policy

Native Rust, no added dependencies, no imported third-party implementation,
no external runtime. Develop from GF(2), Boolean derivatives, explicit
transition semantics and independently specified tests. Preserve required
notices for any future third-party material; review provenance and license
compatibility before admission. Do not copy or translate external code.

The module is an offline research primitive; it does not change SBG/MOR,
recurrent state, routing, or the ongoing SML-TUTOR campaigns.

## BCD-0: exact local functional support

For a declared Boolean transition f on n inputs, 1 <= n <= 12, fit a
complete table on TRAIN. Reject inconsistent labels and missing addresses;
do not impute unknown rows. Confirm the frozen table on a separate complete
panel; the caller must establish independent provenance and split isolation.

The Boolean derivative is f(x) XOR f(x XOR e_i). Count changed pairs on the
uniform Boolean cube. A zero count proves irrelevance **for that table**,
not for arbitrary reachable states or an unknown physical system. For
higher-order derivatives, XOR the corners of the selected subcube. Recover
ANF coefficients by the exact GF(2) subset transform. An XOR interaction
may be invisible to marginal association despite both inputs being essential.

Bounds: 2^n table entries, O(n * 2^n) complete ANF transform, O(2^n) per
single-coordinate influence, O(2^k) for a k-coordinate derivative.
Fitting consumes the supplied finite row stream once. This reference
is not a scalable global search for the 25B target.

Tests: balanced XOR, nonlinear conjunction, irrelevant variable, malformed
evidence, independent panel agreement/disagreement, exhaustive 256
three-input Boolean functions against direct polynomial reconstruction.

## Subsequent evidence-gated phases

- BCD-1: bounded lagged features, episode boundaries, no future inputs;
  condition on declared context, with explicit insufficient-evidence results.
- BCD-2: sparse multi-variable candidate generation beyond marginal screening;
  compare against train_lag_discovery and bounded exhaustive controls.
- BCD-3: controlled interventions on cloned recurrent states; freeze inputs,
  seeds, update order and horizon; measure total versus direct effects.
  Observationally equivalent graphs remain unresolved without evidence.
- BCD-4: recurrent topology proposal and independent validation, including
  hidden state, common causes, regime changes and feedback.
- BCD-5: compare candidate routing / pruning against unchanged SML on frozen
  TRAIN/DEV/TEST/TESTTEST splits, with full runtime cost accounting.
- BCD-6: SML-TUTOR integration only after independent qualification; use
  RemoteOps for isolated bounded physical runs, never interrupting active
  priority workloads without admission.

Pre-register synthetic graph families, seeds, budgets and promotion criteria
before testing. Report false positives, false negatives, structural
precision/recall, exact transition fidelity, held-out predictive quality,
active work, memory traffic and wall time. No inference-time topology mutation
based solely on observational association. Exact semantic equivalence is
required for a claimed semantics-preserving optimization.

Reusable Rust interfaces may later be evaluated for ProofLab and Scirust;
no cross-repository dependency or automatic propagation is introduced here.

## Reproduction

```bash
cargo test --locked -p sml-core --lib boolean_causal_discovery
cargo fmt --all -- --check
```

# SML-BCD/4 — native recurrent topology diagnostics

Offline research module. No dependency, inference mutation, or automatic
routing decision. Uses existing native LocalAnfNetwork semantics.

Three levels are distinguished:

- Structural: all declared local gate inputs.
- Functional: source coordinates appearing in a nonzero canonical
  square-free ANF monomial. This is exact local functional support on the
  full Boolean cube, not a reachable-state or physical-world claim.
- Intervention: actual coordinate differences under one initial-state
  flip, with a fixed initial context and identical future input sequence.

The first two graphs are unrolled synchronously by propagating reachable
state coordinates through their respective gate supports. Shared external
inputs are not intervention sources. The readout reads the new state at
each step. For each selected source and depth the diagnostic requires:

observed changed coordinates subset of functional reachable coordinates
subset of structural reachable coordinates.

The corresponding implication holds for the readout. A violation is an
explicit error. Counts alone are not used to establish the inclusion:
membership is checked coordinate by coordinate.

The functional-support bound follows inductively: a differing next-state
coordinate must read at least one differing essential input, because
all other input values are identical. With shared external inputs, this
reduces to a path from the flipped initial state coordinate. The same
argument applies to the post-transition readout.

The converse implication is false. Reconvergent XOR paths can cancel,
and shared inputs can mask feedback. A path is a potential influence,
not necessarily an effect in the tested context. A single observed zero
must not justify connection removal.

Limits inherit the BCD-3 single-input, 256-state-bit, 1024-step and
10-million gate evaluation ceiling. Graph scans are additional overhead,
not included in the native gate evaluation budget. Functional support
is extracted by union of the masks of nonzero ANF coefficients.
Memory for the comparison includes one count record per source/depth and
the original BCD-3 sparse intervention report.

Tests include structural versus functional dummy wiring, reconvergent
cancellation, context-dependent feedback, and exhaustive direct flip
oracle comparison for all 256 three-input Boolean functions.

Next: certify semantics-preserving removal of globally irrelevant local
inputs using complete local truth tables before any SBG/MOR or runtime
integration. Compare full native trajectories, traffic and work; do not
infer globally safe pruning from a finite intervention panel.

Reproduce: cargo test --locked -p sml-core --lib boolean_causal_topology

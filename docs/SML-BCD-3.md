# SML-BCD/3 — recurrent intervention panel

Experimental offline diagnostic of the existing single-input LocalAnfNetwork
scalar reference. No new dependencies, no inference topology modification.

Freeze a network F, an initial state s and a future input sequence x.
For each selected initial coordinate i, run F from s and s XOR e_i with
identical x and synchronous state updates. At each depth t >= 1 report
the state coordinates with differing values and whether native readout
differs. Reuse the baseline trajectory across sources. The network and
caller state are immutable.

This measures context-specific finite-horizon total intervention effects
inside the known executable model. A zero effect is not a structural
independence certificate: reconvergent paths can cancel, contexts can mask
effects, and the horizon may end before a delayed effect. Direct edges
need separate local functional analysis. Feedback is permitted.

Limits: 256 state coordinates, 1024 steps, distinct selected sources,
single input bit per step. Gate count = (sources + 1) * horizon * (width + 1).
Reject a panel exceeding the supplied gate-count budget or the hard
10,000,000 gate ceiling before executing. Gate count is not actual CPU
cost; fan-in and allocation costs differ. Memory for the reference is
O(horizon * width); returned sparse coordinates have worst-case
O(sources * horizon * width) storage, bounded by the gate ceiling.

Mechanism tests:
- reconvergent XOR paths cancel after two steps despite first-step effects;
- a direct perturbation reaches the readout in the same fixture;
- input-conditioned feedback persists, then extinguishes permanently;
- invalid shapes and insufficient budgets fail closed.

Next: exact per-gate functional support and time-unrolled structural
reachability, compared to the intervention panel without treating
structural paths as guaranteed nonzero effects. Use exhaustive small
networks and independent held-out contexts before topology proposals.

Reproduce: cargo test --locked -p sml-core --lib boolean_causal_intervention

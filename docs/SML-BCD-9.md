# SML-BCD/9 — joint coefficient mutations

Offline native recurrent experiment. Explore a declared deterministic
prefix of at most 64 coefficient positions, including state gates and
readout. Evaluate every singleton in the prefix before enumerating pairs
in lexicographic order, subject to a combined cap of 1024 trials and
10 million native gate evaluations. Reserve the full planned work plus
two DEV passes before evaluating. No singleton improvement is required
for pair admission.

Choose the first strictly improving TRAIN minimum (singletons precede
pairs). For a winning pair report the exact finite difference
L(i)+L(j)-L(i,j)-L(0), measured on the same TRAIN episodes. Positive
values indicate superadditive loss reduction, not a causal certificate
for an individual physical connection. Report whether the coefficient
pool and pair enumeration were complete separately.

Freeze the winner, certify its serving artifact using BCD-6, enforce
declared serving cost ceilings, and require strict DEV improvement.
Reject without mutation or retry on DEV. Caller must supply disjoint
episodes and preserve untouched TEST. The algorithm is exhaustive only
within its evaluated bounded subset, not global optimization.

Control: zero recurrent gate and zero readout, target the current input.
Balanced TRAIN and distinct balanced DEV sequences. Every individual
coefficient flip ties the baseline or fails to improve it; activating
the state input coefficient and the readout state coefficient together
solves the fixture. Expected errors 2 -> 0 on each panel, interaction +2,
six singletons and fifteen pairs, 192 gate evaluations. Also test
singleton-only truncation and DEV rejection without state mutation.
These are test expectations pending execution.

Gate work excludes cloning, certification and TEST; no physical cost
or real-model benefit is established. No runtime or tutor changes.

Reproduce: cargo test --locked -p sml-core --lib boolean_causal_joint_learning

Next: compare budget-matched candidate ordering using local functional
support and paired intervention evidence, without excluding dormant
coefficients or assuming marginal effects are necessary.

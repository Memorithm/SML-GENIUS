# SML-BCD/7 — bounded native recurrent learning

Offline single-bit-input, single-bit-readout mechanism experiment. No
external dependencies, no production or SML-TUTOR integration.

Enumerate single-coefficient flips in deterministic state-gate/readout
and monomial order, up to 1024 trials. Evaluate full recurrent trajectories
on TRAIN, restarting each episode from its specified initial state.
Choose the first strict minimum of TRAIN errors relative to baseline.
Never use DEV to select a mutation. Freeze the winner, certify its
pruned serving artifact via BCD-6, reject if either declared serving
input reads or packed coefficient words exceeds a caller-supplied ceiling,
then compare baseline and winner on DEV. Commit only for strict DEV
error improvement. No second choice after rejection within this call.

Caller must establish independent TRAIN/DEV episode provenance and
reserve untouched TEST. Repeated calls on the same DEV panel are not
independent qualification and are not an authorized evaluation protocol.
No claim of generalization or multi-step global optimality.

Each panel has at most 4096 steps. Reserve at most 10 million native
gate evaluations before search, counting baseline and all attempted
TRAIN trials plus two DEV trajectories. Report actual executed gate
evaluations; cloning, certification and memory overhead are not counted.
Partial enumeration is explicit. Cost ceilings are not physical RAM
or latency measurements. No forced reduction in fan-in: improved
prediction may justify reactivating a dormant connection within budget.

Synthetic control: learn cumulative XOR from an identity recurrent gate
with a dormant input coefficient. Expected TRAIN errors 2 -> 0,
DEV errors 2 -> 0, six flips tested, 72 native gate evaluations.
Also test DEV rejection, cost rejection and budget refusal with unchanged
generation and networks.

Next: preregister multi-seed held-out comparisons against unpruned
native coefficient search and budget-matched random mutations; measure
physical runtime and storage separately before SML-TUTOR integration.

Reproduce: cargo test --locked -p sml-core --lib boolean_causal_learning

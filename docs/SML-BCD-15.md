# SML-BCD/15 — exact sparse causal propagation

Offline native recurrent backend. Precompute reverse adjacency from
essential variables in canonical local ANF (BCD-4), not merely wired
inputs. Keep a single scalar baseline of all states and readouts.

For each intervention retain only the set of state coordinates that
actually differ. At each synchronous transition, deduplicate targets
of outgoing essential edges, evaluate those gates against the baseline
previous state with the changed coordinates flipped, and compare with
the next baseline. Unaffected gates necessarily equal the baseline.
The readout is evaluated only if its essential next-state coordinates
intersect the new differences. Inputs are shared at every depth.
Induction establishes parity with the full scalar trajectory. Once the
difference set is empty, future states/readouts coincide; emit the
remaining empty effects without evaluating gates.

Preserve BCD-3 logical admission and full report in original source
order, with sorted changed coordinates. No approximate threshold,
reachability-only prediction, or live inference change. The graph is
derived afresh from the frozen network for every call.

Count baseline gate calls, actual perturbed state/readout gate calls,
reverse edges visited (including duplicate targets), evaluation buffer
coordinates copied, and steps skipped following extinction. These
exclude graph construction, sorting, allocations and report assembly.
They are not a physical speed measurement. In dense regimes the sparse
backend may be slower even with fewer gate calls.

Tests compare complete reports with scalar and packed engines across
local ring, long-range, modular and hub topology fixtures, verify exact
cancellation and extinction (27 actual gate calls versus 48 scalar
calls in the small fixture), and preserve logical budget rejection.
Those counts are test expectations until the CI executes them.

Reproduce: cargo test --locked -p sml-core --lib boolean_causal_sparse

Next: paired three-backend physical comparison with the same full report
semantics, topology families held out from dispatch calibration, and
separate graph/setup/propagation/assembly timing. A prepared topology
cache and multicore source partitioning require separate qualification.
No priority host workload is displaced; use RemoteOps only after main
admission and resource availability.

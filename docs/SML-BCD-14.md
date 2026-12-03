# SML-BCD/14 — topology signature transfer study

Offline research only. BCD-13 exact-context fallback remains unchanged.
Aggregate signatures are lossy and do not certify physical performance.
The native output equivalence guarantee comes from BCD-11, not timing.

The signature records state width, horizon, sources, packed batch count,
gate fan-in histogram, nonzero ANF monomial-degree histogram, readout
fan-in and nonzero terms, essential state/input edge counts, recurrent
self-edges and summed absolute recurrent index distance. Includes the
readout in the histograms and functional edge totals, but excludes it
from recurrent self-edges and distance. No actual values of initial
state or future inputs are retained; equal signatures may collide.

Fit a conservative recommendation on a frozen TRAIN panel:
- Exact signature match, at least two distinct training families.
- Every matching training sample passes the BCD-13 margin: at least
  six of seven timing pairs show >=10% less packed elapsed time.
- Otherwise abstain (no new runtime selection).

Evaluate on a separate family-held-out panel, never on a row split of
the same family. Reject any overlapping family identifiers and invalid
timing (zero values). Family identity and host-specific measurement
provenance are the caller's responsibility. The rule cannot authenticate
them. Panel bound: 4096 samples per split. Report eligibility, packed
recommendations, false admissions (margin failures, not output errors),
abstentions and missed opportunities. No optimization on held-out data.

The tests cover exact counts, repeated family identifiers, contradictory
evidence, explicit novel signatures, leakage, and a synthetic false
admission. They are mechanism tests, not evidence that transfer works
on measured hardware.

Next: construct genuinely distinct topology families (local, shuffled,
clustered, hub-dominated), record paired timings and signature values
under identical host conditions, freeze family splits before collection,
and measure coverage and failure rate. The BCD-12 ring panel alone is
not sufficient for this purpose. No automatic transfer or live dispatch
change before physical qualification.

Reproduce: cargo test --locked -p sml-core --lib boolean_causal_signature

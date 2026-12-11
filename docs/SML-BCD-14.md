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

## Frozen transfer panel (2026-12-11)

`cargo run --release -p sml-core --example boolean_causal_signature_transfer`
fixes families and splits in source before any timing: four topology kinds
(local ring, seeded shuffled, clustered blocks of 8, four seeded hubs) x four
seeded instances = 16 families; grid width {64, 256} x horizon {16, 64} x
sources {1, 16, 64}; seven alternating scalar/packed pairs after an untimed
equality-checked warm-up. Gates use `s_a ^ (s_b & x)` so that every input is
essential. Split A holds out seeds 2 and 3 of every kind; split B holds out
one whole kind at a time. Workflow job `bcd14-signature-transfer` in
`sml-bcd-search-panels.yml` checks structure only.

First local run (2026-12-11, cloud container, unattested): packed met the
6-of-7 / 10% margin on 191 of 192 samples. The rule made 0 false admissions
but recommended only on the local kind in split A (24/24), where seeds change
data, not wiring; every shuffled, clustered and hub held-out sample abstained,
and split B abstained on all 192. Exact aggregate signatures therefore give
near-zero coverage across genuinely distinct wirings: the recurrent index
distance alone separates every seeded instance. A coarser, preregistered
signature (for example bucketed distance) is the next question, not a change
to this panel.

Side finding: the BCD-12 fan-in-3 table `a0 ^ a1 a2 ^ (a2 and odd weight)`
reduces to `a0 ^ a2 ^ a0 a2`, so its second state input is inessential and
fan-in-3 rows of the BCD-12 panel never propagate across states. Fan-in 8
rows are unaffected (all eight inputs essential). The BCD-12 panel is left
unchanged; read its fan-in-3 timings as self-feedback only.

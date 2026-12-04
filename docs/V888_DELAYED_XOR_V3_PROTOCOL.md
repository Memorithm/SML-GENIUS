# V888 delayed-XOR, protocol v3 — declaration (2026-12-04)

Status: **declared before any run**. Nothing in this file may change after the
first Thor run of v3; any change is a v4 with a new hash.

- Protocol id: `sml.v888-delayed-xor/v3`
- Protocol SHA-256 (`Version::V3.sha256_hex()`, printed by the bin as
  `# protocol_sha256=`): `624a0a77ccb3ec1d1ea11b185c35171226c3ee88224b9ab791613dc583328025`
- v1 (`5ea23395…`) and v2 (`6f829a66…`) are unchanged (tested); v3 is selected
  with `--protocol v3`. The TSV gains a last column `budget`.
- Code: `crates/sml-core/src/v888_delayed_xor.rs` (`Version::V3`,
  `fit_kernel` / `KernelReadout`, `Dataset::truncated`, `affine_span_budgets`).

## What v3 corrects in v2

The v2 result (`docs/V888_DELAYED_XOR_V2_RESULT_20261204.md`) left three
defects that stop it from testing topology:

1. **Biased comparison.** v2 compared the reference to the *best of four*
   matched controls on each case. With four noisy competitors the maximum is
   favoured, so "reference > best control" is hard to meet even with no
   difference. v3 compares the reference to **each control separately**, case
   by case.
2. **One operating point near the ceiling.** v2 used one readout size (64) and
   short delays (≤ 8) where the affine rail already solves most cases
   (≈ 0.9–0.96 for every arm), so arms cannot separate. v3 measures a
   **capacity curve**: readout budgets K ∈ {4, 8, 16, 32, 64} (prefixes of the
   same port-distance order) × delays d ∈ {1, 2, 4, 8, 12, 16, 24}, in 32-tick
   trials. Where an arm's accuracy collapses along K and d is what topology can
   change.
3. **A readout that cannot express XOR.** v2's ridge-threshold readout is
   linear, and XOR of two bits is not linearly separable: it was at chance even
   on the shift register. The nonlinear rails (parity/AND, integer, LIF) were
   therefore only read by the GF(2) affine readout, which fits their states
   badly. v3 replaces ridge by a **quadratic-kernel ridge** readout
   (`k(u, v) = (1 + <u, v>/K)^2` on `u = 2x − 1`, λ = 0.1, labels ±1, sign
   decision): it spans all pairwise products, so `a XOR b` is expressible when
   both bits are readable. It reaches 1.000 on the shift-register control
   (unit test).

Unchanged: the four rails and their parameters, unit weights, delay 1 per pair,
reset before every trial, last-tick sampling, the port-distance readout order
(R, A, B, then min directed hop distance from A or B, tie = seed rank), the
GF(2) affine readout, the controls (shift register over the v3 delays, no
reservoir, four matched arms), the 12 BOOL-0.2a cases and their receipts.

Trials: 1024 training trials (seeds 300001..=301024) and 1024 test trials
(400001..=401024), fresh seeds not used by v1 or v2.

## Analysis plan (fixed now)

Per case × arm × rail × readout: the **capacity score** C = mean held-out
accuracy over the 35 cells (7 delays × 5 budgets). Chance is 0.5.

Reported, in this order:

1. Span (affine rail): per arm × budget × delay, cases (of 12) with the target
   in the exact GF(2) span.
2. Controls: shift register and no reservoir per readout × delay.
3. Capacity curves: mean accuracy over cases per arm × rail × readout × budget
   (averaged over delays) and × delay (averaged over budgets).
4. **Paired comparison.** For each rail × readout (8 pairs) and each matched
   control arm c (4): wins = cases with C_ref − C_c > 0.01, losses = cases with
   C_c − C_ref > 0.01, ties otherwise.

Reading rules, declared in advance:

- A rail × readout is **informative** only if, for at least one arm, C ≥ 0.55
  on ≥ 6 of 12 cases and C ≤ 0.97 on ≥ 6 of 12 cases (neither floor nor
  ceiling). Uninformative pairs are reported but not interpreted.
- "Reference ahead of control c" = wins ≥ 10 of 12 (one-sided sign test
  p ≤ 0.019). "Control c ahead of reference" = losses ≥ 10 of 12.
- A **candidate topology signal** for an informative rail × readout requires
  the reference ahead of **all four** controls. Even then v3 makes **no
  topology-advantage claim**: a candidate goes to a separately declared
  confirmatory v4 on fresh seeds before anything is said.
- A null (no informative pair, or no candidate) is retained and reported as is.

`topology_advantage_claim=false biological_claim=false promotion=false`.

## Run

scirust workflow `v888-delayed-xor-sml-thor.yml` with `protocol=v3` and
`sml_ref` pinned to the commit that introduced this file. Results go to
`docs/V888_DELAYED_XOR_V3_RESULT_<date>.md`.

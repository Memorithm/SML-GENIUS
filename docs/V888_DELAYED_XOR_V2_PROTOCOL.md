# V888 delayed-XOR, protocol v2 — declaration (2026-12-04)

Status: **declared before any run**. Nothing in this file may change after the
first Thor run of v2; any change is a v3 with a new hash.

- Protocol id: `sml.v888-delayed-xor/v2`
- Protocol SHA-256 (`Version::V2.sha256_hex()`, printed by the bin as
  `# protocol_sha256=`): `6f829a661363233c02d88486f723f11805574e0cffe527884665fc041d00e7b5`
- v1 is unchanged (`5ea23395e345ecdef0368b423dce6707713c710ccb7dbe06a9f3851ec5cf290c`);
  the bin defaults to v1, v2 is selected with `--protocol v2`.
- Code: `crates/sml-core/src/v888_delayed_xor.rs` (`Version`, `Params`,
  `evaluate_version`, `affine_span_version`,
  `XorGraph::readout_nodes_by_port_distance`).

## Why a v2

v1 was null (`docs/V888_DELAYED_XOR_RESULT_20261203.md`): every rail and arm at
chance, shift register at 1.0. The exact GF(2) span test then gave 0/60 for the
target, for `a[t-d]` and even for `b[t]`: with 256-tick episodes and 64
seed-ranked readout nodes, each readout bit mixes a long input history and the
targets are not in the readout span. v1 measured representability under
unbounded history, not delayed memory. v2 changes exactly the two things the
span test pointed at, and nothing in the dynamics.

## What changes (v1 → v2)

| | v1 | v2 |
|---|---|---|
| episodes | 8 train + 8 test, 256 ticks, washout 16, every tick sampled | 1024 train trials (seeds 1..=1024) + 1024 test trials (100001..=101024), 12 ticks each |
| state | reset per episode | reset before every trial |
| sample | ticks 16..255 | last tick (t = 11) only, one sample per trial |
| readout nodes (64) | R, then seed rank | R, A, B, then min directed hop distance from A or B (unreachable last), tie = same seed rank, then index |
| span diagnostic | horizon 256 | horizon 12, v2 readout |

Unchanged: delays {1,2,3,4,6,8}, the four rails and their parameters, unit
weights, delay 1 per pair, GF(2) affine and ridge-threshold (λ = 1e-3)
readouts, controls (shift register, no reservoir, the four matched arms), input
streams (splitmix64 per seed and port), the 12 BOOL-0.2a cases and their
receipts. The readout rule is the same function for every arm; the nodes it
selects follow each arm's own edges.

## Analysis plan (fixed now)

Per case × arm × rail × readout × delay: held-out accuracy over 1024 trials
(chance 0.5; binomial 95 % half-width ≈ 0.031). Reported, in this order:

1. Span rows (`span_affine`): count of cases with target / `a[t-d]` / `b[t]`
   in span, per arm and delay.
2. Controls: shift register (expected 1.0) and no reservoir (expected ≈ 0.5).
3. For each rail × readout × delay: mean reference accuracy, mean best matched
   control, number of cases (of 12) where reference > best matched control,
   and number of cases where reference ≥ 0.6.

Reading rules, declared in advance:

- "Representable" for an arm and delay = target in span on ≥ 1 case.
- Reference accuracy ≥ 0.6 on a case is "above chance" for that case.
- Reference vs controls is descriptive only. **No topology-advantage claim**
  from v2: a claim would need a separately declared confirmatory protocol.
- A v2 null (span 0 and accuracy at chance everywhere) is retained and
  reported as is; it would mean the 12-tick, port-proximal readout still cannot
  express the targets with unit-weight dynamics, and further changes go to v3.

`topology_advantage_claim=false biological_claim=false promotion=false`.

## Run

scirust workflow `v888-delayed-xor-sml-thor.yml` with input `protocol=v2` and
`sml_ref` pinned to the commit that introduced this file. Results go to
`docs/V888_DELAYED_XOR_V2_RESULT_<date>.md`.

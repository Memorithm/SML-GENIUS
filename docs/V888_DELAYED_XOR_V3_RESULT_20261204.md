# V888 delayed-XOR, protocol v3 — result (2026-12-04)

Protocol `sml.v888-delayed-xor/v3`, declared before the run in
`docs/V888_DELAYED_XOR_V3_PROTOCOL.md` (SHA-256
`624a0a77ccb3ec1d1ea11b185c35171226c3ee88224b9ab791613dc583328025`, printed by
all 12 case files). One run, no re-runs, analysis exactly as declared (the
summary step of the workflow implements the plan).

- Thor run: scirust Actions run 47402917928 (`protocol=v3`), runner
  `tarek-scirust-arm64-04`, aarch64, Rust 1.89.0.
- SML commit: `bb1455b302bac104f625971ab1db95a5a895cf42` (declaration commit);
  `cargo test --release -p sml-core --lib v888_`: 29 passed on Thor.
- Binary SHA-256: `48bf9931717b063ad2608609528b188166bddd4abc853d0808a235dac87dc4d1`.

## Verdict per the declared rules

**Null.** One rail × readout is informative (Boolean affine + GF(2)); there the
reference is ahead of no control (wins 4, 7, 2, 4 of 12 against degree,
degree_reciprocal, degree_reciprocal_block, edge_count; losses 4, 3, 7, 6).
The seven other rail × readout pairs are uninformative (at the floor on every
arm). No candidate signal, no v4 confirmation needed.

`topology_advantage_claim=false biological_claim=false promotion=false`.

## What the run shows

1. **The fair comparison changes nothing.** Pairwise against each control,
   the reference is neither ahead nor behind beyond the declared bar (≥ 10/12).
2. **The capacity curve is a step, not a curve.** For the affine rail, every
   arm sits at chance for budgets 4–32 and only rises at 64 (0.66–0.82
   mean), with almost no dependence on the delay (1 to 24). The span table says
   the same: with ≤ 32 readout nodes the target is in span on 0–1 of 12 cases,
   at 64 on 3–9. The bottleneck is not delayed memory but reading a code that
   the unit-weight parity dynamics spread over many nodes.
3. **32-tick trials bring back part of the v1 mixing.** At K = 64 the target
   is in span on 3–9/12 cases per arm, against 9–11/12 in v2 (12-tick
   trials, delays ≤ 8).
4. **The quadratic-kernel readout does not rescue the nonlinear rails.**
   Parity/AND, integer event and LIF stay at 0.50–0.51 capacity on every arm,
   although the same readout reaches 1.000 on the shift register: in these
   reservoirs, `a[t−d]` and `b[t]` are not available as low-order features of
   the readout nodes.

## Consequence

Three declared protocols (v1, v2, v3) now agree: with unit-weight,
delay-1 dynamics and a bounded readout, the BANC-derived reference graph gives
no delayed-XOR advantage over its matched controls, and the limiting factor is
the dynamics' code, not the readout fit or the comparison. Testing topology
further would need a different dynamic regime (for example sparse or signed
weights, or slower mixing), which is a new question to declare separately, not
a correction of v3.

## Declared output as printed on Thor

# V888 delayed-XOR (sml.v888-delayed-xor/v3), 12 cases, held-out accuracy, chance 0.5

## 1. Exact GF(2) span of the target (affine rail), cases of 12

| arm | budget | d=1 | d=2 | d=4 | d=8 | d=12 | d=16 | d=24 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| degree | 4 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| degree | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| degree | 16 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| degree | 32 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| degree | 64 | 6 | 5 | 6 | 6 | 6 | 7 | 8 |
| degree_reciprocal | 4 | 1 | 0 | 0 | 0 | 0 | 0 | 0 |
| degree_reciprocal | 8 | 1 | 0 | 0 | 0 | 0 | 0 | 0 |
| degree_reciprocal | 16 | 1 | 0 | 0 | 0 | 0 | 0 | 0 |
| degree_reciprocal | 32 | 1 | 0 | 0 | 0 | 0 | 0 | 0 |
| degree_reciprocal | 64 | 5 | 3 | 3 | 3 | 4 | 3 | 6 |
| degree_reciprocal_block | 4 | 1 | 0 | 0 | 0 | 0 | 0 | 0 |
| degree_reciprocal_block | 8 | 1 | 0 | 0 | 0 | 0 | 0 | 0 |
| degree_reciprocal_block | 16 | 1 | 1 | 0 | 0 | 0 | 0 | 0 |
| degree_reciprocal_block | 32 | 1 | 1 | 0 | 0 | 0 | 0 | 0 |
| degree_reciprocal_block | 64 | 7 | 9 | 7 | 9 | 7 | 7 | 7 |
| edge_count | 4 | 1 | 0 | 0 | 0 | 0 | 0 | 0 |
| edge_count | 8 | 1 | 1 | 0 | 0 | 0 | 0 | 0 |
| edge_count | 16 | 1 | 1 | 0 | 0 | 0 | 0 | 0 |
| edge_count | 32 | 1 | 1 | 0 | 0 | 0 | 0 | 0 |
| edge_count | 64 | 9 | 6 | 5 | 6 | 6 | 5 | 6 |
| reference | 4 | 1 | 0 | 0 | 0 | 0 | 0 | 0 |
| reference | 8 | 1 | 0 | 0 | 0 | 0 | 0 | 0 |
| reference | 16 | 1 | 0 | 0 | 0 | 0 | 0 | 0 |
| reference | 32 | 1 | 0 | 0 | 0 | 0 | 0 | 0 |
| reference | 64 | 7 | 6 | 5 | 6 | 3 | 6 | 5 |

## 2. Controls (mean over cases)

| control | readout | d=1 | d=2 | d=4 | d=8 | d=12 | d=16 | d=24 |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| control_no_reservoir | gf2_affine | 0.492 | 0.495 | 0.521 | 0.506 | 0.504 | 0.501 | 0.483 |
| control_no_reservoir | kernel_quadratic | 0.517 | 0.481 | 0.477 | 0.495 | 0.507 | 0.490 | 0.514 |
| control_shift_register | gf2_affine | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |
| control_shift_register | kernel_quadratic | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |

## 3. Capacity curves (mean over cases)

| rail | readout | arm | C | K=4 | K=8 | K=16 | K=32 | K=64 | d=1 | d=2 | d=4 | d=8 | d=12 | d=16 | d=24 |
|---|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| boolean_affine | gf2_affine | degree | 0.553 | 0.502 | 0.502 | 0.500 | 0.500 | 0.762 | 0.552 | 0.544 | 0.549 | 0.551 | 0.547 | 0.560 | 0.567 |
| boolean_affine | gf2_affine | degree_reciprocal | 0.538 | 0.507 | 0.506 | 0.507 | 0.506 | 0.662 | 0.575 | 0.527 | 0.529 | 0.526 | 0.534 | 0.524 | 0.550 |
| boolean_affine | gf2_affine | degree_reciprocal_block | 0.570 | 0.508 | 0.506 | 0.512 | 0.509 | 0.816 | 0.594 | 0.591 | 0.562 | 0.571 | 0.558 | 0.557 | 0.557 |
| boolean_affine | gf2_affine | edge_count | 0.560 | 0.505 | 0.511 | 0.515 | 0.511 | 0.756 | 0.606 | 0.574 | 0.546 | 0.552 | 0.555 | 0.539 | 0.548 |
| boolean_affine | gf2_affine | reference | 0.549 | 0.507 | 0.505 | 0.505 | 0.503 | 0.726 | 0.591 | 0.552 | 0.544 | 0.549 | 0.522 | 0.550 | 0.537 |
| boolean_affine | kernel_quadratic | degree | 0.500 | 0.501 | 0.498 | 0.500 | 0.499 | 0.501 | 0.498 | 0.498 | 0.504 | 0.496 | 0.502 | 0.503 | 0.496 |
| boolean_affine | kernel_quadratic | degree_reciprocal | 0.505 | 0.505 | 0.508 | 0.504 | 0.504 | 0.505 | 0.544 | 0.500 | 0.499 | 0.502 | 0.500 | 0.497 | 0.495 |
| boolean_affine | kernel_quadratic | degree_reciprocal_block | 0.510 | 0.507 | 0.506 | 0.514 | 0.514 | 0.508 | 0.545 | 0.526 | 0.498 | 0.494 | 0.499 | 0.503 | 0.504 |
| boolean_affine | kernel_quadratic | edge_count | 0.511 | 0.508 | 0.511 | 0.513 | 0.511 | 0.511 | 0.545 | 0.533 | 0.497 | 0.499 | 0.503 | 0.502 | 0.496 |
| boolean_affine | kernel_quadratic | reference | 0.506 | 0.510 | 0.508 | 0.503 | 0.505 | 0.506 | 0.546 | 0.502 | 0.507 | 0.496 | 0.499 | 0.494 | 0.501 |
| boolean_parity_and | gf2_affine | degree | 0.501 | 0.507 | 0.501 | 0.498 | 0.502 | 0.498 | 0.505 | 0.499 | 0.498 | 0.504 | 0.502 | 0.501 | 0.500 |
| boolean_parity_and | gf2_affine | degree_reciprocal | 0.505 | 0.504 | 0.505 | 0.503 | 0.506 | 0.506 | 0.539 | 0.498 | 0.498 | 0.499 | 0.500 | 0.500 | 0.498 |
| boolean_parity_and | gf2_affine | degree_reciprocal_block | 0.500 | 0.499 | 0.501 | 0.499 | 0.500 | 0.500 | 0.500 | 0.502 | 0.498 | 0.499 | 0.500 | 0.503 | 0.497 |
| boolean_parity_and | gf2_affine | edge_count | 0.511 | 0.505 | 0.513 | 0.513 | 0.510 | 0.513 | 0.537 | 0.534 | 0.503 | 0.501 | 0.502 | 0.501 | 0.497 |
| boolean_parity_and | gf2_affine | reference | 0.506 | 0.506 | 0.507 | 0.504 | 0.508 | 0.505 | 0.542 | 0.495 | 0.503 | 0.500 | 0.500 | 0.501 | 0.500 |
| boolean_parity_and | kernel_quadratic | degree | 0.503 | 0.504 | 0.506 | 0.504 | 0.502 | 0.502 | 0.523 | 0.503 | 0.501 | 0.497 | 0.501 | 0.500 | 0.500 |
| boolean_parity_and | kernel_quadratic | degree_reciprocal | 0.506 | 0.507 | 0.507 | 0.507 | 0.504 | 0.503 | 0.545 | 0.499 | 0.501 | 0.496 | 0.501 | 0.499 | 0.501 |
| boolean_parity_and | kernel_quadratic | degree_reciprocal_block | 0.504 | 0.501 | 0.507 | 0.504 | 0.503 | 0.504 | 0.514 | 0.513 | 0.503 | 0.497 | 0.500 | 0.499 | 0.502 |
| boolean_parity_and | kernel_quadratic | edge_count | 0.511 | 0.507 | 0.512 | 0.512 | 0.511 | 0.514 | 0.548 | 0.532 | 0.497 | 0.500 | 0.503 | 0.499 | 0.498 |
| boolean_parity_and | kernel_quadratic | reference | 0.508 | 0.510 | 0.509 | 0.507 | 0.509 | 0.507 | 0.551 | 0.505 | 0.500 | 0.500 | 0.502 | 0.499 | 0.501 |
| integer_event | gf2_affine | degree | 0.499 | 0.499 | 0.499 | 0.499 | 0.499 | 0.499 | 0.489 | 0.489 | 0.515 | 0.505 | 0.497 | 0.501 | 0.499 |
| integer_event | gf2_affine | degree_reciprocal | 0.500 | 0.499 | 0.500 | 0.500 | 0.500 | 0.500 | 0.489 | 0.489 | 0.516 | 0.505 | 0.497 | 0.501 | 0.499 |
| integer_event | gf2_affine | degree_reciprocal_block | 0.500 | 0.500 | 0.500 | 0.500 | 0.500 | 0.500 | 0.490 | 0.489 | 0.517 | 0.505 | 0.499 | 0.501 | 0.498 |
| integer_event | gf2_affine | edge_count | 0.502 | 0.501 | 0.501 | 0.502 | 0.503 | 0.504 | 0.507 | 0.492 | 0.512 | 0.504 | 0.503 | 0.501 | 0.496 |
| integer_event | gf2_affine | reference | 0.500 | 0.500 | 0.500 | 0.500 | 0.500 | 0.500 | 0.489 | 0.491 | 0.517 | 0.506 | 0.500 | 0.501 | 0.493 |
| integer_event | kernel_quadratic | degree | 0.502 | 0.501 | 0.501 | 0.502 | 0.502 | 0.502 | 0.517 | 0.500 | 0.494 | 0.495 | 0.508 | 0.496 | 0.500 |
| integer_event | kernel_quadratic | degree_reciprocal | 0.501 | 0.501 | 0.501 | 0.501 | 0.501 | 0.501 | 0.517 | 0.497 | 0.491 | 0.495 | 0.506 | 0.495 | 0.504 |
| integer_event | kernel_quadratic | degree_reciprocal_block | 0.500 | 0.500 | 0.500 | 0.500 | 0.500 | 0.500 | 0.517 | 0.494 | 0.489 | 0.495 | 0.507 | 0.494 | 0.505 |
| integer_event | kernel_quadratic | edge_count | 0.506 | 0.504 | 0.505 | 0.505 | 0.508 | 0.508 | 0.531 | 0.513 | 0.495 | 0.499 | 0.504 | 0.496 | 0.503 |
| integer_event | kernel_quadratic | reference | 0.500 | 0.500 | 0.500 | 0.500 | 0.500 | 0.500 | 0.517 | 0.494 | 0.488 | 0.495 | 0.508 | 0.494 | 0.505 |
| lif | gf2_affine | degree | 0.502 | 0.502 | 0.502 | 0.502 | 0.501 | 0.503 | 0.515 | 0.489 | 0.509 | 0.498 | 0.494 | 0.501 | 0.506 |
| lif | gf2_affine | degree_reciprocal | 0.499 | 0.498 | 0.500 | 0.500 | 0.500 | 0.500 | 0.507 | 0.485 | 0.507 | 0.501 | 0.493 | 0.499 | 0.503 |
| lif | gf2_affine | degree_reciprocal_block | 0.501 | 0.501 | 0.501 | 0.501 | 0.501 | 0.501 | 0.510 | 0.486 | 0.507 | 0.504 | 0.493 | 0.499 | 0.506 |
| lif | gf2_affine | edge_count | 0.501 | 0.501 | 0.501 | 0.501 | 0.501 | 0.501 | 0.503 | 0.490 | 0.510 | 0.503 | 0.494 | 0.501 | 0.503 |
| lif | gf2_affine | reference | 0.502 | 0.501 | 0.501 | 0.502 | 0.502 | 0.503 | 0.512 | 0.487 | 0.508 | 0.504 | 0.494 | 0.500 | 0.508 |
| lif | kernel_quadratic | degree | 0.512 | 0.511 | 0.512 | 0.512 | 0.511 | 0.512 | 0.538 | 0.542 | 0.505 | 0.493 | 0.507 | 0.502 | 0.494 |
| lif | kernel_quadratic | degree_reciprocal | 0.512 | 0.508 | 0.512 | 0.513 | 0.513 | 0.513 | 0.532 | 0.542 | 0.510 | 0.494 | 0.505 | 0.499 | 0.501 |
| lif | kernel_quadratic | degree_reciprocal_block | 0.513 | 0.512 | 0.512 | 0.512 | 0.513 | 0.513 | 0.535 | 0.545 | 0.510 | 0.494 | 0.506 | 0.502 | 0.496 |
| lif | kernel_quadratic | edge_count | 0.508 | 0.508 | 0.508 | 0.508 | 0.508 | 0.508 | 0.528 | 0.528 | 0.503 | 0.494 | 0.509 | 0.501 | 0.493 |
| lif | kernel_quadratic | reference | 0.512 | 0.513 | 0.512 | 0.512 | 0.512 | 0.512 | 0.534 | 0.544 | 0.510 | 0.495 | 0.507 | 0.500 | 0.495 |

## 4. Paired comparison of capacity C, reference vs each control (margin 0.01)

| rail | readout | informative | vs degree (W/T/L) | vs degree_reciprocal (W/T/L) | vs degree_reciprocal_block (W/T/L) | vs edge_count (W/T/L) | verdict |
|---|---|---|---|---|---|---|---|
| boolean_affine | gf2_affine | yes | 4/4/4 | 7/2/3 | 2/3/7 | 4/2/6 | no difference |
| boolean_affine | kernel_quadratic | no | 2/10/0 | 1/11/0 | 0/11/1 | 2/9/1 | uninformative |
| boolean_parity_and | gf2_affine | no | 1/11/0 | 0/12/0 | 1/11/0 | 1/10/1 | uninformative |
| boolean_parity_and | kernel_quadratic | no | 1/11/0 | 0/12/0 | 1/10/1 | 1/10/1 | uninformative |
| integer_event | gf2_affine | no | 0/12/0 | 0/12/0 | 0/12/0 | 0/11/1 | uninformative |
| integer_event | kernel_quadratic | no | 0/11/1 | 0/12/0 | 0/12/0 | 0/9/3 | uninformative |
| lif | gf2_affine | no | 0/12/0 | 1/11/0 | 1/11/0 | 1/11/0 | uninformative |
| lif | kernel_quadratic | no | 0/12/0 | 0/12/0 | 0/12/0 | 1/11/0 | uninformative |

topology_advantage_claim=false biological_claim=false promotion=false

## Evidence hashes (`results.sha256`)

```
629b5a9abd9f59536b8da3a09d6719bd1033b6424beca1b13a2a2b5b48cf4ca9  ranked-n2048-s17.tsv
638acb936d35f2aa032438da635eddc7e2094c1b1bf5aaf9cdb2eed55fd3c168  ranked-n2048-s29.tsv
b3083e8ac1b7e7007ea0ceacdae6bfaac76c491099a1b2811b856c6c5f0269a8  ranked-n2048-s43.tsv
39b7d1a4d3d28cbd06ec6ad578a05c6f91cb25fe595c86003fdd4293b889a5be  weak_bfs-n128-s17.tsv
c04187b955ce77826a39cdd2dca3d23e0c93064a7abe9fb875527713271f01d6  weak_bfs-n128-s29.tsv
9410f94d1990d849046406232144d347b8dc58d0b7f3fccb41c777ff676df977  weak_bfs-n128-s43.tsv
a48096805ed85542ff739c9401544aac8aa6dbce82715d22a566df6b06ad0b34  weak_bfs-n2048-s17.tsv
f05accf552e43f2f215aa2c359a85d45a06d0abc685c32119a4f4955cc782a66  weak_bfs-n2048-s29.tsv
75ddf7df890032b1bc628f8dde895119448adbf8fa3af89e468be32ba0ecc1da  weak_bfs-n2048-s43.tsv
3349db7ca98ed501ee4641ac6a93060c07ec972d142c82430b9cb3efa9edc5c3  weak_bfs-n512-s17.tsv
72dc12eb3589cab0fcda0ebbe1c6a42d8989aa89d953470d9dae5273281c1396  weak_bfs-n512-s29.tsv
803f2f96573722dc5cc94514e7c5b81cf14551f21aac235ceb4208356042fe08  weak_bfs-n512-s43.tsv
```

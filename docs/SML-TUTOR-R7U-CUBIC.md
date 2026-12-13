# SML-TUTOR R7u — one cubic product with bounded search

14 December 2026 · offline synthetic experiment · Rust 1.89.0 on Linux

[Bank::learn_sparse_cubic](../crates/sml-core/src/tutor_rust_r6/curriculum/affine/adaptive/cubic.rs)
extends the [R7t](SML-TUTOR-R7T-ADAPTIVE.md) sparse stage. The original
affine and adaptive APIs remain available. No live model or persistent
memory is modified.

## Search

Try the affine family first. When its proposed inner routing is constant,
try two dense inputs with the guard clear and set, within the existing
24 checks. Skip held-out and previously queried points. Only a contradiction
or an empty affine pool permits sparse selection.

A triple need not satisfy the quadratic equations. Reopen all 768 guard,
polarity and leaf assignments and reject only those inconsistent with
observed leaf outputs. If more than 32 survive, abstain without a final
exam. Otherwise try at most 32 × C(15,3) = 14,560 triple systems. This
bound applies to triple enumeration alone. For each fixed product, XOR
its value into the equation response and solve for the affine remainder.
Replay prior answers and compete with the surviving single-pair systems.
The last fallback remains fully quadratic.

The original 192-query budget includes challenges across all stages.
The examiner receives at most one frozen function and never feeds back
an error. Each acceptance requires 65,536 equal outputs. The learned
triple mask stays separate from pair coefficients through preparation,
leaf reassignment and prediction.

## Measurements

Each row uses 36 assignments of verified synthetic R6 leaves. Rebinding
freezes the first predicate for the other 35 tasks in the same row.
Systems count all initializations, including replay screening.

| Family | Exact | Selection labels | Peak labels | Peak systems | Rebind labels |
| --- | ---: | ---: | ---: | ---: | ---: |
| R7t cubic control | 36/36 | 1,680 | 52 | 2,864 | 117 |
| Shifted cubic with parity | 36/36 | 1,624 | 50 | 2,864 | 105 |
| Single pair | 36/36 | 1,508 | 43 | 2,864 | 105 |
| Two pairs with parity | 36/36 | 4,560 | 137 | 3,984 | 105 |
| Four-bit AND | 0/36 | 5,040 | 143 | 3,844 | — |

The first product uses bits 8, 9 and 10 of (a << 8) | b. The shifted
case uses bits 2, 8 and 15, XORs bits 4 and 12 and selects the outer
leaf when bit 6 is clear. The examiner rejected all 36 four-bit controls.
On the original cubic row R7t took 4,626 labels and recovered none.
The extra vocabulary costs 96 more labels on the single-pair row and
four more on the two-pair row compared with R7t.

## Position diagnostics

With constant leaves and guard bit 0 set for the outer branch, the first
policy recovered 436/455 and the examiner rejected 19 (21,622 queries).
These failures motivated the dense probes. With that change the same
sweep gives 455/455 (21,563 queries, peak 68). A second sweep with bit
14 clear for the outer branch gives 455/455 (20,955 queries, peak 63).
The tests retain the initial control. Only two guards are covered here.

These results measure a single product on an affine background. They
do not establish general cubic learning, wall-time savings or transfer
outside the supplied grammar. A complete reference is still required.

```bash
cargo test --locked -p sml-core --lib curriculum::affine -- --include-ignored --nocapture --test-threads=1
```

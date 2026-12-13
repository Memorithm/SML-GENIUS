# SML-TUTOR R7t — selecting interactions before the exam

13 December 2026 · offline synthetic study · Rust 1.89.0 on Windows x86-64

The [R7s affine solver](SML-TUTOR-R7S-AFFINE.md) failed on 36 functions
that depend on the product of two bits. The optional
[`Bank::learn_adaptive`](../crates/sml-core/src/tutor_rust_r6/curriculum/affine/adaptive.rs)
recovers all 36. It selects a rule from three supplied families. The
experiment measures selection queries and exact recovery on byte pairs.
It does not establish a speedup, open-ended rule discovery or persistence
between sessions.

## Decision procedure

1. Use the existing affine solver with a limit of 64 selection queries.
   An unresolved search stops. A provisional nomination gets up to 24
   additional checks before the final exam.
2. To choose those checks, replay the observations for every assignment
   of guard, polarity and operation leaves. Screen assignments with the
   full quadratic system, then try each of the 105 possible single
   products on surviving assignments. Prefer a fresh point where a
   compatible competitor can disagree, including on the outer branch.
   After those alternatives disappear, keep probing informative inner
   points for more complex rules. The challenge order is
   (0x05a3 + 22933n) modulo 65536. Both permutations skip TRAIN and DEV.
3. If an observation contradicts the provisional rule or no assignment
   survives, fit an affine rule plus one product. Reuse the competitors
   and their updated equations when available. Reserve up to 12 fresh
   inner checks for a nomination at this stage.
4. Only a further contradiction or empty pool permits a full quadratic
   fit. Add the observations missing from the initial screening systems.
   Every stage shares one budget of 192 distinct target queries. Running
   out of evidence never licenses expansion.
5. Freeze at most one candidate for examination. The examiner compares
   all 65,536 outputs or stops at the first discrepancy. It cannot send
   counterexamples to the selector. A complete reference remains necessary.

A fixed product is XORed into the right-hand side of the affine equations.
The full model has 121 effective coefficients over GF(2), consisting of
15 linear terms, an intercept and 105 square-free pair products. A row
fits in a u128, leaving the guard coefficient unused and bit 127 for
the right-hand side. `Predicate::interactions()` reports the original bit
indices, with b in 0–7 and a in 8–15. The same 16 KiB route cache works
for every degree. R7s `Bank::learn` stays affine.

## Results on four verified R6 operations

The [tests](../crates/sml-core/src/tutor_rust_r6/curriculum/affine/adaptive/tests.rs)
construct 144 distinct targets from the same verified fixtures as R7s.
Each family uses 36 assignments of three operation leaves. The direct
control runs the full quadratic solver from the start under the same
192-query cap. Both arms use the same final examiner.

| Family | Exact in each arm | Direct queries | Adaptive queries by stage | Adaptive total | Peak per target |
| --- | ---: | ---: | ---: | ---: | ---: |
| Parity of a₀, a₁, a₂ | 36/36 | 4,580 | 1,664 + 0 + 0 | 1,664 | 48 |
| a₀ AND a₁ | 36/36 | 4,568 | 824 + 588 + 0 | 1,412 | 41 |
| Two products with parity | 36/36 | 4,554 | 860 + 142 + 3,554 | 4,556 | 135 |
| a₀ AND a₁ AND a₂ | 0/36 | 4,626 | 939 + 231 + 3,456 | 4,626 | 134 |

The two-product rule uses (a₃ AND b₁) XOR (a₀ AND a₇) XOR b₅, with
the outer leaf selected when b₆ is clear. The other three families use
the outer leaf when b₀ is set. Every accepted fit returns the expected
interaction indices. Each successful row requires 2,359,296 exam
comparisons per arm. The adaptive examiner rejects all 36 cubic
nominations after 240 comparisons in total.

For one product, (4,568 − 1,412) / 4,568 gives 69.09% fewer selection
queries. For two products the adaptive procedure costs two extra queries
across the panel. On parity, the 24 checks per target increase the
original R7s cost from 800 to 1,664. Screening and replay require extra
CPU and memory even when a label is reused.

Within each successful family, freezing the first learned predicate and
rebinding its leaves to the other 35 functions takes 105 additional
selection labels and 2,293,760 cached exam comparisons. The tests also
evaluate each returned skill directly across the entire domain.

## Position sweeps on constant leaves

These are separate diagnostic tasks with four constant outputs. For
each guard position, try every unordered pair among the other 15 bits.
The first sweep uses the outer value 3 when the guard is set, and the
pair product otherwise.

| Selector | Exact | Refuted | Selection queries |
| --- | ---: | ---: | ---: |
| Direct quadratic | 1,680 | 0 | 211,146 |
| Initial inner-only challenges | 1,674 | 6 | 67,986 |
| Challenges across both branches | 1,680 | 0 | 67,865 |

The six refutations motivated the two-branch change. The corrected
result on this sweep is exploratory. One regression uses guard bit 1
with product bits 5 and 15. The tests retain the initial policy as a
control and require the corrected solver to recover the pair.

A second sweep after that change reverses the polarity, changes the
leaves to 1, 2 and 3, and XORs the product with the parity of the input
masked by 0xa55a. All 1,680 fits recover the expected pair and linear
mask after removing the guard. They take 67,260 queries in total, at
most 50 per function. These finite sweeps cover positions for the given
patterns. They do not exhaust all masks, leaf functions or higher degrees.

## Reproduction

Run from the repository root. The two longer position sweeps require
`--include-ignored`. Further tests cover product packing, repeated-query
prevention across all three stages, budget exhaustion, impossibility,
and withheld mutations that must never trigger another search.

```bash
cargo test --locked -p sml-core --lib curriculum::affine -- --include-ignored --nocapture --test-threads=1
```

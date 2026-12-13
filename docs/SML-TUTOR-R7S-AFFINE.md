# SML-TUTOR R7s — learning an affine branch and reusing its routing

13 December 2026 · offline synthetic study · Rust 1.89.0 on Windows x86-64

The [R7q tree](https://github.com/Memorithm/SML-GENIUS/pull/1248) and
[R7r loop](https://github.com/Memorithm/SML-GENIUS/pull/1250) experiments
left 36 three-bit parity functions unresolved. The separate
[R7s solver](../crates/sml-core/src/tutor_rust_r6/curriculum/affine.rs)
recovers all 36 using a supplied affine predicate family. The inferred
coefficients of the first function transfer to the other 35. The choice
of grammar is informed by that benchmark. The experiment does not show
autonomous grammar invention or persistent cross-session learning.

## Selection

Rebuild synthetic R2, R3, R6 and R7g fixtures through the native bank
verifier. Only the four R6 operations are leaves. Pack the two input
bytes as p = 256a + b. One bit of p, with either polarity, selects the
outer leaf. Otherwise a binary affine form selects between two distinct
inner leaves. The guard bit is constant in this branch and can be absorbed
into the intercept. There are 15 remaining coefficients plus one intercept.

Maintain 16 × 2 × 6 × 4 = 768 linear systems over GF(2). The six unordered
inner pairs suffice because swapping their leaves complements the intercept.
The outer leaf can repeat an inner operation. A label identifying exactly
one inner leaf adds one equation. If both leaves give that label it adds
no constraint. If neither gives it the system is eliminated. A guard hit
only checks the outer leaf. Forward elimination detects contradictions.
Back substitution sets any free variables to zero.

Visit points in the existing R7 permutation (0x1234 + 40503n modulo 65536).
Never query TRAIN or DEV. Inspect predictions before asking for a label.
If an affine row is independent of the current equations, both inner
answers are possible. Query only on disagreement, up to 64 distinct
coordinates. An earlier unanimous prediction remains unanimous when the set
shrinks. Stop at one full-rank system or when all surviving functions agree
everywhere, including the withheld points. Abstain on an empty set, remaining
ambiguity or an exhausted query budget with unresolved disagreement.

The examiner checks a single frozen program in byte-pair order. It may
refute the program but cannot send labels back to the selector. A callable
skill requires exact equality on all 65,536 inputs. A full reference table
is required for this step even when selection used very few observations.

## Replay and transfer

Enumerate ordered triples i,j,k of R6 leaves with i different from j and
j different from k. Select k on an outer hit. Otherwise select i on an
inner hit and j on a miss. The [tests](../crates/sml-core/src/tutor_rust_r6/curriculum/affine/tests.rs)
check distinctness of all 108 reference tables from the following families.

| Family | Outer condition | Inner condition |
| --- | --- | --- |
| Original | b odd | Odd parity of the three low bits of a |
| Shifted | Bit 6 of b clear | Even parity of the seven bits selected by masks 0xa5 on a and 0x93 on b |
| Nonlinear control | b odd | Both low bits of a set |

The first original triple (0,1,0) takes 24 labels from 53 inspected
coordinates. The learned guard selects on odd b. The inner mask is 0x0700
with the intercept set, consistent with the canonical inner leaf order.
Freeze the predicate alone. Rebinding tries 12 ordered inner pairs and
four outer leaves, hence 48 systems. Each target starts afresh.

| Tasks | Exact | Selection labels | Max per task | Coordinates inspected | Exam comparisons |
| --- | ---: | ---: | ---: | ---: | ---: |
| Original first task | 1/1 | 24 | 24 | 53 | 65,536 |
| Remaining original, fresh fit | 35/35 | 776 | 24 | 1,939 | 2,293,760 |
| Remaining original, rebind | 35/35 | 105 | 3 | 105 | 2,293,760 |
| Shifted, rebind original | 0/36 | 108 | 3 | 108 | 0 |
| Shifted, fresh fit | 36/36 | 827 | 36 | 2,844 | 2,359,296 |
| Nonlinear, fresh fit | 0/36 | 788 | 23 | 1,992 | 168 |

For the 35 follow-ups, selection uses (776 − 105) / 776 = 86.47% fewer
labels. Every shifted target eliminates all original-predicate bindings.
Every nonlinear control produces a unanimous wrong function that the
examiner rejects. Even agreement across a whole version space depends on
the target being expressible in that space.

## Verification cost and limits

Preparing the frozen predicate evaluates its region once per input and
packs four two-bit codes into each byte of a 16,384-byte vector. Across
35 complete exams, 65,536 region evaluations at preparation plus 2,293,760
cache reads replace 2,293,760 direct region evaluations. All 2,293,760
label comparisons remain. This accounts only for exam routing. There is
no timing, end-to-end speedup or resource-efficiency claim. The returned
skills evaluate the predicate directly and are rechecked independently
against every reference byte. The cache contains no output labels.

Additional checks compare elimination with brute force over all 6,561
partial three-bit labelings, exercise every guard bit in both polarities
with dense masks, reject a withheld-coordinate mutation through both paths
and test collisions and budget exhaustion. No live teacher, external memory
update or production admission is involved.

```bash
cargo test --locked -p sml-core --lib curriculum::affine -- --nocapture --test-threads=1
```

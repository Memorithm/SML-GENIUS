# SML-TUTOR R7v — learning a conjunction and reloading its routing

14 December 2026 · offline synthetic experiment · Linux, Rust 1.89.0

## Scope and algorithm

[Bank::learn_conjunction](../crates/sml-core/src/tutor_rust_r6/curriculum/affine/conjunction.rs)
is a separate choice of grammar. A bit of either polarity selects the outer
operation. The inner branch selects between two operations using a single
AND of 3 to 15 unnegated bits. The degree, participating bits, guard and
operations are unknown. This does not cover arbitrary polynomials or
automatically choose between R7u and R7v.

For each of 16 × 2 × 12 × 4 = 1,536 assignments, keep the intersection
U of informative positive inputs, excluding the guard, and a list of
negative inputs. Identical operation outputs provide no routing evidence.
A feasible mask is a subset of U with at least three bits and at least
one bit outside every negative input. Adding bits within U preserves
these constraints. Hence a positive answer at p is possible exactly when
U AND p is feasible. A negative answer is possible exactly when U has a
bit outside p. This avoids listing the 32,647 possible masks per guard.
A singleton assignment can stop early when deleting any one bit from U
violates feasibility. Tests compare votes with explicit six-bit enumeration.

Ask only on disagreement. Inspect the first 16 points with more than two
zeros in the R7 permutation, then points with zero, one and two zeros,
then the rest. Never query TRAIN or DEV. Stop unresolved at a further
disagreement after 192 labels or when hidden points still distinguish
candidates. Examine at most one nominee, without returning exam feedback.

## Results on verified synthetic R6 leaves

Each row uses 36 assignments and the outer operation on odd b. The mask
uses bit positions in (a << 8) | b. Counts refer to selection alone.

| Mask | Degree | Exact | Total labels | Peak labels | Transfers after reload |
| --- | ---: | ---: | ---: | ---: | ---: |
| 0x0700 | 3 | 36/36 | 1,035 | 45 | 35/35 |
| 0x0f00 | 4 | 36/36 | 1,398 | 52 | 35/35 |
| 0x5554 | 7 | 36/36 | 1,326 | 50 | 35/35 |
| 0xabfe | 12 | 36/36 | 1,584 | 68 | 35/35 |
| 0xfffe | 15 | 36/36 | 1,788 | 81 | 35/35 |

The four-bit family was a negative control for [R7u](SML-TUTOR-R7U-CUBIC.md).
The first dense-first trial took 2,182 labels on that family. The query
order was adjusted on these panels, so the results are exploratory.
Each accepted fit still needs all 65,536 exam comparisons. At high degrees
different operations may be indistinguishable. Exact output agreement
does not guarantee unique recovery of the generating program. A separate
constant-leaf test checks the actual mask at every degree with a reversed
guard. No wall-time or generalization claim.

## Routing record

[Predicate::to_record and from_record](../crates/sml-core/src/tutor_rust_r6/curriculum/affine/record.rs)
use 57 bytes. The first 25 contain R7V1, a two-byte guard, one polarity
byte, a two-byte product and 16 bytes of linear and quadratic coefficients.
Integers are little-endian. SHA-256 covers these 25 bytes and detects
corruption without authenticating the writer. Tests reject all 456
single-bit mutations, truncation and malformed records with recomputed hashes.

The caller handles storage. A decoded predicate reconstructs its routes
locally. It supplies neither leaf assignments nor permission to skip an
exam. The four-bit disk roundtrip rebinds the remaining 35 targets using
105 labels plus 2,293,760 exam comparisons. No live model or automatic
cross-session memory update is involved.

```bash
cargo test --locked -p sml-core --lib curriculum::affine -- --include-ignored --nocapture --test-threads=4
```

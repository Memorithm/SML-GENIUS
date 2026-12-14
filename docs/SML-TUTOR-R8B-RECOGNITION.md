# SML-TUTOR R8b — recognizing a stored function without its key

14 December 2026 · offline synthetic study · Rust 1.89.0 on Linux

[R8a](SML-TUTOR-R8A-NOTEBOOK.md) plays an exact binding when the caller
supplies a key. The [recognizer](../crates/sml-core/src/tutor_rust_r6/curriculum/affine/memory/paged/notebook/recognition.rs)
addresses the missing-key case. It asks for selected outputs and proposes
a stored function. It cannot infer which of two identical tasks a caller
intended. A proposal alone provides no evidence of exact agreement with a
previously unseen task.

## Construction and query

1. After reload, take only the latest binding for each key. Deduplicate
   identical predicate ordinals and operation triples. Discard the keys.
   Compile a decision tree from the predictions of those functions,
   without target labels. The index borrows the notebook and is rebuilt
   after further study. It adds no bytes to the serialized generation.
2. At each node, consider the permutation of 16-bit inputs given by
   (40503 × n + 4660) modulo 65536. Exclude TRAIN and DEV. Both strategies
   abstain if they find no split in the first 4,096 positions or reach
   depth 64 with several remaining bindings.
3. FirstDisagreement uses the first non-unanimous prediction. Balanced
   considers the first 64 positions, then takes the first later split if
   needed. It minimizes the sum of squared answer counts, breaking ties
   in permutation order. Dividing this score by the pool size gives the
   expected number of survivors under a uniform prior over bindings.
   Stop scoring a losing input once its partial cost reaches the current
   best. Stop searching on an even split across the four possible outputs,
   allowing a difference of one in group sizes.
4. During nomination, descend only the branch matching each answer. A
   previous question cannot split that branch again. Missing branches
   yield Outside and insufficient budget yields Unresolved. The public
   recognize method validates a complete reference and examines a single
   nominee with the same exhaustive examiner as R7. Failure ends the
   attempt. Neither path mutates the notebook.

## Measured tradeoff

The [replay](../crates/sml-core/src/tutor_rust_r6/curriculum/affine/memory/policy/mixed/tests/notebook.rs)
uses the 2,520 active targets of the R8a study before and after the
160 changes. Each generation has 2,448 different binding codes. In all
four runs the test withholds the key and permits only individual queries
until the proposal is frozen. It then verifies all 65,536 outputs per
target, for 165,150,720 comparisons per run.

| Generation | Selection | Build predictions | Questions | Mean | Maximum | Exact |
|---|---|---:|---:|---:|---:|---:|
| Initial | First disagreement | 143,050 | 19,780 | 7.85 | 12 | 2,520 |
| Initial | Balanced | 707,602 | 16,860 | 6.69 | 9 | 2,520 |
| After four rounds | First disagreement | 142,240 | 19,803 | 7.86 | 13 | 2,520 |
| After four rounds | Balanced | 866,809 | 16,990 | 6.74 | 9 | 2,520 |

Balanced used 14.76% fewer answers initially and 14.20% fewer after
the changes, each relative to the first disagreement on the same
bindings. The tree required 4.95 and 6.09 times as many internal
predictions to build, including partitioning. Reuse amortizes that work.
No wall-clock speedup was measured. The R7z comparison of 20,250
questions includes operation assignments outside the archived set, so
the entire difference from R7z cannot be attributed to question order.

The tests cover distinct keys with identical bindings, inactive revisions,
a missing answer branch, zero budget, a difference visible only on a
withheld coordinate, and a hidden mutation rejected on the first exam
comparison. The evaluation is closed-set recognition with synthetic
operation tables. The 2,520 successes test previously admitted functions.

```bash
cargo test --locked -p sml-core --lib notebook -- --include-ignored --nocapture
```

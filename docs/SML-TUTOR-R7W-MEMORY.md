# SML-TUTOR R7w — cumulative rule recall and regression checks

14 December 2026 · offline synthetic study · Linux, Rust 1.89.0

## What is retained

[Memory](../crates/sml-core/src/tutor_rust_r6/curriculum/affine/memory.rs)
accepts a skill after an exact exam against the same operation bank.
The first binding of a predicate becomes its regression witness. Repeated
predicates leave that witness unchanged. Equality is structural. Different
encodings of equivalent functions may occupy separate slots. Capacity is
64 predicates. Admission fails at capacity without evicting earlier rules.

A generation contains the four-byte R7W1 header and 92 bytes per rule.
Each entry contains a [57-byte R7v record](SML-TUTOR-R7V-CONJUNCTION.md),
three operation indices and a SHA-256 digest of the 65,536 outputs in
ascending byte-pair order. The five-rule file is 464 bytes. Keep its
32-byte generation digest separately. It detects unintended changes when
the caller retains a trusted copy. It does not authenticate the author.

Use `remember` for admission, `save_new` to write a fresh path, and
`Memory::load` with that generation's digest. The writer refuses to
replace existing files and syncs before returning the digest. Interrupted
writes can leave an incomplete new file. Loading validates the whole
snapshot and recomputes every witness before exposing the collection.
`regressions` returns the zero-based indices of witnesses affected by a
proposed replacement bank. This checks only saved bindings. It cannot
detect every possible change to unused operations.

## Recall

For a new complete reference, `recall` compares all 48 ordered bindings
per predicate under one 64-query disagreement budget. It receives no
rule identifier. TRAIN and DEV labels are withheld from selection.
The examiner receives at most one nominee. Failure never triggers another
exam or modifies the memory. The caller chooses when to learn new rules
and save or load generations. No production service is connected.

## Retention experiment

The [tests](../crates/sml-core/src/tutor_rust_r6/curriculum/affine/memory/tests.rs)
use the five R7v masks 0x0700, 0x0f00, 0x5554, 0xabfe and 0xfffe in that
order. Learn the first of 36 assignments from each family. After each
insertion restore the serialized collection and query every lesson seen
so far. All 1 + 2 + 3 + 4 + 5 = 15 replays pass, including 10 checks of
earlier lessons. Write the final generation to disk, drop the collection,
reload it and test the remaining 35 assignments of each family.

| Selection procedure | Exact follow-ups | Labels | Final comparisons |
| --- | ---: | ---: | ---: |
| Learn the conjunction from scratch | 175/175 | 6,952 | 11,468,800 |
| Joint recall without a rule ID | 175/175 | 979 | 11,468,800 |
| Rebind with the correct predicate supplied | 175/175 | 549 | 11,468,800 |

Joint recall uses at most eight labels per follow-up. It saves
(6,952 − 979) / 6,952 = 85.92% of selection labels over relearning.
These counts exclude initial training, witness hashing and reload checks.
Every successful follow-up still needs a complete reference and 65,536
comparisons. The results describe these five synthetic families only.
They establish neither a runtime speedup nor open-ended continual learning.

Separate controls cover mixed affine, quadratic, cubic and conjunction
rules, a hidden-point mutation, duplicate and foreign admissions, capacity,
an older generation with the wrong digest, truncation, duplicate records,
corrupted leaf indices and mismatched witnesses. Two injected operation
changes localize first to index 2 and then to indices 0 and 2. A failed
restore leaves the existing memory usable.

```bash
cargo test --locked -p sml-core --lib curriculum::affine::memory -- --nocapture
```

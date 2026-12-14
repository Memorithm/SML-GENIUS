# SML-TUTOR R7q — synthesizing small decision trees from counterexamples

13 December 2026 · offline exploratory experiment · Rust 1.89.0 on Windows x86-64

With four internal nodes, the [solver](../crates/sml-core/src/tutor_rust_r6/curriculum/synthesis.rs)
recovers 108 of 148 distinct synthetic functions. Every returned router agrees
with its reference on all 65,536 inputs. The examiner has the **entire**
reference table. Its choice of counterexample conveys information. Label
counts here cannot be compared directly with the observation budgets in
[R7o](https://github.com/Memorithm/SML-GENIUS/pull/1246) or
[R7p](https://github.com/Memorithm/SML-GENIUS/pull/1247).

## What the learner chooses

Restore synthetic R2, R3, R6 and all three R7g banks with the existing verifier.
Retain only the four verified R6 operations as leaves. Each leaf runs once
on the original inputs. Search the shape, predicates, orientations and leaves
of a binary tree. Count internal nodes across both branches. The search
vocabulary contains all 16 individual input bits and unsigned `a < b`.
There is no parity-of-two predicate. The vocabulary and test families were
chosen with knowledge of the benchmark.

Start with the first eight R7 observation coordinates. For each label, keep
a bit in every compatible leaf and every true predicate. A leaf covers a
subset when its compatibility mask includes every bit of that subset.
Otherwise try each nonconstant split and every allocation of the remaining
node budget. The two sides have disjoint observations and independent leaf
choices. Skipping constant splits loses no minimum solution because removing
such a node preserves observed outputs. Cache failed subsets only within one
fit. Increase the budget from zero to four to minimize node count.

The examiner scans the candidate in ascending order of `256*a+b`. Return
the first discrepancy to the learner and refit from all evidence. Any
discrepancy is new because each proposal matches every previous observation.
After 64 labels the examiner can still certify a final proposal. A further
discrepancy yields `Limit`. If no tree fits the evidence, return
`Inconsistent`. Only `Exact` exposes an executable router. Its minimality
follows because a smaller exact tree would have fit the final evidence too.
No write to long-term memory, admission, external teacher or training occurs.

## Measurements

For each branch family, odd b selects operation k. Otherwise the inner
condition selects i when true and j when false. Enumerate i, j and k in
0..3 inclusive with i different from j and j different from k. The loop
control repeats one operation up to three times, stopping after an update
when the new value is below b. The test checks distinctness within and
across families by full tables.

| Inner condition or control | Targets | 1 node | 2 nodes | 3 nodes | 4 nodes | 4 nodes, seeds only |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| a < b | 36 | 0 | 36 | 36 | 36 | 0 |
| Bit 4 of a is clear | 36 | 0 | 36 | 36 | 36 | 30 |
| Low two bits of a differ | 36 | 0 | 0 | 0 | 36 | 0 |
| Low three bits of a have odd parity | 36 | 0 | 0 | 0 | 0 | 0 |
| Early stopping | 4 | 0 | 0 | 0 | 0 | 0 |

Cells count exact reconstructions at each maximum size. In the last column
the examiner may reject a proposal but cannot feed back any counterexample.
In the four-node feedback arm, no task exhausted the label budget. All 40
unsolved tasks had incompatible evidence within this grammar.

| Four-node feedback arm | Labels including seeds | Maximum per target | Examiner comparisons |
| --- | ---: | ---: | ---: |
| Comparison | 366 | 11 | 2,380,986 |
| Bit 4 | 294 | 9 | 2,359,326 |
| Two-bit parity | 495 | 15 | 2,388,423 |
| Three-bit parity | 608 | 19 | 67,570 |
| Early stopping | 32 | 8 | 0 |

Comparisons count candidate checks through the first mismatch or the end
of each scan. They exclude seed reads, bank verification and the separate
test of the prediction API. The four loops already fail on the seeds.
This is a finite synthesis result with supplied predicates and an exact
examiner. It establishes neither general control-flow discovery nor
retention across lessons.

## Reproduction

The [tests](../crates/sml-core/src/tutor_rust_r6/curriculum/synthesis/tests.rs)
check the tables above, wrong bank order, incomplete and oversized references,
a final-byte discrepancy, the 64th evidence bit and both nesting directions.
An independent bottom-up enumeration compares minimum sizes or infeasibility
for all 256 Boolean functions on three variable bits through four nodes.

```bash
cargo test --locked -p sml-core --lib curriculum::synthesis -- --nocapture --test-threads=1
```

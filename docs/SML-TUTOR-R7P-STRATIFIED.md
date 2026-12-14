# SML-TUTOR R7p — checking a provisional program across control regions

13 December 2026 · exploratory local CPU experiment · Rust 1.89.0 on Windows x86-64

At eight observations, 87 wrong unique nominations survive instead of 633
across 30,720 target/pool pairs, with the same 20,411 exact identifications.
The decrease is 546 / 633 = 86.26%. All 546 move to **no match**.
This is a change in rejection behavior. The search covers the same functions.

## Protocol

The [test module](../crates/sml-core/src/tutor_rust_r6/curriculum/control/stratified.rs)
uses the synthetic R2, R3 and R6 fixtures and induces all three R7g banks.
It runs the native bank verifier and the six-call search from
[the R7n/o revision](https://github.com/Memorithm/SML-GENIUS/commit/91da67415e9f72e69d67fa474d2d778070cdad1c).
There are 497 hypotheses. Of the 120 strict targets, 80 are representable.
The examiner compares a nomination with the complete 65,536-byte target.
The experiment uses no physical archive, teacher call or persistent memory update.

Both policies choose exactly the same minimax queries while multiple candidates
survive. R7o takes the next unused point after a unique match. R7p then takes
the least visited available region, breaking ties by pool order. The four regions
cross the parity of b with the truth value of a < b. Count all queries from
the start. Only reveal the selected label after choosing a coordinate.
These predicates were chosen with knowledge of the benchmark.

A true candidate cannot be removed by correct observations. If the sole
candidate is wrong, it can only survive or be eliminated. No other candidate
can return. Therefore identical exact and ambiguous counts on a common pool
are an invariant. At 32 observations both policies consume the same pool,
so every count must agree. The test checks these properties for each pool.

## Disjoint coordinates

Use the [R7o SHA-256 order](SML-TUTOR-R7N-CONTROL.md) excluding TRAIN, DEV
and the 32 initial probes. Replay pools 0–63 and check all 320 rows of the
[existing CSV](research/evidence/sml-tutor-r7-20261213/pools.csv) for the
fixed and active baselines. R7p reduces the 155 wrong nominations at eight
probes to 11 with 5,074 exact. Then use pools 64–319. Each contains 32 new
coordinates. The same targets recur, so rows count pairs, not new functions.

| Probes | Exact both | Wrong R7o | Wrong R7p | Ambiguous both | Unmatched R7o | Unmatched R7p |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 0 | 909 | 909 | 29,768 | 43 | 43 |
| 4 | 20,411 | 2,442 | 699 | 73 | 7,794 | 9,537 |
| 8 | 20,411 | 633 | 87 | 70 | 9,606 | 10,152 |
| 16 | 20,411 | 61 | 18 | 69 | 10,179 | 10,222 |
| 32 | 20,411 | 14 | 14 | 69 | 10,226 | 10,226 |

At eight probes 110 pools improve, 133 tie and 13 worsen. For a separate
negative control replace the nested inner comparison by the test
`a & 16 == 0`. After exclusions, all 36 distinct targets are outside the
hypothesis set. On the same fresh pools, wrong nominations fall from 586
to 287 out of 9,216 at eight probes. There are zero exact identifications.

## Changing the pool itself

Starting after pool 319, take the first 2,048 coordinates per region.
Partition these same 8,192 distinct points into 256 pools in two ways.
Mixed pools use consecutive groups of 32 retained points. Balanced pools
take eight successive points per region. Sort within each pool by SHA-256
of ASCII `sml-tutor-r7p-order-v1`, one zero byte and bytes a and b.
The independent ordering was added after observing that occurrence ranks
drifted between regions. In the initial construction order, R7o made
5,296 errors at eight probes on balanced strict pools. The independently
ordered result is 358. Both comparisons are exploratory.

| Targets | Partition | Probes | Exact both | Wrong R7o | Wrong R7p | Ambiguous both |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Strict | Mixed | 8 | 20,351 | 582 | 91 | 139 |
| Strict | Balanced | 8 | 20,457 | 358 | 69 | 23 |
| Strict | Mixed | 32 | 20,351 | 27 | 27 | 138 |
| Strict | Balanced | 32 | 20,457 | 0 | 0 | 23 |
| Bit 4 | Mixed | 8 | 0 | 514 | 260 | 0 |
| Bit 4 | Balanced | 8 | 0 | 469 | 354 | 0 |

Balancing reduces errors on the strict set but raises R7p errors from
260 to 354 for the bit-4 control at eight probes. Retain the exhaustive
exam before accepting any program. There is no general error guarantee,
grammar discovery or admission change. The policy is compiled only for tests.

## Reproduce

Run from the repository root with Rust 1.89.0. The ordinary suite exercises
region selection and a single hidden contradiction. Run the longer experiment
explicitly to recompute the comparisons and verify the stored reference.

```bash
cargo test --locked -p sml-core --lib control::stratified -- --include-ignored --nocapture --test-threads=1
```

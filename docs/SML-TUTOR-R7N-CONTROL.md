# SML-TUTOR R7n and R7o — reusing a branch and identifying its arms

13 December 2026 · exploratory, local CPU replay · no new teacher call or write to memory

At eight observations per target the active policy identifies 80 of 120
functions, with 40 unmatched and zero wrong identifications. Fixed order
identifies 57 with 23 ambiguities and 40 unmatched. The improvement depends
on explicitly introducing two kinds of conditionals into the search space.
The frozen R7g memory alone covers none of the 120 strict targets.

## Evidence and limits

The input is the [original physical archive](SML-TUTOR-R7H-PHYSICAL-REPLAY.md)
from [RemoteOps run 46973967691](https://github.com/Memorithm/RemoteOps/actions/runs/46973967691),
attempt 3, artifact 15660275802. Rust 1.89.0 on Linux x86-64, one CPU
for execution, network sockets disabled during replay, temporary copy only.
The [RemoteOps verifier](https://github.com/Memorithm/RemoteOps/blob/513c28fa721d99142596a1709e6ef3f2b2a1dd08/ops/sml-tutor/r7h-archive-replay.py)
checked the ZIP, inventory, HEAD and all 299 files before and after.
Both native and interpreted outputs must agree with the independent oracle
on all 458,752 skill/input pairs. The unmodified R7h executable at
`3598caf0a3a1e8823c336471e0b45ec22b444532` produced the first line of the
[retained aggregate output](research/evidence/sml-tutor-r7-20261213/control.txt).
The [independent Dell replay](https://github.com/Memorithm/RemoteOps/actions/runs/49135394954)
and the new executable without options give the same 211 bytes. The other lines
are measurements on the candidate based on
`aaf8522866c86faf2b7692f0b8dcc3205aa9a0bb`.

The earlier two-stored-call result is 20 versus 53 reachable functions,
0 versus 15 hits among 64 triples. The native [matched-cost diagnostic](SML-TUTOR-R7H-MATCHED-BUDGET.md)
recovers 351 versus 417 functions at budget six with 51 triple hits each.
All six budgets agree with the earlier offline calculation. Every budget
compares entire sets for the two ablations. Adding just the branch recovers
the enriched set. Adding only composition and repetition recovers baseline.

## R7n · What does the archived branch buy?

Use the four original R6 operations indexed 0 through 3. Keep b unchanged.
Generate targets from the reference semantics, independent of the search.
For each ordered i, j, k with j different from k, set x = i(a,b).
The first two families choose j(x,b) on an even test value and k(x,b)
otherwise. The other families use the definitions below. Deduplicate each
family by the complete 65,536-byte output table. Exclude all seven singles
and the original 64 triples and 256 quadruples. Reject any overlap between
the resulting families. Each hit is equality on the full domain.

| Family | Definition or test | Distinct before exclusion | Eligible | R6 hits | R7g hits | Strict |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| operand | parity of b | 48 | 48 | 0 | 4 | 44 |
| state | parity of x | 40 | 40 | 4 | 4 | 36 |
| early_stop | one to three iterations of i, stop after an update when x < b | 4 | 4 | 0 | 0 | 4 |
| nested | odd b selects k, otherwise a < b selects i and the remaining inputs select j, all on (a,b) | 48 | 47 | 0 | 0 | 36 |
| Total | at most six R3 calls | 140 | 139 | 4 | 8 | 120 |

All four extra hits apply the stored branch (j,k) = (0,2) after one prefix.
All four common hits use i = 3, which always produces an even x. The
strict diagnostic removes exact reuse, constant parity, loops missing any
of the three iteration lengths, and nested choices with i = j, respectively.
Both memories score 0/120. The exclusions are post hoc. The ceiling constrains
the candidate programs. Some reference expressions cost more, for example
three iterations of operation 2 cost nine. A miss cannot establish
impossibility outside this budget and grammar.

## R7o · Can observations identify the choice?

Build hypotheses from verified native tables before looking at control
targets. Generate all ordered triples with different outgoing operations
and prefix cost plus maximum child cost at most six. Each arm contains the
previous set. Deduplicate by full table.

| Arm | Available operations | Distinct tables | Exact with 32 probes |
| --- | --- | ---: | ---: |
| frozen | R7g closure | 417 | 0 |
| operand | also rebind both children of a branch on b parity | 461 | 44 |
| operand_state | also permit branching on x parity | 497 | 80 |

The 44 and 36 additions coincide exactly with the strict operand and state
families. This measures identification within a deliberately supplied grammar.
It gives no evidence of discovering a predicate or learning a grammar.
The two other families are controls outside this set. No service, persistence,
deployment or speed claim follows.

Use the same R7i and R7j pool of 32 distinct points outside TRAIN and DEV.
Fixed selection consumes a prefix. Active selection minimizes the largest
remaining bucket, then the sum of squared bucket sizes, then pool order.
It chooses each query before seeing its label and keeps checking a unique
candidate. The independent examiner grades each nomination on all inputs.
Results for the 497-candidate arm are ordered as exact, wrong unique,
ambiguous and unmatched. Each row for each policy sums to 120.

| Probes per target | Fixed | Active |
| ---: | --- | --- |
| 1 | 0 / 9 / 110 / 1 | 0 / 10 / 110 / 0 |
| 4 | 22 / 11 / 63 / 24 | 80 / 11 / 0 / 29 |
| 8 | 57 / 0 / 23 / 40 | 80 / 0 / 0 / 40 |
| 16 | 57 / 0 / 23 / 40 | 80 / 0 / 0 / 40 |
| 32 | 80 / 0 / 0 / 40 | 80 / 0 / 0 / 40 |

For prefix i = 0 the parity of x differs from b at just one pool point,
(73,37), position 24 in fixed order. This explains the fixed-policy plateau.
At four active probes 11 nested conditions still receive wrong unique
nominations. Uniqueness alone cannot certify mastery. Eight is a measured
budget here, with no general safety threshold implied.

A separate local NumPy enumeration of all legal R3-budgeted sequences
without prefix pruning reproduced both ablations, all six budgets and
all 120 family/arm/policy/observation cells. In separate disposable copies,
the examiner rejected one-byte changes to HEAD, the branch TRAIN file,
composition lineage and the repetition request before printing a verdict. The Rust regression exercises
the public evaluator on synthetic banks, the cost cap and choice of
predicate, early stopping on every input, wrong bank ordering, false
nominations and agreement when the entire pool is exhausted.

## Sensitivity to the observation pool

The first pool gives an optimistic picture of false nominations. Repeat
the operand_state experiment with [64 disjoint pools](research/evidence/sml-tutor-r7-20261213/pools.csv).
Use all 120 strict targets each time. Each policy therefore evaluates
7,680 target/pool pairs per budget, including 5,120 in-grammar pairs.
The 64 repetitions share targets and must not be counted as new functions.

| Probes | Exact fixed | Exact active | Wrong fixed | Wrong active | Ambiguous active | Unmatched active | Pools with active errors |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 0 | 0 | 327 | 307 | 7,363 | 10 | 28 |
| 4 | 2,599 | 5,073 | 596 | 746 | 47 | 1,814 | 60 |
| 8 | 4,248 | 5,074 | 132 | 155 | 46 | 2,405 | 33 |
| 16 | 4,803 | 5,074 | 2 | 13 | 46 | 2,547 | 3 |
| 32 | 5,074 | 5,074 | 0 | 0 | 46 | 2,560 | 0 |

At eight probes, active selection recovers 826 more functions across the
pools, but makes 23 more wrong unique nominations. Going from eight to 32
removes all 155 observed active errors without increasing the exact count.
Forty out-of-grammar targets per pool have no match by then. The remaining
46 ambiguities occur in two pools. A selected program should remain
provisional until independent verification. The result provides no bound
on error on another pool or another domain.

For replication, discard TRAIN, DEV and the initial 32 points. For each of
the remaining 65,472 coordinates, encode the bytes a then b. Prefix them
with ASCII `sml-tutor-r7o-robustness-v1` followed by one zero byte. Sort
coordinates by the resulting SHA-256 digest in ascending byte order.
Split the first 2,048 points into consecutive blocks of 32, keeping that
order for the fixed policy and for active tie breaking. Reuse the same 497
hypotheses and strict families. A separate Rust test harness using the
synthetic banks and the policy functions reproduced all 320 CSV rows
from the independent Python calculation. The CSV SHA-256 is
`9ec4097adffa91cbbfc9f79fd49a5874af3203922b89591bf027ab13e5e70c2e`.

## Reproduction

Use an isolated disposable CPU workspace. Follow the archive verification
instructions in the R7h note. With the extracted directory in COPY, the
original ZIP in ZIP and the pinned verifier path in VERIFIER, run from this
source revision with Rust 1.89.0. The first PASS marker is specific to R7h.
Compare the entire output for the extended diagnostic.

```bash
set -euo pipefail
umask 077
out=$(mktemp)
trap 'rm -f -- "$out"' EXIT
python3 -I -B "$VERIFIER" verify "$ZIP" "$COPY"
cargo run --locked --release -p sml-tutor --example sml_tutor_r7g_replay -- "$COPY" --control > "$out"
python3 -I -B "$VERIFIER" verify "$ZIP" "$COPY"
cmp docs/research/evidence/sml-tutor-r7-20261213/control.txt "$out"
echo "ac5d6478dd733895518be1d78c376298251393df2df49fe3964fd9aca08420ce  $out" | sha256sum -c -
```

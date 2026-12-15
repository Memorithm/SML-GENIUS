# SML-TUTOR R8m — prospective bank-aware recognition protocol

15 December 2026 · offline synthetic qualification · Rust 1.89.0

Initial implementation base: `8e67e590c224caf4d4afec7f8994d7dce2b5d133`.
This document defines the comparison before its first execution. It contains
no R8m results. Record the SHA-256 digests of this protocol, the new stream
test source and the candidate sources before running the frozen panel.

## Question and fixed candidate

[R8l](SML-TUTOR-R8L-CONTINUOUS.md) reports 42 archived candidates that survive
bounded recognition and fail the independent exam under its Balanced
policy. R8m tests a change to recognition challenges before that exam.
The learner, admission authority and certified memory maintenance stay the
same. This is an opt-in policy; the R8l methods remain the control.

The recognition tree and the first 12 positions of the dispersed permutation
are unchanged. Those positions remain subject to the existing duplicate,
TRAIN and DEV exclusions; 12 positions do not guarantee 12 teacher queries.
The permutation is `p = n * 22933 + 0x05a3`, with wrapping 16-bit arithmetic.

After nomination, the original dense sequence visits `0xffff` and the
points with each one of the 16 bits removed, in descending bit order.
Each point is followed by the same point with the nominated guard bit
cleared. There are at most 34 positions before duplicate exclusions.
For each eligible dense point, the candidate reads all four operation-bank
values. An informative point, where at least two values differ, keeps its
position. Among eligible dense points where all four values agree, keep
the first, replace the second, keep the third, and so on.

A replacement is the next unseen, non-TRAIN/non-DEV point with differing
bank values from a separate cursor over `spread.skip(12)`. That cursor
examines at most 4,096 positions in total during one screening call,
including positions discarded by eligibility checks. It is not restarted
for each replacement. If it is exhausted, use the original dense point.
The cursor inspects stored bank values only; it does not ask the teacher.
A replacement can consume a point that appears later in the dense
sequence, which is then skipped by the ordinary duplicate check.

After the dense phase, filling the remaining query slots uses an independent
iterator over `spread.skip(12)`. The shared set of asked coordinates still
prevents repeated teacher queries. No point is removed merely because
the replacement search inspected its bank values.

The coarse additional bound is `4 * (4096 + 34) = 16,520` bank-value
reads per screening call. Record the actual count as
`Observation::screening_bank_values`; do not charge these reads as teacher
responses or exam comparisons. The historical control reports zero in
this new counter. Tree construction work is a separate existing counter.

Neither policy may use exam feedback to nominate or learn a second
candidate in the same lesson. A compatible archived candidate still needs
the single independent exam. The candidate must not infer novelty or
certainty solely from unanimous operation-bank values.

## Frozen continuous-learning panel

Compare `observe_sharing_balanced` against `observe_sharing_bank_aware`
on seeds **147 and 148**, in that fixed order within the experiment.
Each test runs the Balanced arm followed by the BankAware arm. There is
no seed sweep, threshold search or replacement of an unfavorable result.

Reuse the R8l generator unchanged. Each seed has 96 proposals under eight
external keys, with proposal `i` assigned key `i % 8`. The bank has four
operations: operation 0 is zero everywhere; operation `op` in 1–3 returns
`op` exactly where `a >> 6 == op - 1`, otherwise zero. A target returns
that operation only where `b` is even and `(a & mask)` has odd parity.

The allowed masks are the 42 values in 1–63 having at least three set
bits. Keep a separate pool for each nonzero operation, select 32 masks
without replacement per operation and alternate operations 1, 2 and 3.
Initialize xorshift32 to `seed * 0x9e3779b9` with wrapping arithmetic;
use shifts 13, 17 and 5, then `swap_remove(state % pool.len())`.
Compare the complete target tables to require 96 distinct functions
within each seed before either arm executes.

The two seeds belong to the same bounded synthetic family, not independent
corpora. Calculate their overlap and union from the generated references;
do not describe the 192 proposals as 192 globally distinct functions.
The evaluator may digest complete references for provenance, but must not
give their digests, operation IDs, masks or keys to the selection algorithm.

Each arm starts with an empty notebook and keeps it throughout its 96
proposals. Each proposal may consume at most 48 recognition responses,
192 total acquisition responses and one exam of at most 65,536 comparisons.
An admission is exactly `Study(Learned)` or `Study(Reused)`. Refusals,
abstentions and known repetitions are distinct routes, not admissions.
Count every proposed target in the acquisition denominator, including
those that are refused or unresolved.

After every eight proposals, invoke `compact_three()` once, export the
snapshot, restore it, and replay every admitted historical revision on
all 65,536 inputs. Also check the latest binding and revision count for
every key. Count those latest-binding comparisons separately. A refused
proposal must leave the complete snapshot unchanged in this nonsaturated
panel. The 96 proposals cannot themselves fill the 128 rule slots.

The test asserts exact retention, valid counters and bounded work, not an
admission advantage for BankAware. A lower admission count or increased
cost remains a valid measured result. Report paired gains and losses by
proposal position, as well as the net difference. Histories can diverge
between policies, so the aggregate difference does not establish a
per-target dominance relation or isolate one causal effect.

After the final checkpoint, repeat the oldest admitted function for every
occupied key, once under that key and once under the unused key `u64::MAX`.
Require Known or a bounded recognition abstention, with no alias, rollback,
new revision or snapshot change. These references depend on each arm's
admissions and are not an identical paired repetition corpus. Record their
teacher responses, bank reads and exam comparisons outside the acquisition
totals.

## Separate adversarial controls

The recognition control panel uses two banks: the colliding R8l bank and
the existing independently restored `verified_fixture()` R6 bank. For each
bank, prepare one valid archived function and completely examine it before
inserting its binding, then save and restore the notebook before building
its recognition index. Both use `guard = {bit: 1, set: true}`,
`weights = 0x0700` and `product = 0`.

For Colliding, leaves are `[0, 1, 0]`; the independently constructed
reference returns 1 exactly when `b` is even, `a >> 6 == 0`, and
`a & 7` has odd parity, otherwise 0. For VerifiedR6, leaves are `[0, 1, 3]`;
its independent reference calls `oracle(3, a, b)` when `b` is odd and
`oracle(parity(a & 7), a, b)` otherwise.

Each bank receives 97 cases: the unchanged known function, 32 dense
single-coordinate mutations, 32 scattered single-coordinate mutations,
and 32 single-coordinate mutations at the 24 TRAIN and eight DEV points.
Dense coordinates are the 32 distinct points of the original all-ones/
one-bit-removed sequence with both guard states: `i = 16, 15, ..., 0`,
`p = 0xffff` for `i = 16`, otherwise `!(1 << i)`, then `[p, p & !1]`;
deduplicate while retaining the first occurrence. For scattered case `i`
use 16-bit wrapping `4057 * i + 0x2468`, incrementing while the coordinate
belongs to TRAIN or DEV. Each mutation changes exactly one output by
`reference[p] ^= 1`. It therefore differs from the archived function, but
need not be outside the larger operation-bank function family.

Run every case with Legacy and BankAware screening at budgets 48 and 64:
`2 * 97 * 2 * 2 = 776` control rows. Legacy is the unchanged R8c dense
screening order also used by R8l; it is not the historical mixed learner.
Teacher queries must be distinct and exclude TRAIN and DEV, including
for the hidden mutations. A compatible candidate receives one independent
full-domain exam; a contradiction during screening needs no exam. An
abstention must remain an abstention. Every known case and every mutation
must leave the notebook snapshot unchanged.

Additional non-panel controls cover unchanged transcripts with distinct
constant bank values, bounded search and original-order fallback when
the four bank tables coincide, and budgets 0, 1, 12, 16, 48, 64 and
`usize::MAX`. These checks are not added to the 776-row denominator.

A fixed development control also covers all 42 masks in increasing order
from 1 through 63 with at least three set bits. It starts from the same
restored colliding-bank archive each time: operation 1 with parity mask 7,
examined exactly on 65,536 inputs before insertion. Present operation 1
with each mask using BankAware and trace every teacher request, checking
uniqueness, TRAIN/DEV exclusion, the 48/192 response limits and the bank-read
bound. Compare the screening prefix with Legacy on the same initial
archive and reference. At least one case must start a new study after
positive bank-read work and an actually changed screening transcript;
no admission gain is required. After restoration, replay the original
archive and any newly admitted revision exactly; otherwise require an
unchanged snapshot. This exhaustively fixed development control uses
neither seed 147 nor seed 148 and is separate from the stream results.

Record an early screening contradiction, an exam-only contradiction and
an abstention separately. A different early-detection rate does not permit
a false Known result or an incorrect admission. In particular, keeping
only some unanimous dense probes may defer a contradiction to the exam;
such losses must remain visible.

Existing [R8c controls](SML-TUTOR-R8C-NOVELTY.md) are exposed regression
fixtures. Some of those panels informed the original order of challenges;
they do not become independent confirmatory evidence when replayed here.
The fixed panel's masks, seeds and thresholds must not be adjusted after
examining results. A correctness repair requires retaining the failure,
recording the changed source digests and identifying any rerun. A policy
change motivated by the revealed results needs a separately frozen future
panel.

## Cost and execution bounds

The four arms produce 384 proposal rows and 48 checkpoints. The following
are maximum logical costs, not claims about consumed work:

| Work | Maximum over the four acquisition arms |
| --- | ---: |
| Teacher responses | `384 * 192 = 73,728` |
| Independent exam comparisons | `384 * 65,536 = 25,165,824` |
| Historical comparisons after restoration | `4 * 8 * (1 + ... + 12) * 65,536 = 163,577,856` |
| Latest-binding comparisons | `4 * 12 * 8 * 65,536 = 25,165,824` |
| Periodic triple-maintenance proof comparisons | `48 * 256 * 65,536 = 805,306,368` |
| Extra BankAware screening bank-value reads | `192 * 16,520 = 3,171,840` |

Acquisition bank reads concern only the two BankAware arms. The bound for
historical comparisons assumes all proposals are admitted. Maintenance
proofs, exam comparisons, latest-binding comparisons and poststream
repetitions are not included in that historical replay count.

Use the local Rust 1.89.0 CPU runtime. First compile without executing the
new tests. The focused measurement replay then uses one test thread and a
300-second execution limit, excluding compilation. Preserve partial output
if the limit is reached and report the run as incomplete. The complete
repository quality gate and CI remain required separately. These runs
are correctness and acquisition measurements, not CPU latency or energy
benchmarks, and require no remote machine or resident service.

## Evidence schema and reproduction

The new test module is
`automatic/stream_tests/bank_aware.rs`. It reuses the unchanged R8l
`table`, `schedule`, `checkpoint`, `Target`, `Saved` and `Totals` helpers.
The existing R8l tests retain their original modes, seeds and assertions.

Each raw line starts with its record name. The fields after that name
are, in order:

```text
R8M_PROPOSAL:
seed,policy,proposal,key,revision_before,op,mask,target_sha256,route,labels,screening_labels,exam_comparisons,build_predictions,screening_bank_values,prefix_budget_exhausted,automatic_comparisons,revision_count,rules

R8M_CHECKPOINT:
seed,policy,proposals,admitted,freed,moved,maintenance_comparisons,limited,rules,snapshot_bytes,historical_comparisons,latest_binding_comparisons,snapshot_sha256

R8M_REPEAT:
seed,policy,source_key,destination_key,target_sha256,route,labels,exam_comparisons,screening_bank_values

R8M_TOTAL:
seed,policy,admitted,known,screen_unresolved,study_unresolved,outside,full,refuted,labels,peak_labels,screening,exams,build_predictions,screening_bank_values,prefix_stops,automatic_comparisons,triple_comparisons,triples,triple_limited,freed,historical_comparisons,latest_binding_comparisons,repeat_known,repeat_unresolved,repeat_labels,repeat_exams,repeat_bank_values,rules,snapshot_bytes

R8M_CONTROL:
bank,panel,index,coordinate,policy,budget,verdict,labels,bank_values,exam_comparisons,target_sha256
```

Checkpoint comparison counts are cumulative within their arm. Total
`screening_bank_values` excludes `repeat_bank_values`. Retain all rows and
their checksums, reconcile row sums against totals independently, and
publish refused and unresolved proposals alongside successful admissions.
The known control row has an empty `coordinate` field. Control teacher
responses, bank reads and exams are separate from all acquisition totals.

After freezing the sources, the test filter is:

```sh
cargo test --locked -p sml-core --lib automatic::stream_tests::bank_aware -- --nocapture --test-threads=1
```

The focused bounded replay may invoke the compiled unit-test binary with
the same filter, wrapped in `timeout --signal=TERM --kill-after=5s 300s`.
Record the exact command and exit status with the raw output.

This protocol does not qualify G25's 25,000 micromodels, an unbounded
language-learning domain, general recognition accuracy, a CPU speedup or
a default-policy promotion. Those claims require their own protocols and
destination-specific retained-skill qualification.

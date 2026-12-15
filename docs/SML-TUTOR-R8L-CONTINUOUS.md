# SML-TUTOR R8l — balanced acquisition in the automatic notebook

15 December 2026 · offline synthetic qualification · Rust 1.89.0

## Change

R8k exposed `Notebook::study_balanced`, but automatic recognition and
maintenance still entered the historical mixed learner. R8l adds explicit
`observe_balanced`, `observe_continuous_balanced` and
`observe_sharing_balanced` methods. They reuse the recognition transcript
inside the same 192-label budget and carry the single examined skill into
direct transfer, batch compaction and shared-route synthesis. Maintenance
does not query the teacher or repeat the target exam.

The historical methods keep their selection policy. The new
`Observation::prefix_budget_exhausted` field reports the prefix budget stop;
only the balanced policy interprets that stop as a handoff to adaptive
selection. A known historical function does not roll back its key or create
an alias under another key. Snapshot format, operation-bank pins and the
8,192-revision limit are unchanged.

Adding a public field can require downstream exhaustive `Observation`
patterns or struct literals to be updated. Existing method signatures are
unchanged. This is not a claim of absolute source compatibility.

## Prospective protocol

This protocol was written before running the R8l stream tests. Seeds 145
and 146 follow the R8k ranges 1–144. No threshold or seed sweep is planned.
Both policies receive exactly the same 96 distinct target tables, in the
same order and under the same eight externally assigned keys. Each policy
keeps one notebook for the entire seed.

The bank and target family are the synthetic colliding operations used in
R8i–k. Operation 0 always returns zero. Operation `op` in 1–3 returns `op`
when `a >> 6 == op - 1`, otherwise zero. A target returns that operation
only when `b` is even and the parity of `a & mask` is odd. The 42 allowed
masks are the values in 1–63 having at least three set bits. Each operation
has its own pool; 32 masks are drawn without replacement, alternating
operations 1, 2 and 3. Xorshift32 uses shifts 13, 17 and 5, initialized to
`seed * 0x9e3779b9` with wrapping arithmetic. Target `i` uses key `i % 8`.
All 96 complete tables must be distinct before either policy runs.

The two schedules share 73 target tables: their union contains 119 distinct
functions. Distinctness is required within a seed, not across the entire
192-proposal campaign. The seeds are two orderings within the same bounded
family, not independent corpora.

The comparison calls `observe_sharing` and `observe_sharing_balanced`,
including their existing automatic maintenance. After every eight
proposals, the caller additionally invokes `compact_three` once, exports
and restores the snapshot, then replays every admitted historical revision
on all 65,536 inputs. Latest bindings and per-key revision counts are also
checked. This periodic triple compaction is explicit caller maintenance;
the 96-proposal panel does not itself reach the 128-slot capacity. A
separate saturated-memory test covers the automatic capacity fallback.

The report distinguishes all proposed lessons from successful admissions.
For every proposal it records the target digest, route, new labels,
screening labels, exam comparisons, recognizer construction work, prefix
budget stop and maintenance work. An unresolved or rejected target is not
part of the retention denominator. A proposal receives at most 192 labels
and at most one full-domain exam. This stream test fails if any refused
proposal changes this nonsaturated notebook, any admitted version is lost,
or any replay output differs. It does not assert that the new policy must
dominate the control.

There are 12 checkpoints per arm. If all 96 lessons are admitted, exhaustive
replay after restoration performs
`8 * (1 + ... + 12) * 65,536 = 40,894,464` output comparisons per arm.
With two seeds and two policies, the maximum for these checkpoint replays
is 163,577,856 comparisons. The count excludes exams, maintenance proofs
and the separate latest-binding checks.

After the final checkpoint, the oldest admitted function for each key is
presented again under its existing key and under an unused key. Only Known
or a bounded recognition abstention is acceptable: no alias, new revision
or rollback may occur. These repeats depend on admitted history and are
reported separately from the common 96-proposal acquisition schedule.

## Results

All eight new automatic-path tests and the partial-batch regression passed
on the first completed run of the frozen panel. A missing `u8` annotation
in a separate fixture was corrected before the test binary could compile;
the stream generator, seeds and thresholds were not changed.

After a workspace reset, the protocol and stream source were recovered
byte-for-byte and the measurements were replayed on base
`a686e6ce146da49822cf64a6ceb87c131754f31e` using the unit-test binary built
by the full workspace gate. The replay reproduces the initial admissions,
label totals, snapshot sizes and replay counts. The published CSV files are
regenerated from that completed replay, not reconstructed from aggregate
numbers.

| Seed | Policy | Admissions / proposals | Exact retained / admitted | Labels | Peak labels | Final rules | Snapshot bytes |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 145 | Historical automatic | 62/96 | 62/62 | 4,456 | 75 | 33 | 3,290 |
| 145 | Balanced automatic | 73/96 | 73/73 | 5,114 | 131 | 36 | 3,588 |
| 146 | Historical automatic | 57/96 | 57/57 | 4,784 | 192 | 35 | 3,464 |
| 146 | Balanced automatic | 72/96 | 72/72 | 5,303 | 132 | 40 | 3,954 |

Across the two seeds, Balanced admits **145/192**, compared with **119/192**
for the historical automatic policy: 26 additional admissions, or
26/192 = 13.54 percentage points. Total new labels rise from 9,240 to
10,417, an increase of 1,177/9,240 = 12.74%. The largest observed lesson
uses 132 labels for Balanced and 192 for the control. This is a joint
admission/query tradeoff, not a general efficiency or CPU-speed claim.

Matching the outcomes by target position yields 35 additional successful
admissions and nine losses relative to the control, for a net gain of 26.
Seed 145 has 14 gains and three losses; seed 146 has 21 gains and six
losses. The policies accumulate different histories, so the positive
aggregate does not establish per-target dominance.

The historical control enters `Hints::Boundary`; Balanced includes both
the R8j adaptive affine probes and the R8k prefix cap/handoff. This panel
does not isolate their individual causal contributions. Balanced reaches
its prefix cap once per seed. The control reaches its larger cap once on
seed 146, ending unresolved. Prefix stops are not a count of recovered
admissions.

Balanced still refuses 47 proposals at the independent exam: 42 archived
nominees and five newly studied candidates. The control refuses 49
archived nominees and 23 newly studied candidates, and leaves one study
unresolved. No refused proposal changes its snapshot, and no admitted
output fails an exhaustive replay. The 48 checkpoints perform
**116,719,616 historical-output comparisons** across both policies, of
which **64,421,888** belong to Balanced. These counts exclude 25,100,288
latest-binding comparisons, exams and maintenance proofs. The remaining
dominant refusal route is an archived nominee that survives bounded
screening but fails the independent exam. Its examiner feedback is not
reused to select another candidate in the same lesson.

Every arm recognizes all 16 historical repetitions, including requests
under the unused key, without changing its snapshot or creating an alias.
This adds 768 teacher labels and 1,048,576 exam comparisons per arm,
reported separately from acquisition. No automatic capacity maintenance
occurs in these nonsaturated streams. Of 48 explicit triple searches, two
succeed (one per policy on seed 146), each freeing two slots; the other 46
hit their bounded search limit. All histories survive those unsuccessful
maintenance searches as well as the successful compactions.

Machine-readable evidence contains all
[384 proposals](evidence/sml-tutor-r8l/proposals.csv),
[48 checkpoints](evidence/sml-tutor-r8l/checkpoints.csv) and
[four totals](evidence/sml-tutor-r8l/summary.json), including target and
snapshot SHA-256 digests. The evidence records the hashes of the
[original protocol](evidence/sml-tutor-r8l/protocol-before-measurement.txt)
and stream source before measurement. Snapshot sizes include serialized
predicates and revision bindings; the external operation bank is pinned
but is not included in those byte counts.

## Reproduction and scope

```sh
cargo test --locked -p sml-core --lib automatic::balanced_tests -- --nocapture
cargo test --locked -p sml-core --lib automatic::stream_tests -- --nocapture
cargo test --locked -p sml-core --lib partial_batch_publishes_only_completed_transfers -- --nocapture
```

The failure controls exercise real screening, selection, examination and
maintenance. They cover unique teacher queries outside TRAIN/DEV,
transcript reuse, a prefix-budget handoff, hidden examiner corruption,
ambiguity, historical recognition and saturation. Existing retention
checks already cover longer revision histories; R8l qualifies integration
of the new acquisition policy rather than introducing versioned retention.

The saturation fixture fills all 128 slots, then learns a 129th revision
through certified batch maintenance. The original observation and the
maintained observation have the same label count and each uses one exam;
all 129 revisions replay exactly after restore. A separate limited-budget
case proves one transfer, commits only that complete plan, then stops
before another proof: three revisions remain exact in two slots. A
`limited` result therefore does not imply that no certified work was
published; it means further search stopped.

These are bounded synthetic byte-pair functions. The stream is longer than
the three-lesson R8k panel but does not establish general language learning,
a CPU speedup, or qualification of 25,000 G25 micromodels. The separate
G25/POSIT interface still needs its own calibration and retained-skill
qualification. No private implementation is copied into this repository.

Sources: [R8k budget](SML-TUTOR-R8K-BUDGET.md),
[automatic admission](../crates/sml-core/src/tutor_rust_r6/curriculum/affine/memory/paged/notebook/automatic.rs),
[stream tests](../crates/sml-core/src/tutor_rust_r6/curriculum/affine/memory/paged/notebook/automatic/stream_tests.rs),
[failure controls](../crates/sml-core/src/tutor_rust_r6/curriculum/affine/memory/paged/notebook/automatic/balanced_tests.rs),
[certified maintenance](../crates/sml-core/src/tutor_rust_r6/curriculum/affine/memory/paged/notebook/consolidation.rs).

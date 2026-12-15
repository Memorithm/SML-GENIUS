# SML-TUTOR R8m — bank-aware recognition challenges

15 December 2026 · offline finite-domain qualification · Rust 1.89.0

## Result and scope

On the two fixed 96-proposal sequences, bank-aware screening admits
**172/192** proposals, compared with **139/192** for unchanged R8l Balanced
screening. All admitted versions remain exact after snapshot restoration.
Acquisition labels rise from 10,320 to 10,402. A separate adversarial panel
finds a real tradeoff: 13 of 32 dense single-point mutations in a colliding
bank lose early detection and are rejected only by the independent exam.

The new policy is opt-in. The results support this bounded comparison,
including its adverse controls; they do not establish general recognition
superiority, a default-policy promotion, CPU or energy savings, language
mastery, or qualification of 25,000 G25 micromodels.

The [prospective protocol](SML-TUTOR-R8M-PROTOCOL.md) was frozen before
execution, with SHA-256
`4c9d0849ea409f8b6460f10a527548257c55e34733333f9ad44298f575534ec9`.
The implementation base is `8e67e590c224caf4d4afec7f8994d7dce2b5d133`.

## Implementation

The R8c recognizer first nominates one archived function, then challenges
it using dispersed points and dense points near the all-ones input.
Some dense points produce identical outputs from all four operations.
They cannot distinguish the bank-routed functions considered here,
but can still expose deviations outside their output family.

`Recognizer::screen_bank_aware` keeps nomination, the first 12 dispersed
positions and every informative dense point. Among eligible dense points
where the four operation values agree, it retains the first, replaces
the second, retains the third, and continues this alternation. A replacement
comes from the next unseen, non-TRAIN/non-DEV dispersed point where at
least two operation values differ. One cursor scans at most 4,096 positions
per observation. If no replacement is found, the original dense point is
queried. All paths share the same record of teacher questions.

The choice uses the stored operation bank, never the examiner's reference
table. No examiner feedback starts another candidate selection. An
archived nominee still needs its single independent exam before Known.
With a nonempty archive, only an observed contradiction before that exam
can start a new lesson. An empty archive starts study directly.

The notebook exposes three new methods:

- `observe_bank_aware`: bank-aware recognition followed by the same Balanced
  acquisition used in R8l;
- `observe_continuous_bank_aware`: the same observation with certified
  direct and batch maintenance when capacity blocks admission;
- `observe_sharing_bank_aware`: the same observation with the existing
  shared-route synthesis fallback.

The screening transcript enters the learner's existing 192-label budget.
Automatic screening remains capped at 48 labels. The standalone recognizer
still caps a caller's budget at 64. Maintenance keeps the same examined
skill, without repeating the teacher queries or target exam.

`BankScreen::bank_values` and `Observation::screening_bank_values` count
actual operation-table values read to select screening questions. Their
coarse bound is `4 * (4096 + 34) = 16,520` per observation. This is separate
from teacher labels, recognizer construction predictions, learner-internal
work and exam comparisons. Historical methods report zero in this new
counter. Adding the public Observation field may require downstream
exhaustive patterns or struct literals to be updated.

## Continuous-learning measurements

Seeds 147 and 148 use the unchanged R8l generator, with 96 distinct tables
per seed, eight keys and one retained notebook per arm. The two sequences
share 73 functions: their union has **119 distinct functions**. They are
two schedules in the same synthetic family, not independent corpora.
These are new sequences relative to the R8l 145/146 report; compare the
policies within this panel rather than comparing totals across panels.

| Seed | Policy | Admitted / proposed | Exact retained / admitted | Acquisition labels | Peak labels | Final rules | Snapshot bytes |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 147 | R8l Balanced | 66/96 | 66/66 | 5,128 | 96 | 37 | 3,666 |
| 147 | BankAware | 85/96 | 85/85 | 5,201 | 96 | 39 | 3,888 |
| 148 | R8l Balanced | 73/96 | 73/73 | 5,192 | 90 | 41 | 4,048 |
| 148 | BankAware | 87/96 | 87/87 | 5,201 | 89 | 43 | 4,260 |

The admission rate rises from 72.40% to 89.58%, a difference of
`33 / 192 = 17.1875` percentage points. Paired outcomes have 19 gains on
seed 147 and 14 on seed 148, with no paired admission loss in these two
sequences. The evolving histories differ between policies; this observation
does not imply dominance on arbitrary targets or task orders.

The teacher-label increase is `82 / 10,320 = 0.79457%`. Screening labels
fall from 4,678 to 4,044, while novel lessons account for more of the total
acquisition. The main previously measured refusal route becomes smaller:

| Route | R8l Balanced | BankAware |
| --- | ---: | ---: |
| Archived nominee rejected at the exam | 48 | 16 |
| Newly studied candidate rejected | 5 | 4 |
| Total refusals | 53 | 20 |

There are no Known, Outside, Full or Unresolved routes in this acquisition
panel, and no prefix-cap stop. Refused proposals leave their nonsaturated
notebook snapshots unchanged. They are excluded from retention denominators.

Internal work is not represented by teacher-label counts alone:

| Work during acquisition | R8l Balanced | BankAware |
| --- | ---: | ---: |
| Teacher labels, screening included | 10,320 | 10,402 |
| Additional screening bank-value reads | 0 | 5,676 |
| Recognition-tree construction predictions | 2,328,036 | 2,964,017 |
| Independent exam comparisons | 9,916,469 | 11,380,244 |
| Periodic triple-maintenance comparisons | 35,425,080 | 35,421,464 |

These are logical source-level work counts, not measured hardware loads
or energy consumption.

Tree-construction predictions increase by 27.32% and exam comparisons by
14.76%. More admitted history changes subsequent recognition work and
more exact admissions require full exams. No total-compute, latency or
energy advantage is inferred from the 0.79% teacher-label increase.
Snapshot sizes exclude the pinned external operation bank.

## Retention and maintenance

All 48 checkpoints save and restore the notebook before replaying each
admitted historical version over all 65,536 inputs. They perform
**133,365,760 historical comparisons**: 61,145,088 for Balanced and
72,220,672 for BankAware. A separate 24,903,680 comparisons check the
latest versions. No historical or latest output differs from its reference.

Each policy recognizes all 32 repeats drawn from its own admitted history,
including repetitions under an unused key. No alias, rollback or new
revision is created. These repeats add 1,536 labels and 2,097,152 exam
comparisons per policy; BankAware additionally reads 5,712 bank values.
These costs are outside the acquisition table. The repetition references
are history-dependent, so they are not an identical paired corpus.

Each policy completes two explicit triple compactions on seed 148,
freeing four slots in total; its other 22 bounded searches stop at their
limit. Automatic capacity maintenance is not triggered by these
96-proposal streams. A separate test fills all 128 slots, observes Full
without maintenance, then admits a 129th version through the new continuous
method and replays all 129 versions exactly after restore. Its labels,
screening-bank reads and single exam match the observation before maintenance.

## Adversarial result: early detection can regress

The separate fixed panel has **776 rows**: two banks, 97 targets, two
screening policies and budgets 48 and 64. Each bank has one known target,
32 dense mutations, 32 scattered mutations and 32 mutations at TRAIN/DEV
points. A mutation flips exactly one output bit. This guarantees a different
function from the archive, not necessarily a function outside the entire
operation-bank family.

| Bank and panel, per budget | Legacy early contradictions | BankAware early contradictions | Legacy exam-only refusals | BankAware exam-only refusals |
| --- | ---: | ---: | ---: | ---: |
| Colliding, dense | 32/32 | 19/32 | 0 | 13 |
| VerifiedR6, dense | 32/32 | 32/32 | 0 | 0 |
| Either bank, scattered | 0/32 | 0/32 | 32 | 32 |
| Either bank, withheld | 0/32 | 0/32 | 32 | 32 |

The same 13 Colliding mutations lose early detection at both budgets.
They are all rejected by the independent exam, adding **835,573 exam
comparisons per budget** for that panel. The dense panel uses 912 teacher
labels under Legacy, compared with 1,151 at budget 48 and 1,359 at budget
64 under BankAware. There are no early-detection gains in these controls.
The known targets remain Exact and no mutated target is falsely accepted.

This is an observed regression in early detection, despite exact final
refusal. It is the reason to keep the policy explicit and the independent
exam mandatory. Existing R8c-style controls are exposed regression fixtures,
not fresh evidence of general recognition quality.

## Qualification history and evidence

The first focused invocation finished with **11 passing and 2 failing
tests**. Both continuous-learning sequences completed, as did the Colliding
control panel. The [first log](evidence/sml-tutor-r8m/first-attempt.log) is
retained and is not treated as a successful quality gate.

One development fixture enumerated 42 parity masks but observed zero Study
routes after bank reads, so it did not cover the transition asserted by its
test. The repair preserves all 42 cases and their observed zero result.
It adds an exposed causal control: flip the first coordinate asked by
BankAware but absent from the old Known trace, then verify old Refuted,
new Study with refusal, transcript uniqueness and intact history. This
post-observation coverage repair is not held-out admission evidence.

The other failure was environmental: direct unit-binary execution lacked
`rustc` in PATH or RUSTC, which the verified R6 fixture invokes. The replay
supplies the qualified compiler. No cwd-dependent fixture repair was needed.

The [initial](evidence/sml-tutor-r8m/initial-frozen-sources.json) and
[final](evidence/sml-tutor-r8m/frozen-sources.json) manifests and the
[test-only correction](evidence/sml-tutor-r8m/qualification-correction.patch)
record the change. Production, parameters, seeds, protocol, stream harness
and 776-control source remain byte-identical to their initial freeze.
The [completed replay](evidence/sml-tutor-r8m/focused-replay.log) passes
**13 tests, with zero failures or ignored tests**.

The actual versioned `.githooks/pre-push` then passes formatting, strict
workspace Clippy and the full locked workspace test suite on these final
sources: **3,384 passed, zero failed, 20 pre-existing ignored tests across
370 top-level suites**. All 13 new tests pass again in this gate. Four nested
worker results are excluded from the aggregate to avoid double counting.
The [local validation record](evidence/sml-tutor-r8m/local-validation.json)
records the source base, compiler environment, log digest and the completed
build-artifact relocation used to fit the local filesystem; no source, gate
or test was bypassed.

An [independent verification](evidence/sml-tutor-r8m/independent-verification.json)
regenerates complete target tables and their digests from the mathematical
definitions, reconciles all row totals and retention denominators, checks
snapshot sizes against their serialization formula, and verifies all 538
exam-only control refusals at their first differing coordinate. All 384
proposals, 48 checkpoints, four totals and 64 repeats emitted by the first
invocation are identical to the final evidence; its 388 controls form an
unchanged subset. Thus neither the test repair nor the compiler environment
change alters the already revealed acquisition measurements.

The independent checker does not replay Rust selection, individual bank
accesses or serialized snapshots. Exact memory replay, query uniqueness
and refusal immutability are enforced by the Rust tests. The standalone
snapshot digests are provenance records, not independent retention proofs.

Raw evidence is in [proposals.csv](evidence/sml-tutor-r8m/proposals.csv),
[checkpoints.csv](evidence/sml-tutor-r8m/checkpoints.csv),
[controls.csv](evidence/sml-tutor-r8m/controls.csv),
[repeats.csv](evidence/sml-tutor-r8m/repeats.csv),
[totals.csv](evidence/sml-tutor-r8m/totals.csv) and
[summary.json](evidence/sml-tutor-r8m/summary.json).

To reproduce with Rust 1.89.0 available in PATH:

```sh
cargo test --locked -p sml-core --lib '::bank_' -- --skip hyb_h1d_bank_head --skip tutor_rust_r5 --nocapture --test-threads=1
```

When invoking a compiled test binary directly, also provide its Rust compiler
through PATH or RUSTC. The recorded bounded replay excludes compilation and
uses one test thread with a 300-second timeout. The full repository hook and
exact-head CI remain the merge gates.

The current RemoteOps mastery policy and POSIT/G25 bridge contract were
reviewed. This change stays within SML's finite notebook selector and does
not qualify G25's different vectors, canonical-query counts or retention
contract. Any transfer requires its own destination-specific evidence.

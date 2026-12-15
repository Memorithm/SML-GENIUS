# SML-TUTOR R8n — prospective preservation of dense recognition probes

15 December 2026 · offline finite-domain qualification · Rust 1.89.0

Implementation base: `1d64b4a9a76bfc1032986047364db8e47935cf4c`.
Freeze this protocol and every changed candidate/test source by SHA-256
before the first execution of a new R8n test. This document contains no
R8n measurements. Preserve failures and incomplete runs, together with any
subsequent source correction and rerun. No result-based policy retuning,
seed replacement or favorable subset selection is allowed for this panel.

## Question and fixed policy

[R8m](SML-TUTOR-R8M-BANK-AWARE.md) improved admission on its two sequences,
but replaced 13 dense mutation coordinates that Legacy would have queried
before the independent exam. R8n tests an explicit alternative that keeps
the dense challenge block and adapts only the initial dispersed prefix.
The R8m adversarial panel is exposed development evidence, not a new
independent confirmation of general recognition quality.

The new mode is named `DenseGuarded`. Its nomination tree, learner,
independent exam, admission rules and memory maintenance are unchanged.
Existing Legacy/Balanced and BankAware APIs remain available with their
historical behavior. The new mode is opt-in.

Let `spread[n] = n * 22933 + 0x05a3` in wrapping 16-bit arithmetic. After
nomination, let D be the historical dense coordinates for the nominated
guard bit: for `i = 16, 15, ..., 0`, take `p = 0xffff` when `i = 16`, else
`p = !(1 << i)`, and append `[p, p & !guard]`. D has 34 raw positions
before duplicate exclusions; membership tests may use the same positions.

The fixed candidate processes the first **12 raw indices** of spread:

1. Skip an original point already queried or belonging to TRAIN/DEV.
2. Keep any original point in D without substitution.
3. Otherwise read its four operation-bank values. Keep a point with any
   disagreement between those values.
4. For a unanimous point, seek the next unseen, non-TRAIN/non-DEV point
   outside D whose four bank values disagree. Use one shared cursor over
   `spread.skip(12).take(4096)` for the whole call. The 4,096 bound includes
   positions rejected before reading their bank values.
5. Ask the replacement if found; otherwise ask the original point. There
   is no alternation, second scan or restart of the cursor.

Then process the complete historical dense block in its original order,
followed by the unchanged independent `spread.skip(12)` fill iterator.
All phases share the same asked-coordinate set. Inspecting bank values
does not itself add a teacher question to that set.

The odd multiplier makes spread a permutation. A replacement from the
bounded cursor cannot consume one of its first 12 indices and cannot
consume a dense coordinate. Therefore, for the same nominated candidate
and while neither path has already found a contradiction, the candidate
and Legacy ask the same dense coordinates at the same question ordinals.
The 48-question limit can still truncate that block after an expensive
nomination. No claim is made that every archive always queries all of D.

Original dispersed points can lose early detection when replaced. The
independent exam remains mandatory for a compatible candidate. It cannot
feed a second nomination or lesson, and bank agreement alone is never
interpreted as novelty or proof of correctness.

The maximum additional source-level bank work is
`4 * (4096 + 12) = 16,432` values per call. Count it in the existing
`screening_bank_values` field, separately from teacher labels, tree-build
predictions and independent exam comparisons. It is not a measurement of
hardware loads, execution time or energy. A budget/nomination exit must
not perform a later scan. Automatic screening remains at 48 teacher
responses; recognition callers remain capped at 64; acquisition shares
the existing 192-response budget, including the complete screening
transcript, and at most one independent target exam.

## Fixed acquisition and retention panel

Compare the three public sharing methods for **seeds 149 and 150**, in
that order, and with arm order **Balanced, BankAware, DenseGuarded**.
Use the unchanged R8l `schedule`, `Target`, `Saved`, `Totals`, `table` and
`checkpoint` helpers. Keep all historical R8l/R8m test bodies, seeds and
assertions unchanged; adding a module declaration is allowed.

The generator is the one specified in the
[R8m protocol](SML-TUTOR-R8M-PROTOCOL.md#frozen-continuous-learning-panel):
96 distinct complete reference tables per seed, eight keys, 32 masks per
nonzero operation, all 42 eligible parity masks in each operation's
sampling pool, fixed xorshift32 and swap-removal without replacement.
The bank has four operations; operation op in 1–3 returns op where
`a >> 6 == op - 1`, else zero. A target returns that operation where
`b` is even and `parity(a & mask)` is odd, else zero.

Check full-table distinctness within a seed before running its arms.
Compute overlap and union from complete target digests. The same 192
proposals are presented to each policy; six arms are not 576 distinct
functions and the two schedules are not independent corpora. Operation,
mask, external key and target digest are evaluator provenance only; none
is passed to the selector as information about the target.

Each arm starts with one empty notebook and keeps it throughout the 96
proposals. Admission is exactly `Study(Learned)` or `Study(Reused)`.
Every other route remains in the acquisition denominator. Assert the
48/192 response limits, one exam, policy-specific bank-work bound, exact
reference agreement for admission, revision increment and unchanged
snapshot for a refusal in these nonsaturated streams. Do not assert an
admission advantage for any policy.

After every eight proposals, invoke `compact_three()` once, snapshot and
restore the notebook, and replay every admitted historical version on
all 65,536 inputs. Count latest-binding comparisons separately. The
96-proposal streams cannot themselves saturate the 128 rule slots.
Maintenance proof comparisons, labels, bank work, index predictions and
exams remain separate counters. An arm's cumulative replay denominator
must be reconstructed from its actual admitted histories.

After its final checkpoint, repeat the oldest admitted function for each
occupied key, both under that key and under unused key `u64::MAX`. Require
Known or a bounded recognition abstention, with no alias, rollback, new
revision or snapshot change. These history-dependent repetitions are
not an identical paired corpus between policies. Their work is reported
outside the acquisition totals.

Report paired gains and losses for DenseGuarded versus each comparator,
as well as net admissions, all refusal/abstention routes and costs. The
histories evolve differently, so a net gain does not establish a general
per-target dominance relation. Unfavorable results remain reportable.

## Dense, prefix and hidden mutation controls

Reuse the two independently examined and restored R8m archives: Colliding
and VerifiedR6, with their existing independent reference definitions,
guard bit 1, parity mask 7, and leaves `[0,1,0]` / `[0,1,3]` respectively.
VerifiedR6 is an operation-bank fixture, not a language corpus.

For each bank construct **109 cases**:

- one unchanged known target;
- 32 dense single-coordinate mutations, in the exact R8m order;
- 12 prefix mutations at `spread[0]` through `spread[11]`;
- 32 scattered mutations, using the unchanged R8m formula;
- 32 hidden mutations at the 24 TRAIN and eight DEV coordinates.

Each mutation applies `reference[p] ^= 1`. It differs from the archived
function but need not be outside the larger bank-routed function family.
The prefix panel deliberately exposes the points that the new candidate
may replace; it must not be omitted if its result is adverse.

Run all cases with Legacy, BankAware and DenseGuarded at budgets 48 and
64: `2 * 109 * 3 * 2 = 1,308` rows. The name Legacy denotes the historical
dense recognizer used by Balanced acquisition, not its learner.

Trace actual distinct teacher coordinates and enforce TRAIN/DEV exclusion
and the shared budget. If the mutated coordinate is queried, require Novel
with zero exam comparisons. Otherwise require independent-exam Refuted at
exactly `p + 1` comparisons. Known cases require Exact after one full exam.
Every case must preserve the notebook snapshot. The restored single-entry
fixtures must detect all 32 dense mutations early under Legacy and
DenseGuarded at both tested budgets. No general early-detection advantage
or prefix non-regression is required. Report gains/losses and added exam
costs by bank, panel, coordinate and budget.

Separate controls verify unchanged traces with four distinct constant
bank values; one bounded failed scan and exact fallback when all four
tables agree; shared nomination/challenge budgets 0, 1, 12, 16, 48, 64
and `usize::MAX`; and preservation of the historical dense coordinates
and their question ordinals when both paths reach them. These controls
are outside the 1,308-row panel denominator.

Exercise the dense exclusion itself with guard bit 2 and a bank that
disagrees only at `0xffdd`, a dense point at spread index 1,746 inside
the replacement search window. The scan must reject that potential
replacement and preserve historical fallback. Check dense question
ordinals across all 16 one-bit guards and a two-function nomination
fixture; do not generalize the single-entry panel to a full dense block
under every archive/budget combination.

## Integration controls

Test the actual automatic, continuous and sharing methods, including
unique teacher requests, transcript reuse, stale revision and incomplete
reference refusal before queries, Known history without alias/rollback,
hidden exam refusal without retry/mutation, and saturated maintenance
followed by exact replay of all 129 historical versions after restoration.
Maintenance must retain the already examined skill without a new target
exam or repeated acquisition questions.

Use an explicitly structural causal fixture, fixed before execution:
start with a bank zero everywhere, except `operation_1[p] = 1` at the
first eligible point from spread indices `128..4108` (upper bound
excluded) outside the dense set and the Legacy 48-question trace. Obtain
that trace first with the all-zero bank, then check it is unchanged with
the final bank. Independently examine and restore a constant-zero
archive. Change the reference by XOR1 at that fixed point. Legacy must
reject it only at the exam; DenseGuarded must ask the new coordinate and
enter Study. Do not require a particular final Study action or admission.
If admitted, restore and replay both old and new references exactly;
otherwise require the unchanged snapshot. This is coverage of a causal
path, not independent evidence of an admission gain.

## Execution and cost envelope

Use only the local Rust 1.89.0 CPU runtime. Compile the new tests without
executing them, freeze protocol and source digests, then run all new R8n
tests with one thread and a **300-second execution limit**, excluding
compilation. Preserve partial output and report an incomplete run if the
limit is reached. The actual versioned pre-push gate and all applicable
exact-head CI checks remain required before an ordinary merge.

Because the implementation shares the recognition probe loop with the
historical modes, also replay the unchanged focused R8m tests after the
new panel, under their own 300-second execution limit. Compare every
R8M proposal, checkpoint, repeat, total and mutation-control row against
the committed R8m CSV evidence. This checks preservation of historical
behavior; it is not additional independent evidence for the new policy.
Supply the qualified compiler through both PATH and RUSTC for direct
unit-binary execution, since the VerifiedR6 fixture invokes rustc.

The six acquisition arms yield 576 proposal rows, 72 checkpoints, six
totals and at most 96 repeat rows. Maximum logical acquisition costs are:

| Work | Maximum over the six arms |
| --- | ---: |
| Teacher responses | `576 * 192 = 110,592` |
| Independent exam comparisons | `576 * 65,536 = 37,748,736` |
| Historical comparisons after restoration | `6 * 8 * (1 + ... + 12) * 65,536 = 245,366,784` |
| Latest-binding comparisons | `6 * 12 * 8 * 65,536 = 37,748,736` |
| Periodic triple-maintenance comparisons | `72 * 256 * 65,536 = 1,207,959,552` |
| BankAware acquisition bank-value reads | `192 * 16,520 = 3,171,840` |
| DenseGuarded acquisition bank-value reads | `192 * 16,432 = 3,154,944` |

The historical bound assumes every proposal is admitted. Separate
mutation controls, repetitions and integration fixtures are outside these
acquisition totals. No remote host, resident service or physical timing
claim is part of this qualification.

## Evidence and decision boundary

Emit `R8N_PROPOSAL`, `R8N_CHECKPOINT`, `R8N_REPEAT`, `R8N_TOTAL` and
`R8N_CONTROL` rows with the same field order as their R8m counterparts,
adding DenseGuarded as a policy and prefix as a mutation panel. Retain all
raw output, CSV rows, checksums and source manifests. Reconcile all row
totals, paired outcomes, target digests, history denominators and first
exam-difference counts independently from the Rust report.

The exact CSV fields after each record prefix are:

```text
R8N_PROPOSAL:
seed,policy,proposal,key,revision_before,op,mask,target_sha256,route,labels,screening_labels,exam_comparisons,build_predictions,screening_bank_values,prefix_budget_exhausted,automatic_comparisons,revision_count,rules

R8N_CHECKPOINT:
seed,policy,proposals,admitted,freed,moved,maintenance_comparisons,limited,rules,snapshot_bytes,historical_comparisons,latest_binding_comparisons,snapshot_sha256

R8N_REPEAT:
seed,policy,source_key,destination_key,target_sha256,route,labels,exam_comparisons,screening_bank_values

R8N_TOTAL:
seed,policy,admitted,known,screen_unresolved,study_unresolved,outside,full,refuted,labels,peak_labels,screening,exams,build_predictions,screening_bank_values,prefix_stops,automatic_comparisons,triple_comparisons,triples,triple_limited,freed,historical_comparisons,latest_binding_comparisons,repeat_known,repeat_unresolved,repeat_labels,repeat_exams,repeat_bank_values,rules,snapshot_bytes

R8N_CONTROL:
bank,panel,index,coordinate,policy,budget,verdict,labels,bank_values,exam_comparisons,target_sha256
```

The independent checker must state whether it has serialized snapshots
or only their digests; digests alone do not independently prove replay.
No additional fields may silently mix the work of repeats and acquisition.
Any corrective rerun retains its first failure and exact changed files.

R8n qualifies this bounded opt-in selector only. It does not qualify
25,000 G25 micromodels, an unbounded language-learning system, general
recognition superiority, a CPU/energy advantage or a new default policy.
Cross-repository transfer requires destination-specific contracts and
retained-skill evidence.

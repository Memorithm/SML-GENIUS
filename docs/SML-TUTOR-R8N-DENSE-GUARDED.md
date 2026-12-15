# SML-TUTOR R8n — preserving dense screening with an adaptive prefix

15 December 2026 · offline finite-domain qualification · Rust 1.89.0

## Result and decision

The opt-in DenseGuarded recognizer restores early detection of all 32
dense mutations in the Colliding control bank, including the 13 that
R8m BankAware deferred to the independent exam. It also loses early
detection of **three prefix mutations**, which are rejected at the exam.
The change preserves a specific class of probes; it is not a general
non-regression guarantee for recognition.

On the new fixed sequences 149/150, DenseGuarded admits **169/192**
proposals, versus **136/192** for R8l Balanced and **173/192** for R8m
BankAware. It uses 10,000 teacher responses, versus 10,298 and 10,442.
Paired outcomes are **37 gains and four losses against Balanced**, and
**one gain and five losses against BankAware**. Every admitted historical
version remains exact after snapshot restoration in the Rust tests.

The mode stays explicit. These results do not justify replacing the
default policy or claiming dominance over BankAware. They do not measure
CPU speed, physical memory traffic, energy or general language quality.

The implementation base is `1d64b4a9a76bfc1032986047364db8e47935cf4c`.
The [prospective protocol](SML-TUTOR-R8N-PROTOCOL.md) was frozen before
the first test execution with SHA-256
`5cd1387e69e0517ded0b3789971dcceef43884546094c51b38e86c9b2cebe444`.

## Implementation and bounded work

`Recognizer::screen_dense_guarded` keeps the historical nomination tree.
Only its first 12 raw dispersed positions can be adapted. An eligible
point that belongs to the nominated candidate's dense set is conserved.
Otherwise, if the four stored operation values agree, a shared cursor
seeks a point where they disagree. The cursor starts after those first
12 positions, excludes the dense set, TRAIN, DEV and already asked
coordinates, and examines at most 4,096 positions in the whole call.
If no replacement remains, the original point is asked.

The dense block and final dispersed fill retain their historical order.
The permutation and the exclusions prevent a replacement from consuming
a future prefix or dense point. For the same nominated candidate, while
neither path has already found a contradiction, the dense coordinates
therefore occur at the same question ordinals as Legacy. A costly
nomination can still exhaust the budget before the whole block is reached.
Tests cover all 16 one-bit guards and a two-function nomination fixture.

The notebook exposes `observe_dense_guarded`,
`observe_continuous_dense_guarded` and `observe_sharing_dense_guarded`.
They reuse the Balanced learner and the existing certified maintenance
paths. The screening transcript is included in the same 192-response
acquisition budget. Automatic screening remains capped at 48 responses;
the standalone recognizer clamps callers to 64. At most one independent
target exam is allowed. With a nonempty archive, only a contradiction
before that exam starts a new lesson; an empty archive starts study
directly. Maintenance carries the same already examined skill.

The existing `screening_bank_values` field records the extra logical
bank reads, bounded by `4 * (4096 + 12) = 16,432`. No new public
Observation field is introduced. Bank values, dense-membership checks,
teacher responses, tree construction, learner work and exam comparisons
are different costs; the bank-value counter does not represent their
sum or physical hardware traffic.

## Acquisition results on the fixed new sequences

Each sequence contains 96 distinct full reference tables and eight keys.
The two sequences share 71 functions and have **121 distinct functions
in their union**. All three policies receive the same targets; the six
arms are not 576 distinct functions or independent corpora. Comparisons
below use these sequences, not the different 147/148 panel from R8m.

| Seed | Policy | Admitted / proposed | Teacher responses | Peak responses | Final rules | Snapshot bytes |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| 149 | Balanced | 72/96 | 5,103 | 97 | 39 | 3,862 |
| 149 | BankAware | 87/96 | 5,181 | 96 | 43 | 4,260 |
| 149 | DenseGuarded | 84/96 | 4,918 | 97 | 43 | 4,254 |
| 150 | Balanced | 64/96 | 5,195 | 141 | 37 | 3,662 |
| 150 | BankAware | 86/96 | 5,261 | 141 | 43 | 4,258 |
| 150 | DenseGuarded | 85/96 | 5,082 | 144 | 42 | 4,164 |

Rates are 70.83% for Balanced, 90.10% for BankAware and 88.02% for
DenseGuarded. DenseGuarded changes the admission rate by +17.1875
percentage points against Balanced and -2.0833 points against BankAware.
Its teacher-response count falls by 298 (-2.89%) and 442 (-4.23%)
respectively, while its observed maximum rises to 144 from 141.

| DenseGuarded compared with | Paired gains | Paired losses | Net admissions |
| --- | ---: | ---: | ---: |
| Balanced | 37 | 4 | +33 |
| BankAware | 1 | 5 | -4 |

The four losses against Balanced occur at zero-based proposal positions
23, 27 and 68 on seed 149, and 47 on seed 150. The five losses against
BankAware occur at 8, 23, 42 and 72 on seed 149, and 47 on seed 150;
the one gain is position 71 on seed 149. The complete rows are retained.
Histories evolve differently between policies, so these paired outcomes
do not establish an intrinsic per-function ordering or isolate one effect.

| Acquisition route | Balanced | BankAware | DenseGuarded |
| --- | ---: | ---: | ---: |
| Study(Learned) | 86 | 96 | 95 |
| Study(Reused) | 50 | 77 | 74 |
| Archived nominee refused at exam | 53 | 15 | 18 |
| Newly studied candidate refused | 3 | 4 | 5 |

There are no Known, Unresolved, Outside or Full routes during acquisition.
Each policy reaches the learner's prefix cap once on seed 150 and then
continues through the existing Balanced handoff. Every refused proposal
keeps its nonsaturated notebook snapshot unchanged. Refusals remain in
the acquisition denominator and are excluded from retention denominators.

## Work accounting

| Work during acquisition | Balanced | BankAware | DenseGuarded |
| --- | ---: | ---: | ---: |
| Teacher responses, screening included | 10,298 | 10,442 | 10,000 |
| Screening responses alone | 4,812 | 4,019 | 3,565 |
| Screening bank-value reads | 0 | 5,828 | 8,800 |
| Recognition-tree construction predictions | 2,276,551 | 2,913,536 | 2,789,067 |
| Independent exam comparisons | 9,697,592 | 11,451,923 | 11,223,575 |
| Periodic triple-maintenance comparisons | 31,531,589 | 31,607,676 | 31,428,489 |

Against Balanced, DenseGuarded has 15.74% more exam comparisons and
22.51% more tree-build predictions despite fewer teacher responses.
Against BankAware, those counts fall by 1.99% and 4.27%, but screening
bank-value reads rise by 2,972 (+51.00%). These logical counts must not
be combined into an unmeasured CPU, latency or energy advantage.
Snapshot sizes exclude the pinned external operation bank.

## Retention and maintenance

All 72 checkpoints restore their snapshots before replaying every
admitted historical revision over all 65,536 inputs. They perform
**199,163,904 historical comparisons**: 58,523,648 for Balanced,
71,434,240 for BankAware and 69,206,016 for DenseGuarded. A separate
37,552,128 comparisons check latest bindings. Every checked output is
exact. The final retention denominators are respectively 136/136,
173/173 and 169/169 admitted versions.

Every policy completes five explicit triple compactions across the two
sequences, freeing ten slots; its other 19 searches reach their bound.
Automatic capacity maintenance is not triggered by these 96-proposal
streams. A separate test fills all 128 slots, observes Full without
maintenance, then admits the 129th version through the new continuous
method and replays all 129 versions exactly after restore. Its labels,
bank-value count and single target exam match the prior observation.

All 96 historical repeats are Known: 32 for each policy, including
repetitions under an unused key. No alias, rollback, revision or snapshot
change occurs. Each policy spends another 1,536 teacher responses and
2,097,152 exam comparisons; the additional bank reads are zero, 5,600 and
2,048 respectively. These costs are outside the acquisition table, and
the repeated references depend on each arm's own admission history.

## Mutation controls: restored dense coverage and a displaced loss

The 1,308 rows comprise two banks, 109 cases, three policies and two
budgets (48 and 64). Each bank has one known case and 108 single-output
mutations: 32 dense, 12 initial-prefix, 32 scattered and 32 TRAIN/DEV.
These are exposed targeted controls. VerifiedR6 uses independently
restored R6 operations; it is not a natural-language corpus.

| Bank and panel, per budget | Legacy early detection | BankAware early detection | DenseGuarded early detection |
| --- | ---: | ---: | ---: |
| Colliding, dense | 32/32 | 19/32 | 32/32 |
| Colliding, prefix | 12/12 | 12/12 | 9/12 |
| VerifiedR6, dense | 32/32 | 32/32 | 32/32 |
| VerifiedR6, prefix | 12/12 | 12/12 | 12/12 |
| Either bank, scattered | 0/32 | 0/32 | 0/32 |
| Either bank, hidden | 0/32 | 0/32 | 0/32 |

DenseGuarded recovers the same 13 Colliding dense mutations at both
budgets, avoiding the 835,573 exam comparisons that BankAware spends
on that dense panel per budget. DenseGuarded and Legacy both spend
912 teacher responses on the 32 dense controls.

The three new losses are prefix indices 5, 8 and 11, at coordinates
50,572, 53,835 and 57,098. They add
`50,573 + 53,836 + 57,099 = 161,508` exam comparisons per budget.
DenseGuarded spends 195 prefix-panel teacher responses at budget 48
and 243 at budget 64, versus 78 for each comparator. These are the
same three mutations at both budgets, not six distinct failures.

All 1,296 mutated-target exposures are rejected as matches to the
archived function: 496 during screening and 800 at the independent exam.
These controls do not run subsequent learning. No mutation is accepted
as Known. The 12 known-target exposures complete exact exams. The
independent checker reconstructs each of the 800 exam-only mutation
refusals at its exact first differing coordinate. This final correctness
does not erase the observed early-detection losses.

## Qualification history and historical preservation

The [first execution](evidence/sml-tutor-r8n/first-attempt.log) finished
with 13 passing and two failing tests. Both stream comparisons and both
full mutation panels completed. The failing tests manually constructed
a constant-zero archive with equal first two operation IDs, which the
existing R7w snapshot format correctly rejects.

The [test-only repair](evidence/sml-tutor-r8n/qualification-correction.patch)
selects `[0, 2, 3]`, distinct operation IDs that all still return zero in
those fixtures; only unused operation 1 contains the isolated bank
disagreement. No production, protocol, seed, panel or output reference
was changed. The [initial](evidence/sml-tutor-r8n/initial-frozen-sources.json)
and [final](evidence/sml-tutor-r8n/frozen-sources.json) manifests record
the two repairs and the seven unchanged frozen files.

The [completed replay](evidence/sml-tutor-r8n/focused-replay.log) passes
**15/15 tests**, with no ignored tests. The structural causal control
uses the predeclared spread index 128, coordinate 53,283. Legacy refuses
at the exam; DenseGuarded asks that point and reaches Study(Reused),
with one teacher response, 472 bank-value reads and one full exam.
Old and new versions replay exactly after restoration. The isolated
operation already belongs to that artificial bank; this fixture proves
the changed path and transcript reuse, not general one-shot learning.

All 2,058 measured R8N rows from the failed first invocation are identical
to the final rows, including multiplicity: 576 proposals, 72 checkpoints,
96 repeats, six totals and 1,308 controls. This does not turn the first
failed invocation into a successful gate.

The [separate historical replay](evidence/sml-tutor-r8n/historical-replay.log)
passes **13/13 R8m tests**. All **1,276** historical rows exactly match
the committed R8m CSVs: 384 proposals, 48 checkpoints, 64 repeats, four
totals and 776 mutation controls. Historical test bodies and helper code
are unchanged; the R8l stream parent only declares the new child module.
This verifies behavior of the existing modes through the shared probe
loop, rather than counting their already exposed targets as new evidence.

The [independent verification](evidence/sml-tutor-r8n/independent-verification.json)
regenerates complete references and SHA-256 digests, reconciles every
row, paired outcome and historical denominator, checks snapshot sizes
against their serialization formula, and verifies the exact source
corrections and historical equality. It passed on its first execution.
It does not execute the Rust selector or reconstruct individual bank
accesses. Serialized snapshots and refused stream candidates are not
part of its inputs, so its independent first-difference check applies
to mutation controls, while exact snapshot replay and request uniqueness
are enforced by the Rust tests.

The [first full local gate](evidence/sml-tutor-r8n/local-gate-first-attempt.log)
passed formatting and strict Clippy, then stopped during linking with
`No space left on device`, before running any workspace tests. This is
recorded as a failed gate. Recovery only relocates completed generated
test executables and removes unreferenced generated cache copies; the
same versioned hook is then rerun without source or gate changes.

The [completed full local gate](evidence/sml-tutor-r8n/local-validation.json)
passes formatting, strict Clippy and the locked workspace suite:
**3,399 passed, zero failed, 20 existing ignored**, across 370 top-level
suites. Four nested workers, each running one selected test, are excluded
from this total. All 15 new tests pass exactly once, and all nine frozen
source/protocol files remain byte-identical. The gate uses Rust 1.89.0,
two build jobs, two test threads and disabled incremental compilation.

## Evidence and reproduction

Raw data: [proposals.csv](evidence/sml-tutor-r8n/proposals.csv),
[checkpoints.csv](evidence/sml-tutor-r8n/checkpoints.csv),
[controls.csv](evidence/sml-tutor-r8n/controls.csv),
[repeats.csv](evidence/sml-tutor-r8n/repeats.csv),
[totals.csv](evidence/sml-tutor-r8n/totals.csv), and
[summary.json](evidence/sml-tutor-r8n/summary.json).

With Rust 1.89.0 available in PATH:

```sh
cargo test --locked -p sml-core --lib '::dense_guarded' -- --nocapture --test-threads=1
cargo test --locked -p sml-core --lib '::bank_' -- --skip hyb_h1d_bank_head --skip tutor_rust_r5 --nocapture --test-threads=1
```

The recorded executions invoke the compiled unit binary, each with a
300-second execution limit excluding compilation. Both PATH and RUSTC
identify the qualified compiler because VerifiedR6 invokes it.
The actual versioned pre-push gate passed before publication. All
applicable exact-head CI checks must also pass before merge.

The current [RemoteOps mastery policy](https://github.com/Memorithm/RemoteOps/blob/162ef1808f5c76b857340a3bcf4091e436c66c99/docs/SML-TUTOR-MASTERY-POLICY.md)
and [POSIT/G25 bridge contract](https://github.com/Memorithm/POSIT-BOOLEEN/blob/9928f2f01f6bf7c59590918c802122a9db4c5dba/docs/P12-G25-SML-TUTOR.md)
were reviewed. POSIT advanced to `9928f2f01f6bf7c59590918c802122a9db4c5dba`,
but its bridge contract remains unchanged. R8n's 65,536-input notebook,
48/192-response budgets and dense probes do not qualify G25's 32-byte
vectors and 32,897 canonical requests per unit. Transfer requires its
own destination-specific experiment; no remote-control change is needed
for this local selector qualification.

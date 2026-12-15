# SML-TUTOR R8k — sharing the query budget between search families

14 December 2026 · offline synthetic study · Rust 1.89.0 on Linux x86_64

Use `Notebook::study_balanced(key, expected_revision, reference)` for the
new explicit policy. The existing `study` and `study_discriminating`
methods remain available with their previous selection behavior.

## The failure and the change

[R8j](SML-TUTOR-R8J-PROBES.md) admitted 188 of the 192 lessons for seeds
17–80. Four conjunction searches consumed all 192 labels and remained
Unresolved, so they never reached adaptive selection. Merely replaying
those same labels through affine equations without any new query did not
recover them. The seed-36 regression test retains this negative control.

R8k limits the conjunction prefix to **104 labels**, including earlier
recall requests. This reserves the existing affine envelope of 64
selection requests plus 24 challenge requests:

```text
104 = 192 total − 64 affine selection − 24 affine challenges
```

This split comes from the existing stage limits, without a threshold
sweep. If the conjunction search still needs another permitted label
at the cap, adaptive selection resumes on the same transcript. Replayed
answers are not requested or charged again. The entire lesson is still
bounded by 192 new labels. A nomination still goes through one independent
full-output exam before any rule or revision can be committed.

`LessonReport::prefix_budget_exhausted` distinguishes a prefix budget stop
from an ambiguity confined to TRAIN/DEV. The latter does not open the new
path. `expansion` records the adaptive stages and their new label counts.
If the adaptive search finds no fit after a budget handoff, the overall
result remains Unresolved: the earlier conjunction family was not proved
inconsistent. No examiner feedback is used to retry selection.

This is a policy choice, not a dominance guarantee. A conjunction needing
more than 104 prefix labels may be refused by the new method even if the
longer historical policy could learn it. Binary notebook format, bank
pins, capacity limits and revision checks are unchanged.

## Measured streams

Each seed starts a fresh notebook and supplies three targets in order.
Every admitted revision is checked on all 65,536 byte-pair inputs after
three-way compaction and binary restore. Refused lessons are excluded
from the retention denominator and are counted separately as admission
failures.

| Seeds | Policy | Admitted lessons | Compacted triples | Total labels | Peak per lesson |
| --- | --- | ---: | ---: | ---: | ---: |
| 1–16 | R8j | 48/48 | 16 | 3,045 | 102 |
| 1–16 | R8k | 48/48 | 16 | 3,045 | 102 |
| 17–80 | R8j | 188/192 | 60 | 13,001 | 192 |
| 17–80 | R8k | 192/192 | 64 | 12,789 | 144 |
| 81–144 | R8k | 192/192 | 64 | 12,686 | 136 |

R8k hands off at the prefix limit four times for seeds 17–80 and once for
seeds 81–144. On the former group, it admits four additional lessons while
requesting 212 fewer labels in total (212 / 13,001 = 1.63% fewer). The
largest observed lesson uses 144 labels instead of 192. This is query
accounting, not a measured CPU speedup.

Seeds 1–80 were already exposed during R8j development. The additional
range 81–144 was fixed before measuring R8k and uses the same generator
and deliberately colliding operation bank. These are 144 separate
three-lesson streams, not one 432-lesson notebook or an independent
real-world corpus. All 432 R8k admissions retain exact outputs in this
bounded study. No 25,000-unit G25 qualification follows from it.

## Reproduce and inspect the failure paths

```sh
cargo test --locked -p sml-core --lib balanced_ -- --nocapture
cargo test --locked -p sml-core --lib triple_streams_seeded -- --nocapture
```

The focused tests call the actual selection and completion paths:

- The seed-36 control fails after 192 labels; replay without a new label
  remains unresolved; R8k then learns using unique, non-TRAIN/DEV requests
  within the original total budget. Stage counts sum to the actual calls.
- Corrupting the first hidden examiner output rejects the candidate after
  one comparison, with no retry and both memory pages unchanged.
- Ambiguity confined to a hidden input remains unresolved without a budget
  handoff, an exam or a memory mutation.
- An invalid teacher answer after the handoff preserves Unresolved rather
  than incorrectly declaring the still-open prefix family Outside.

Sources: [selection and accounting](../crates/sml-core/src/tutor_rust_r6/curriculum/affine/memory/policy/mixed.rs),
[bounded conjunction search](../crates/sml-core/src/tutor_rust_r6/curriculum/affine/conjunction.rs),
[failure controls](../crates/sml-core/src/tutor_rust_r6/curriculum/affine/memory/policy/mixed/replay_tests.rs),
[stream and retention checks](../crates/sml-core/src/tutor_rust_r6/curriculum/affine/memory/paged/notebook/consolidation/tests.rs).

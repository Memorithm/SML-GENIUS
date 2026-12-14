# SML-TUTOR R7y — selecting a rule family during continuous study

14 December 2026 · offline synthetic study · Rust 1.89.0 on Linux

[Memory::study_mixed](../crates/sml-core/src/tutor_rust_r6/curriculum/affine/memory/policy/mixed.rs)
takes one complete byte-pair reference. The selector receives individual
answers without a task identifier, predicate family or exam feedback.
The caller still selects the lesson and manages storage. The existing
[R7x policy](SML-TUTOR-R7X-POLICY.md) remains available.

## One transcript and one decision

1. Try joint recall (at most 64 questions), then challenge the result
   against guarded conjunctions. An unresolved choice stops the lesson.
2. Before examining a nominee, ask at most eight more questions. Keep
   guard and operation assignments compatible with the observations,
   allowing either inner operation. This intentionally overestimates
   which functions are possible. Skip unanimous predictions. For a pure
   conjunction, prioritize the minimal positive input, then inputs
   missing one required bit where the inner operations differ. Fill
   remaining slots in deterministic permutation order.
3. If the pool empties or a fresh answer contradicts the nominee, replay
   all answers as equations in [adaptive selection](SML-TUTOR-R7T-ADAPTIVE.md).
   Try affine rules, then a single pair or triple on an affine background,
   then full quadratic rules. The [R7u](SML-TUTOR-R7U-CUBIC.md) cap of 32
   surviving assignments before enumerating triples still applies.
   The 192 distinct selection labels cover the entire lesson. Replaying a
   label costs no further query. TRAIN and DEV coordinates are withheld.
4. Examine one frozen nominee at most. Only an exact result across all
   65,536 inputs permits insertion. A failed exam ends the lesson.
   Reuse keeps the first witness. Full storage preserves all prior entries.

## Choosing the probes

The [tests](../crates/sml-core/src/tutor_rust_r6/curriculum/affine/memory/policy/mixed/tests.rs)
interleave ten generating predicates and 36 assignments of verified R6
operations per predicate. Each control starts with empty memory. These
are development results on the original positions of the bits.

| Extra questions | Priority | Exact / 360 | Rejected by exam | Selection labels |
|---:|---|---:|---:|---:|
| 0 | None | 167 | 193 | 4,995 |
| 24 | Permutation | 359 | 1 | 13,027 |
| 8 | Permutation | 359 | 1 | 7,395 |
| 8 | Single-bit deletions | 360 | 0 | 7,394 |
| 8 | Minimal positive and deletions | 360 | 0 | 7,388 |

Deletions address a three-bit conjunction that mimicked a two-bit one.
The deletion-only variant then passed 1,439 of 1,440 initial lessons on
four rotations. A parity target looked like a conjunction. Testing the
minimal positive input fixed that case. Those four blocks were used for
development. The last two blocks reverse the bits before rotation and
were evaluated with the policy fixed. They use the same generator and
include repeats.

## Six successive blocks

Only the predicate input is permuted. After each block, serialize the
memory and restore it from bytes with a separate digest. Call recall
on every reference seen so far, allowing new operation assignments
and up to 64 selection questions per replay. Assert that the serialized
state stays byte-identical across replay. Each successful replay also
requires a complete examination.

| Block | Right rotation | Reversed first | New rules | Labels | Peak | Stored | Exact replay | Replay labels |
|---:|---:|---|---:|---:|---:|---:|---:|---:|
| 1 | 1 | No | 10 | 7,235 | 133 | 10 | 360/360 | 1,848 |
| 2 | 4 | No | 10 | 7,554 | 125 | 20 | 720/720 | 4,718 |
| 3 | 9 | No | 10 | 7,696 | 126 | 30 | 1,080/1,080 | 7,234 |
| 4 | 13 | No | 10 | 7,342 | 125 | 40 | 1,440/1,440 | 10,504 |
| 5 | 2 | Yes | 9 | 7,589 | 125 | 49 | 1,800/1,800 | 13,814 |
| 6 | 7 | Yes | 10 | 7,107 | 126 | 59 | 2,160/2,160 | 16,888 |

There were 2,124 distinct SHA-256 digests of the 2,160 reference tables.
The cumulative learner passed 2,160 initial exams, admitted 59 predicates
and reused a predicate 2,101 times. It expanded the search 48 times.
Starting each lesson from an empty memory passed 2,158 exams, with two
rejections and 1,728 expansions. Selection used 44,523 versus 129,702
labels, a reduction of 65.67% computed as 1 − 44,523 / 129,702.

These counts exclude 141,557,760 exam comparisons in cumulative study
and 495,452,160 in the six replays, plus witness verification and the
cost of searching the candidate pools. They measure query use. They
do not establish a speedup, unique recovery of the generating predicate,
or transfer to unconstrained tasks.

## Saturation control

A seventh block reverses then rotates by 11. Starting with the same 59
predicates, all 360 exams pass with 13,827 selection labels (peak 131).
Five new predicates fit, 211 lessons reuse one, and 144 exact results
return Full. After reloading the 5,892-byte single-page snapshot,
all 2,160 older references and 216 of the latest 360 pass recall.
A correct prediction while studying does not guarantee later recall.

## Reproduction

Run the long controls explicitly in the repository. Local validation used
an extracted Rust harness with the R2, R3, R5, R6 and SHA modules and
test optimization level 2. Workspace CI is separate.

```bash
cargo test --locked -p sml-core --lib affine::memory::policy::mixed -- --include-ignored --nocapture --test-threads=1
```

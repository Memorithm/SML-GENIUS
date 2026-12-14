# SML-TUTOR R8c — detecting novelty without a task key

14 December 2026 · synthetic byte-pair experiments · Rust 1.89.0 on Linux

The [screen](../crates/sml-core/src/tutor_rust_r6/curriculum/affine/memory/paged/notebook/recognition/novelty.rs)
uses the [R8b tree](SML-TUTOR-R8B-RECOGNITION.md). Choose recognizer for
the current generation or archive_recognizer for every saved revision.
A superseded binding can be novel to the current index and still known
to the archive. Novelty concerns output functions on the fixed domain.
It says nothing about whether the function is learnable.

## Decision rule

Each tree split retains every binding that agrees with the answer.
A missing branch excludes the whole index. If one binding survives,
ask for up to 12 dispersed probes, then probe near the all-ones input
with both guard states and each bit removed in turn. Fill remaining slots
from the dispersed permutation. Never request a duplicate, TRAIN or DEV
label. The caller's budget, capped at 64, includes the tree questions.

- Novel means a contradiction excludes every binding. This assumes
  deterministic, correct answers.
- Compatible leaves a provisional candidate. A single unseen difference
  could still disprove it.
- Unresolved means no unique proposal within the limits. Abstain.

The separate audit method requires a complete reference. Outside reports
early novelty, Refuted reports a mismatch in the single final exam, and
Exact requires agreement on all 65,536 inputs. Audit never updates memory.
One regression tests explicit admission through study, reload and subsequent
recognition of both the old and new functions.

## Measured early detections

The [experiment](../crates/sml-core/src/tutor_rust_r6/curriculum/affine/memory/policy/mixed/tests/novelty.rs)
stores the 360 assignments at rotation 1, reloads the snapshot, then
freezes it. The evaluator checks membership with SHA-256 digests of the
complete references. No digest or key is given to selection. Each cell
counts contradictions before examination out of 360 presentations.
R8b stops at nomination. Spread uses dispersed probes only.

| Panel | R8b | R8c 16 | R8c 32 | R8c 64 | Spread 64 |
|---|---:|---:|---:|---:|---:|
| Known | 0 | 0 | 0 | 0 | 0 |
| Rotation 4 | 252 | 360 | 360 | 360 | 360 |
| Reversal then rotation 2 | 24 | 360 | 360 | 360 | 360 |
| Rotation 11 | 324 | 360 | 360 | 360 | 360 |
| Rotation 7 | 252 | 360 | 360 | 360 | 360 |
| One dense coordinate changed | 0 | 0 | 177 | 360 | 0 |
| One scattered coordinate changed | 0 | 0 | 2 | 3 | 1 |
| Withheld (0,0) changed | 0 | 0 | 0 | 0 | 0 |

Rotation 7 and scattered mutations were run after fixing the probe order.
The other rotations informed the choice to start with dispersed inputs.
The dense panel deliberately targets the probe pattern. It flips one
output bit at a coordinate with 15 set input bits. Scattered positions use
a different deterministic permutation and exclude withheld points.
Both single-change panels illustrate how strongly detection depends on
where the difference lies.

R8c with 16 questions detected 1,440/1,440 transformed presentations
before examination versus 852/1,440 for R8b. Dispersed probes alone also
detected all four transformed panels at budget 64. Known cases cost 1,728
selection labels with R8b versus 5,760 at budget 16 and 23,040 at 64.
All still required 23,592,960 exam comparisons per arm. Every hidden
mutation required the exam. No strategy abstained on these panels.
No throughput or generalization claim follows.

```bash
cargo test --locked -p sml-core --lib novelty -- --include-ignored --nocapture
cargo test --locked -p sml-core --lib notebook::tests
```

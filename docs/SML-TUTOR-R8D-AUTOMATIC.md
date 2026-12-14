# SML-TUTOR R8d — learning from witnessed novelty

14 December 2026 · offline synthetic study · Rust 1.89.0 on Linux

[Notebook::observe](../crates/sml-core/src/tutor_rust_r6/curriculum/affine/memory/paged/notebook/automatic.rs)
connects [R8c screening](SML-TUTOR-R8C-NOVELTY.md) to
[R7y mixed learning](SML-TUTOR-R7Y-MIXED.md). The caller supplies a
destination key, its expected revision and a complete byte-pair reference.
The key is never used to select the function.

## Admission

1. Reject malformed references and stale destinations before asking for
   labels. Compile a balanced recognition tree over all archived bindings.
2. Spend at most 48 of the 192 available labels on anonymous recognition
   and challenges. An unresolved decision stops the lesson.
3. For a compatible stored binding, examine it once. Return Known or
   Refuted without writing a revision or trying a second method. An old
   version cannot silently replace the current one. Use explicit study
   when a deliberate alias or a rollback is wanted.
4. Only a contradiction during screening enables learning. Replay the
   screening answers against fixed predicate assignments and conjunctions.
   Carry them into adaptive selection as equations when necessary.
   The 64-label initial recall limit and 192-label total include the
   screening prefix. No TRAIN or DEV label enters selection.
5. On the study route, only Learned (new predicate) and Reused (new
   binding) append a revision, after one exact exam. Capacity and
   unsuccessful decisions preserve the previous entries. The R8a file
   format and caller-controlled persistence are unchanged.

Novelty is relative to archived functions. A mismatch observable only
in the final exam leaves the notebook unchanged. This means some new
functions can remain unlearned. No examiner feedback is used to retry.

## Interleaved synthetic stream

The [test](../crates/sml-core/src/tutor_rust_r6/curriculum/affine/memory/policy/mixed/tests/automatic.rs)
uses ten predicate generators and six operation assignments per block.
After every five first presentations it replays a saved target and
verifies the snapshot remains byte-identical. Each block ends with an
in-memory serialization, restoration using the separate digest and
exhaustive playback of all saved bindings on 65,536 inputs each.

The first four blocks informed the screening limit. A 16-label prefix
admitted 219/240 and rejected 21 at the exam. A 48-label prefix admitted
240/240, spending 6,615 versus 6,170 selection labels on first presentations.
The control changes only the prefix on first presentations. Interleaved
known replays use the same 48-label policy in both arms. The last two
blocks reverse bits before rotating and use the fixed 48-label policy.

| Rotation | New predicates | New bindings reusing rules | Study labels including screening | Peak | Cumulative exact playback |
|---|---:|---:|---:|---:|---:|
| 1 | 10 | 50 | 1,653 | 134 | 60/60 |
| 4 | 10 | 50 | 1,606 | 124 | 120/120 |
| 9 | 10 | 50 | 1,696 | 125 | 180/180 |
| 13 | 10 | 50 | 1,660 | 125 | 240/240 |
| Reversed 2 | 9 | 51 | 1,602 | 126 | 300/300 |
| Reversed 7 | 10 | 50 | 1,571 | 125 | 360/360 |

The full stream used 9,788 labels on 360 first presentations, plus 3,456
on 72 interleaved replays. The final snapshot used 9,798 bytes excluding
the operation bank and external digest. Rebuilding the index on first
presentations alone cost 14,793,347 internal predictions. Counts of
selection labels exclude this work, witness checks and final exams.
No throughput improvement or transfer beyond this generator is claimed.

```bash
cargo test --locked -p sml-core --lib automatic:: -- --include-ignored --nocapture
```

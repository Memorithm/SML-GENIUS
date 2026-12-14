# SML-TUTOR R7x — deciding when to reuse a rule

14 December 2026 · offline synthetic study · Rust 1.89.0 on Linux

[Memory::study](../crates/sml-core/src/tutor_rust_r6/curriculum/affine/memory/policy.rs)
takes a complete byte-pair reference and no task identifier. It reuses any
predicate in [R7w](SML-TUTOR-R7W-MEMORY.md). New learning is restricted
to [R7v](SML-TUTOR-R7V-CONJUNCTION.md) guarded conjunctions of degree 3–15.
The caller still controls disk snapshots and the choice to invoke study.

## Protocol

1. Try all stored predicates with new leaf assignments. Ask at most 64
   disagreement questions. A remaining ambiguity stops selection.
2. Replay the transcript against the symbolic conjunction families. If a
   stored function survived, it also votes. Reuse earlier labels without
   querying them again. If the stored function is itself a conjunction,
   try its mask with the guard in its inner state. Then try dense inner
   points with each participating bit removed in turn. These points
   prioritize questions only. Skip unanimous votes and TRAIN/DEV labels.
3. Continue the R7v order until agreement or abstention. Evidence against
   a remembered binding removes it for this lesson only. At most 192
   distinct labels are available across both stages. A contradiction
   eliminating all candidates yields Outside. Insufficient evidence
   yields Unresolved.
4. Examine one frozen nominee at most. A mismatch yields Refuted and
   never causes another attempt. Reused means an existing predicate
   succeeded. Learned means an exact new predicate was appended. Full
   returns an exact skill without storing it. No previous rule is evicted.

## Measurements

Two independent empty memories process the same stream, one with the
original question order and one with targeted probes. A third arm learns
each function independently. All use verified synthetic R6 leaves.
The two memory arms reload their serialized collection every 24 lessons
and must finish with byte-identical snapshots.

| Stream | From scratch | Untargeted | Targeted | Targeted peak | Learned / reused |
| --- | ---: | ---: | ---: | ---: | ---: |
| Five R7v masks, round robin | 7,131 | 5,441 | 4,128 | 83 | 5 / 175 |
| Five different masks, staggered introduction | 5,502 | 4,485 | 3,188 | 44 | 5 / 175 |

Values count selection labels, including the initial lessons. Each arm
passed 180/180 exams per stream, each with 65,536 comparisons. Across
the two streams the targeted arm took 7,316 labels against 12,633 from
scratch (42.09% fewer) and 9,926 without targeting (26.29% fewer).
This is a query count, excluding hashing, selection work and the
23,592,960 mandatory exam comparisons per arm. No timing claim follows.

The first stream informed the query order. On lesson 5 the first target
generated with mask 0xfffe was reproduced by a different stored mask.
The fifth rule was needed only at lesson 20. The tests verify output
agreement and this difference in masks. The second stream uses masks
0x8011, 0x3535, 0xc80f, 0x03b8 and 0x7f37 with bit 6 clear for the
outer branch. It introduces rules on lessons 1, 8, 21, 40 and 65.
Each of the 36 assignments per mask appears once.

Controls check that neither a hidden mutation of an old or new target,
nor ambiguity, invalid input, an impossible value or a full collection
changes a saved generation. The results are limited to these synthetic
streams and the supplied rule family.

```bash
cargo test --locked -p sml-core --lib affine::memory::policy -- --nocapture
```

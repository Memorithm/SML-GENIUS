# SML-TUTOR R8a — versioned recall with an external key

14 December 2026 · offline synthetic study · Rust 1.89.0 on Linux

[R7z](SML-TUTOR-R7Z-PAGED.md) retained the routing rules. Replaying all
2,520 lessons still needed 20,250 answers to select operations. The
[notebook](../crates/sml-core/src/tutor_rust_r6/curriculum/affine/memory/paged/notebook.rs)
stores the exact binding selected at admission. This trades more storage
and a stable external key for playback without another teacher query.

## Contract

- Supply a 64-bit key and expected revision to study. Zero creates a key.
  A stale revision or exhausted notebook is rejected before selection.
  Neither the key nor the revision enters the R7y selector.
- Append one binding only on Learned or Reused after a complete exam.
  Full, Outside, Unresolved and Refuted preserve the previous revision.
  Revisions start at one. Unknown keys and absent versions return None.
- Call latest or at with the key. Playback accepts two input bytes and
  executes the archived routing and operations. It has no reference input
  and cannot be passed to remember as a newly examined skill.
- Moving an existing two-page memory into a notebook preserves its rules.
  Old lesson identities cannot be reconstructed from predicates alone.

## Seven blocks followed by four rounds of changes

The [experiment](../crates/sml-core/src/tutor_rust_r6/curriculum/affine/memory/policy/mixed/tests/notebook.rs)
uses the seven R7y/R7z blocks with a fresh two-page memory. Keys permute
the order of presentation independently of labels. After every block
and update round the test writes a new file, drops the notebook and
reloads it against the separately held digest. Reference tables remain
with the evaluator. Reverse-order playback checks all 65,536 inputs.

| Phase | New rules | Reuses | Study labels | Peak | Stored versions | Snapshot bytes |
|---|---:|---:|---:|---:|---:|---:|
| Initial seven blocks | 68 | 2,452 | 52,437 | 133 | 2,520 | 36,546 |
| Update 1 | 10 | 30 | 1,175 | 137 | 2,560 | 37,546 |
| Update 2 | 10 | 30 | 1,290 | 129 | 2,600 | 38,546 |
| Update 3 | 10 | 30 | 1,186 | 125 | 2,640 | 39,546 |
| Update 4 | 10 | 30 | 1,205 | 126 | 2,680 | 40,546 |

All 2,520 initial playbacks were exact with the correct keys. This panel
contains 2,448 distinct reference tables. Shifting keys cyclically by
one gave 0/2,520 exact matches. A valid but wrong key selects the wrong
task without warning. The control demonstrates the importance of
external context. No task identification is inferred from this result.

Each update changes the same 40 keys using rotations 2, 6, 10 and 14.
Every replacement differs from its immediate predecessor. After each
round all original versions and every subsequent version were exact.
At the end that means 2,480 unchanged keys and 40 keys with five versions
each. A complete pass over 2,680 versions requires 175,636,480 external
comparisons. Playback itself needs no labels. The verifier still needs
the targets. No result here establishes generalization to real tasks.

## Format and limits

R8A1 contains the SHA-256 digest of the four ordered operation tables,
a little-endian 16-bit page length, the R7z snapshot and strictly
increasing key groups. Each group uses eight bytes of key and two
bytes of count. Each binding uses two bytes for its predicate ordinal
and three two-bit operation indices. The extra bank digest covers
operations unused by the first witness of a predicate.

The bounds are 128 predicates, 8,192 total revisions and 110,130 bytes.
Keep the generation digest separately. It detects edits against a
trusted pin and provides no authorship guarantee. The caller manages
paths, retains generations and publishes a new pin only after save_new
succeeds. The reported byte sizes exclude the pin and operation bank.

```bash
cargo test --locked -p sml-core --lib notebook -- --include-ignored --nocapture
```

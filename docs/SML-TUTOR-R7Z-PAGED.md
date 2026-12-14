# SML-TUTOR R7z — retaining lessons beyond the first 64 rules

14 December 2026 · offline synthetic study · Rust 1.89.0 on Linux

The [R7y saturation control](SML-TUTOR-R7Y-MIXED.md) solved all lessons
in a seventh block. The single page filled and only 216 of the 360 new
references could be recalled. [PagedMemory](../crates/sml-core/src/tutor_rust_r6/curriculum/affine/memory/paged.rs)
adds a second page of 64 rules on explicit opt-in.

## Selection and persistence

- Start empty with `PagedMemory::new` or move a loaded single page into
  `PagedMemory::from`. The original single-page API keeps its 64-rule bound.
- Collect candidate bindings from both pages into a single vote. Recall
  has one 64-label limit. Mixed study has one 192-label limit including
  recall and expansion. An exam can happen at most once per lesson.
- Search both pages for an existing predicate before inserting. Fill the
  first page before the second. At 128 entries, a further exact new rule
  returns Full without replacing anything.
- A snapshot consists of the four bytes `R7Z1` and two ordered R7w
  snapshots. Keep the SHA-256 digest of the complete snapshot separately.
  The digest detects a change against a trusted pin. It cannot authenticate
  an untrusted source on its own. Restore validates both pages and every
  witness and rejects duplicate predicates across pages. The maximum
  valid size is 11,788 bytes (12 + 128 × 92).
- `save_new` creates a fresh file and syncs its contents. Publish the pin
  only after success. `load` bounds reads to one byte beyond the maximum
  so oversized generations can be rejected. Callers manage paths and pins.

## Paired saturation experiment

Both arms start with the same 59-rule snapshot after six R7y blocks.
Both see the same 360 interleaved lessons, reversing the input bits before
rotating by 11 for the generating predicates only. Only storage changes.
The first page of the extended memory must match the single-page result
byte for byte.

| Measurement | One page | Two pages |
|---|---:|---:|
| Initial exact exams on block 7 | 360/360 | 360/360 |
| New rules stored | 5 | 9 |
| Existing rules reused | 211 | 351 |
| Exact results refused storage | 144 | 0 |
| Selection labels on block 7 | 13,827 | 7,914 |
| Peak labels per lesson | 131 | 124 |
| Total stored rules | 64 | 68 |
| Serialized bytes, excluding external pin | 5,892 | 6,268 |
| Previous references recalled after restore | 2,160/2,160 | 2,160/2,160 |
| Block 7 references recalled after restore | 216/360 | 360/360 |

The four additional rules covered the 144 previously missed replays.
The extended memory used 42.76% fewer study labels on block 7
(1 − 7,914 / 13,827). All 2,520 replays with two pages used 20,250
selection labels to bind operations, followed by 165,150,720 exam
comparisons. The replay left both pages byte-identical.
The seven blocks contain 2,448 distinct SHA-256 digests of reference
tables. Repetitions count as separate lessons. This measures bounded
synthetic recall with fresh answers and a fixed operation bank.
No timing or general learning claim follows.

## Verification

The [long regression](../crates/sml-core/src/tutor_rust_r6/curriculum/affine/memory/policy/mixed/tests.rs)
restores from memory buffers. A separate disk round trip fills both pages
with 128 predicates, attempts to overwrite the file, checks reuse from
both pages and verifies refusal of a new predicate. Controls corrupt a
witness and duplicate a predicate across pages with the overall digest
recomputed. Both generations must be rejected.

```bash
cargo test --locked -p sml-core --lib affine::memory::paged
cargo test --locked -p sml-core --lib affine::memory::policy::mixed::tests::retention -- --ignored --nocapture
```

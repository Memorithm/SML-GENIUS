# SML-TUTOR R7r — learning and reusing bounded loops

13 December 2026 · synthetic, offline CPU study · Rust 1.89.0 on Windows x86-64

The [R7q tree experiment](https://github.com/Memorithm/SML-GENIUS/pull/1248)
could not express the four early-stop functions. This separate
[solver](../crates/sml-core/src/tutor_rust_r6/curriculum/recurrence.rs) supplies
a post-test loop grammar. It identifies all four and reuses them after a disk
round trip. This is a bounded search with a complete reference examiner.
There is no autonomous invention of loops, deployment or write to production memory.

## Protocol

Build synthetic R2, R3, R6 and R7g banks and check all seven operations using
the existing native verifier. Keep the four R6 operations as possible bodies.
Each step updates x from (x, b), starting at a and keeping b fixed. Enumerate
one unconditional application, or a cap of two, three or four applications
with either no stop or a post-update condition. Conditions are either polarity
of x < b, x == b or a single bit of x. This gives 4 × (1 + 3 × 21) = 256
syntactic candidates. They may include equivalent functions.

Use the existing fixed 32-coordinate R7 order outside TRAIN and DEV.
Filter until at most one candidate remains or the probes run out. Compare
survivors in enumeration order against the entire reference, stopping each
comparison at the first discrepancy. No candidate becomes callable unless
all 65,536 outputs agree. A label count is the number of distinct selection
coordinates within a task. It excludes the separate reference comparisons.

For each of the four R6 bodies generate a reference by independently unrolling
up to three steps and stopping on x < b. The learner receives neither the
body index nor the stopping rule. It recovers the intended instruction in
all four cases. Learning costs 1,024 candidates, 60 selection labels, 1,549
selection predictions and 262,156 comparisons including duplicate checks.

## Reuse after reload

Write the four-byte version tag and four triples (body, cap, stop) to a
temporary file. Drop the first memory, reconstruct the verified parent bank,
then reload the 16 bytes. The file contains only instructions. Parent tables
and independent reference data are still required. Reload compares all four
functions with those references before installing any rule. It rejects wrong
lengths, illegal instructions, duplicate semantics and swapped or changed
references. It does not authenticate the provenance of the caller's data.

For each learned loop i and each R6 suffix j, generate a new target by
applying j once to (loop_i(a,b), b). All 20 original and derived functions
are distinct by full table equality. No bare loop solves any of the 16 new
tasks. With composition allowed, compare the following searches.

| Search over 16 tasks | Exact | Candidates | Selection labels | Selection predictions | Exam comparisons |
| --- | ---: | ---: | ---: | ---: | ---: |
| All loops × suffixes | 16 | 16,384 | 330 | 21,766 | 1,048,584 |
| Four reloaded loops × suffixes | 16 | 256 | 26 | 284 | 1,048,576 |
| Required loop omitted, fallback enabled | 16 | 16,384 | 330 | 21,760 | 1,048,592 |

Each omission removes the loop used to construct that target. The remaining
three rules alone solve 0/16. On a miss, search every rule except the ones
already tried. Both phases read prefixes of the same coordinate schedule,
so their union has the length of the longer prefix. All candidate predictions
and exam comparisons are charged. Transfer leaves the snapshot unchanged.
Afterward, all four recalled functions still agree with their full tables.

The smaller candidate set cuts selection predictions by 98.70%. Adding exam
comparisons gives 1,070,350 versus 1,048,860 predictions, a 2.01% reduction.
Reload alone adds 262,144 comparisons. A single batch with reload therefore
costs more predictions than the full search, even before initial learning.
Counts exclude bank construction, test assertions and disk I/O. Predictions
have different costs, so the counts do not measure elapsed time.

As a negative control the 36 three-bit parity branches from R7q remain
unsolved by both the loop and composition grammars. The benefit is confined
to tasks reusing a supplied family of control structures.

## Reproduce

The [tests](../crates/sml-core/src/tutor_rust_r6/curriculum/recurrence/tests.rs)
also exercise nonstandard caps, both bit polarities, equality, an alias,
a full memory, malformed reloads and a discrepancy at the last input.

```bash
cargo test --locked -p sml-core --lib curriculum::recurrence -- --nocapture --test-threads=1
```

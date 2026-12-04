# SML-BCD/33 — inverse associative causal retrieval

Previous readers retrieve effects from a known intervention source.
This phase retrieves sources from a specified state coordinate or
readout effect in an inclusive depth interval. A SourceHit contains
the source, number of affected cycles, and first/last affected depths.
Results are sorted by source coordinate, independent of stored order.

CompactReport::sources_for and sources_for_bytes implement a linear
reverse lookup through the shared validated run parser. Sparse
membership uses binary search; bitmap membership uses a bit test.
Run overlap contributes counts without per-cycle expansion. The
entire report is validated before any successful result is returned.

InverseIndex borrows immutable BCD1/BCD2 bytes and builds exact
whole-horizon membership while validating the complete report.
Each target coordinate has a 256-bit source bitmap; another bitmap
represents readout changes. The source offset table is built in the
same pass. Retained table bytes: 2048 + 256*32 + 32 = 10272,
excluding metadata and borrowed input. No full trajectory is decoded.

For a query, enumerate set bits of the target's source bitmap.
Each candidate is verified against its original runs up to the
requested last depth. Whole-horizon membership alone is not sufficient
for narrower windows. The results are exact for the stored reports,
not probabilistic or approximate. A source hit is evidence of an
observed intervention effect under the stored context, not proof
of a unique causal mechanism or of generalization to other contexts.
No multi-source interaction inference is performed.

Tests cover state/readout targets, source indices at word boundaries,
non-monotonic source order, sparse/dense/empty runs, all contiguous
windows of a 19-cycle report, both formats, invalid intervals and
malformed suffixes. Compare both lookup methods with independent
full-report aggregation. Whole-horizon membership count must equal
the number of exact whole-horizon hits.

Hosted benchmark: 432 controlled report configurations, seven paired
trials per configuration (3024 pairs). Widths 32/128/256, horizons
16/128, sources 1/16/32, four report patterns, BCD1/BCD2, groups
of 1/8/32 reverse queries alternating full and four-cycle windows.
The linear comparator uses the same direct membership tests and
interval arithmetic, not full decoding. Measure build, query and
cold total time, warm/cold paired ratios, index bytes, whole-horizon
candidate counts and verified window hit counts. Every timed result
must equal the independently aggregated original report.
No speed threshold. Combined process RSS is not isolated arm memory.

Run:
    cargo test --locked -p sml-core --lib boolean_causal_compact
    cargo run --locked --release -p sml-core --example boolean_causal_inverse_index

No default change, physical-host dispatch or wire-format change.
This is a candidate building block for SBG/MOR associative memory,
not yet an integration. Next: use measured candidate selectivity and
index costs to decide whether to combine with temporal checkpoints
or retain the simpler reverse scan; qualify real recurrent reports
and cross-context provenance before model integration.

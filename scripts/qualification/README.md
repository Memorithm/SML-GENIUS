# Reader qualification on synthetic DEV

Memorithm · 2026-12-25 · audited SML-GENIUS base `546f7b2d3adc2113a22ec9ee57ac4aaab5e797ee`.

This independent control exercises the built `sml-tutor-a5` via
`--a26-read IMAGE PIN EPISODIC PIN JOURNAL` and `--a27-read`.
It changes no model code, learned state, routing, budget or default.
Final integration and corrections to the reader remain with Iris.
The NIR connection tracked in #1365 and the R3 work in #1363 remain open
as separate evidence requirements. This script cannot prove a particular
backend was used.

## Reproduce

Use Python 3.11+ on Linux. Run in an isolated private checkout with
trusted release binaries and owner-supplied independent SHA-256 pins.
Only the example variables refer to private artifacts. Do not commit any.
The comparator runs these two flags on each executable with the same
images. The first is the baseline. Use absolute paths.

```bash
python3 -B scripts/qualification/test_reader_contract.py
python3 -IB scripts/qualification/reader_contract.py \
  "$BIN" "$BIN_PIN" "$IMAGE" "$IMAGE_PIN" "$LESSONS" "$LESSONS_PIN" \
  --compare "$CANDIDATE" "$CANDIDATE_PIN" --qualify
```

Without `--compare`, only the first binary runs. Audit mode produces JSON
even when strict obligations fail. Add `--qualify` for exit 2 on a negative
verdict. Malformed output, pin drift or a failed process invalidate a run.
The clock column is excluded from parity. Record hardware and compiler
separately. Latencies are for inspection. Use repeated AB/BA measurements
with independent cold-process trials for performance comparisons.

## Oracle and limitations

- 516 generated rows in French and English. Every scored supporting turn
  contains one statement within one page. No semantic label is supplied to
  the reader. These fixtures are public diagnostics. Exclude them and their
  families from any independent TEST or training corpus.
- 144 near or distant NLI pairs. Within each pair, the hypothesis remains
  fixed and the premise changes. Check both directions, negation, paraphrase,
  exact quantity and binding to the correct object. A reversed positive
  relation alone leaves its converse open. Both decisions must be correct
  for pair credit.
- Missing observations, distant unrelated content, conflicting facts in both
  orders and incomplete conjunctions require abstention under this proposed
  safety contract. Report these separately from ordinary NLI accuracy.
  Repetitions and template variants are correlated.
- Q/R include date filtering, updates, conflicting observations, arithmetic,
  retained conversations and reset. Exact normalized strings are intentionally
  narrow. They do not measure free-form recommendation quality.
- The strict score also checks the structured references, nonzero evidence
  size within the 1024-byte limit and the expected source set. For answer
  text, citations must agree with the receipt. An abstention must carry no
  asserted source. A reader exposing retrieved context in these same fields
  needs a distinct receipt for cited evidence. Never infer a bad source from
  a missing receipt alone.
- The address check applies to these controlled, single-statement facts.
  A native subset can renumber a citation. In 0:30:1, [#0] cites source 1
  from session 30. The episodic path may repeat the statement index.
  The long incomplete fragment has no admissible evidence. Multi-page
  statements and non-identical page and sentence numbering require separate
  source-span instrumentation. This panel alone neither proves provenance
  nor certifies the model, cache, checkpoint, production or training.
- A fix belongs in the accountable reader path. Keep historical HANS,
  industry, long-memory, retention, typed procedural and analogy comparisons
  separate. Record gains and losses and use independent sealed examinations
  before any promotion. Roll back the diagnostic by removing this directory.

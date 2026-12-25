# A27 R3 language organ — first executable connection

The SMD-1 v1.3 R3 campaign (#1362) produced a frozen MSB-tree next-byte
checkpoint. Its improved DEV loss is not evidence of logical entailment,
memory, instruction following or mathematical reasoning. The exposed Q4
predictor observes only the previous two bytes. It is not a replacement for
the native A26 image or the checked episodic reader.

This first opt-in connection uses the **existing** Q4 checkpoint loader and
native predictor inside the same checked EPA journal as A26. The expert only
answers explicit lexical continuation comparisons. It never picks an answer
to a semantic question, modifies facts, injects a candidate into conversation
memory, changes the evidence budget, or learns from the journal.

## Interface

```
sml-tutor-a5 --a27-r3-read IMAGE IMAGE_PIN EPISODIC EPISODIC_PIN JOURNAL \
  CHECKPOINT_DIRECTORY Q4_PIN METRICS_PIN MANIFEST_PIN
```

All three checkpoint pins must come from the trusted owner-side retained
training receipt, independently of the checkpoint. They are intentionally
not embedded in the code or committed with private weights. The loader
verifies the complete receipt, metrics, snapshot, Q4 content, MSB factorization,
and a maximum of 50,000,896 parameter slots. A terminal receipt rechecks the
checkpoint; failure or absence of that receipt invalidates the run. The
checkpoint must remain immutable for the duration of a run.

The normal checked `M/D/E/T/Q/R/N` operations retain their established
behavior. The new `L` row requires an explicit R3 profile:

```text
L<TAB>-<TAB>context<TAB>alternative0<TAB>alternative1[<TAB>...]
```

At least two previous UTF-8 bytes and 2–8 nonempty alternatives are required.
Limits: context 4096 bytes, each alternative 256 bytes, 1024 language rows and
1 MiB scored alternative bytes per invocation. Controls are refused. Each
candidate is scored as a separate document, conditioned on the same context.
Mean negative log2 likelihood per alternative byte is the score (lower is
better); ties favor the first ordinal. The eighth output column contains the
zero-based chosen ordinal followed by a colon and the per-alternative losses.
The operator is `r3_language_only`, with no asserted evidence. It does not
emit or ingest the selected text. This is a fluency signal only, not a proof
that alternatives are semantically equivalent. Different lengths are normalized
per byte, but local language likelihood is not general semantic quality.

A diagnostic `--episodic-r3-probe - - EPISODIC EPISODIC_PIN JOURNAL ...`
uses only the checked episodic reader plus the language organ; it is not an
A26 image and cannot qualify the complete model. The regular A26/A27 entry
points reject `L` and remain unchanged. No promotion or default change.

## Evidence and next gate

- Synthetic actual MSB checkpoint: compare continuation losses to the independent
  grouped evaluator, not a mock score. Check deterministic ordering, malformed
  inputs, failed pins and modified Q4 content.
- Paired checked reader with/without an interleaved lexical row: identical
  ordinary answers and evidence, no lexical content in memory, exact historical
  reader path. Run full workspace formatting, Clippy and tests.
- Next: guarded local read of the owner's exact retained R3 checkpoint through
  RemoteOps, with an authorized immutable snapshot on Thor if needed, together
  with the pinned A26 and episodic images. Two independently authored French
  and technical-English DEV panels, exact matched budgets, including grammatical
  preferences and fluent but false answers, named entities, quantities, refusals,
  citations, HANS, mathematics and memory. Preserve TEST unopened. Report gains,
  losses and latency/resource use. No automatic transfer or mutation of A26.
- Only if the linguistic signal is genuinely useful on prospective cases:
  connect it to candidate generation/selection where an independent semantic
  contract guarantees the identical fact, role, quantity and evidence; use
  baseline on ambiguity. A separate retraining/continuation contract is required
  for weight transfer. A raw MSB checkpoint is not an A10 bank, and no numeric
  conversion or copying into that bank is defined here.

FR : premier raccord fonctionnel et opt-in du candidat R3 à A27, limité au
classement linguistique explicite. Pas de preuve d'amélioration du modèle
complet. Les réponses et preuves A26 restent prioritaires ; qualification
indépendante requise avant activation automatique.

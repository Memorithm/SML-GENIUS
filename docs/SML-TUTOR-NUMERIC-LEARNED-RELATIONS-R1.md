# Numerical reader — learned source relations (research R1)

## Scope and entry point

This is an isolated source-evidence research path, not a production reader or
semantic certificate. It changes no legacy/default answer admission, model
weights, training bank, persistent memory, or generation path.

The entry point is the native `sml-tutor` example
`learned_numeric_span_probe`:

- default: learn ordered evidence spans from TRAIN annotations and propose
  spans from independent source-only document parts;
- `--relations`: construct exact-rational affine relation hypotheses from the
  learned span proposals;
- `--joint`: additionally train a joint ordering model on a second set of
  TRAIN documents with exact relation-tuple annotations. Rank candidates on
  document parts supplied without labels.

The JSONL interface requires explicit document and question/passage
identities. It rejects duplicate parts, overlap between the three document
splits, unknown fields, invalid evidence, and incompatible annotation
fields. It has no answer-label field. This repository does not ship the
private experiment inputs or learned weights.

## Contract

1. **Source lattice:** UTF-8 byte intervals are exact and source-local.
   Maximum eight consecutive tokens per span; bounded document, total
   candidate, annotation and vocabulary sizes. No irreversible collapse of
   different ordered roles into an XOR signature.
2. **Span preferences:** four separately learned fields (left role, right
   role, factor, offset), deterministic pairwise updates over Boolean
   lexical/context indicators. Fit receives explicit source annotations.
   Inference receives only raw text. Source occurrences are not independently
   verified entity identities. Unrepresentable fit anchors are counted.
3. **Relation hypotheses:** preserve ordered roles and exact rational
   coefficient evidence. Bounded same-sentence combinations, no assumption
   that a shared numeric value proves identity. A truncated sign, comparative
   suffix or ambiguous multiplier does not certify a scalar. Explicit
   budget-exhausted and unresolved-cue counters.
4. **Joint ordering:** actual generated tuples are the training candidates;
   annotations provide partial exact-match supervision. Other candidates are
   unqualified, not proven false. Keep the same scored candidate pool and
   compare a deterministic prior with a learned ordering. Both lists are
   capped per source part, and all results are non-admissible.

The path is a proposal source for a future Compose-to-Witness interface.
Witness must verify semantic roles and provenance independently, including
reference resolution, units, scope, time, ambiguity and dependency closure.
A rational relation plus a high learned score is not sufficient. Neither
this parser nor the ordering model may validate its own output.

## Observed qualification (private TRAIN-derived diagnostic)

The prototype was ported to Rust rather than silently replacing the method.
The span learner was fitted on 48 manually annotated TRAIN documents,
then the native source-only path reproduced all 6,720 ordered proposals and
scores on 70 further internal TRAIN documents. A single fit anchor was
outside the lattice. This is native parity, not a new held-out score.

The initial native relation composer matched all 20,164 prior diagnostic
tuples. Source-local ambiguity guards then retained 19,783, including all
64 previously retrievable exact annotated tuples across 126 nonambiguous
relations. Four source parts exhausted the composition budget; exhaustion
remained explicit.

The joint model fits on the first 46 of those source-only documents using
partial relation annotations; the last 24 document identities are held
apart. In the guarded candidate pool, 6,775 hypotheses are scored. The
native ordering reproduces 592/592 retained prior/reference records, including
scores. Among 50 nonambiguous annotation targets, the deterministic prior
recovers 7 with the top four per source part, and the learned ranker 16
(+11/-2 paired, 100 retained hypotheses each). The previously unguarded
learned ranker recovered 13; the guarded version retains those 13 and adds
3 on this same diagnostic cohort. This is a retrospective safety
comparison, not a fresh independent test and not a semantic proof.

The proposal ranking is **not promoted**: it loses some prior targets, still
ranks unqualified interpretations, and has no independent proof of language
understanding. No historical benchmark examples or expected numerical
answers were supplied to the learner. The 1,422 historical questions are
sealed from training and tuning. The 359 acquired individual historical
successes remain protected; no new historical success is claimed here.

## Reproducibility and next gate

Run Rust formatting, tests of the source lattice, budget and split refusals,
exact rational candidate construction, and actual native CLI replay on
authorized caller-supplied annotations. Qualification of the reader itself
requires a separately implemented Witness, a matched-budget full TRAIN
diagnostic, then a frozen historical evaluation only under the existing
admission contract. Default behavior must remain unchanged, and any
promotion must preserve all individually acquired successes and avoid new
incorrect admissions.

FR : apprendre à repérer et ordonner des hypothèses ne prouve pas qu'on a
compris l'énoncé. Les scores ci-dessus concernent uniquement des relations
annotées, et ne justifient aucune admission ni progression du score global.

## Independent local Witness (diagnostic mode)

The additional `--witness` mode rereads the source part using a separate
closed grammar. It has no access to the learned scores or proposal scalar
parser. It binds ordered named referents, an explicit shared item or age
dimension, exact coefficient spans, and the difference between a local
assertion and a conditional premise. Unparsed clauses remain unknown. A
conflicting ordered tuple is a binding mismatch, not a proof of logical
negation. A local certificate cannot admit an answer, and does not resolve
references or closure in the rest of the document.

On the same final 24-document internal diagnostic cohort, the independent
reader found five local relations in four source parts, leaving 75
sentences unread. Each candidate list recovered all five exact annotated
local certificates; 0 additional answer admissions. The 48 ranked source-part
outputs remained exactly the prior outputs when the Witness fields were
removed. The low coverage is explicit and motivates extending faithful
source reading, not relaxing verification.

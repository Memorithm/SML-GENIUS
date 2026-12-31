# Langlands native referent proposals — R6 research-only

Destination: SML-GENIUS, accepted base `68934f2ced144c76380490d1fbaad8978c71693e`.
The actual broad numerical-reader custody entry point now has an **opt-in** sidecar:
`sml-tutor-a5 --numeric-referent-proposals`. The ordinary reader and its four
arithmetic-role slots are not changed. The 18 typed literary referent categories
are NOT mathematical participant bindings, proof, co-reference identities, or
an accepted mathematical program.

## Contract

- Read a caller-pinned pair of private learned checkpoint files and caller-pinned
  raw input JSONL. No default checkpoint, answer field, training, or export of
  source text. Preserve independent question and passage byte identities; the
  existing source-custody audit is called before proposing, not replaced.
- Enumerate the implicit raw non-whitespace Unicode scalar span lattice.
  The score is a learned endpoint/type likelihood plus a learned length-bin
  likelihood. Split every end range into disjoint power-of-two length ranges,
  not a maximum span width. The range-maximum heap gives an exact prefix for
  that objective with deterministic tie breaking. Its independent exhaustive
  tests cover Unicode, ties, prefixes, missing bins, and refusal.
- Use the explicit caller-provided source, endpoint, index, frontier, result,
  work and model-file budgets. On a hard refusal, no partial candidate list is
  returned for the row. The rank work counter is not a FLOP or elapsed-time
  measurement. The global rank sums the per-type work; the row limits the
  total across both source parts. A prefix is not complete enumeration;
  absence is unknown. All proposal scores are integer quantities. If the widened
  internal integer cannot be represented by the JSON Value transport, the
  entire row is explicitly refused; other source rows still complete.
- Rerank the same retained candidate set using learned, type-conditioned,
  raw span-level features. Retain the baseline and reranked orders and scores.
  Types with no positive evidence in the training candidate pool are explicitly
  unsupported; their candidates remain in the returned pool, but after
  supported types. No numerical or semantic acceptance follows.
- Preserve the original reader's unresolved counts and flags. No new
  candidate becomes a learned relation certificate, a resolved goal, or a
  witnessed inference merely because it is highly ranked.

## Native usage (research-only)

```
sml-tutor-a5 --numeric-referent-proposals \
  INPUT INPUT_SHA BASE_MODEL BASE_SHA RERANK_MODEL RERANK_SHA \
  MAX_FILE_BYTES MAX_ROWS MAX_MODEL_BYTES MAX_SOURCE_BYTES MAX_ENDPOINTS \
  MAX_INDEX_CELLS MAX_FRONTIER MAX_RESULTS MAX_RANK_WORK MAX_TOTAL_WORK
```

Input rows have only `question`, `passage`, `question_results`, and
`passage_results`. Each source part is identified by its exact digest. The
model's numeric type ordinals use the output `referent_types` vocabulary in
the final receipt. Limits are explicit operational envelopes, not learned
semantic maxima. Do not pipe this diagnostic output into an automatic
admission path.

## Engineering and research evidence

The private training partition used author-disjoint out-of-fold predictions:
45 documents, 35 author families, 387,664 candidate rows, 8,785 annotation
matches in the retained pools. A separate set of nine internal development
documents had 2,788 typed mentions. Their exact unchanged 75,400-candidate
pool contained 2,023 annotation matches. At 1,182 retained predictions,
baseline and reranking had 446 and 1,119 exact matches respectively. At
4,716 predictions: 677 and 1,802. These are **internal development candidate
metrics**, not official benchmark accuracy or proof of generalization.

The initial actual native CLI replay reproduced both full candidate rankings
and all selected existing custody flags exactly on all nine prior raw inputs.
The bounded fixture tests invoke the actual CLI and check source custody,
unchanged candidate sets, and fail-closed budget refusal. A public benchmark
score is not claimed. Full official data admission and a recognized scorer
for end-task identity/relation reasoning are still required; no official
DEV or TEST labels were used. Private source text, annotation, and trained
checkpoints are intentionally not included in this repository.

Rollback: omit the opt-in flag and retain the original reader. This work adds
a proposal interface, not a production route or promoted checkpoint.

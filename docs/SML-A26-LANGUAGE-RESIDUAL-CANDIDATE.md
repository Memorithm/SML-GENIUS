# A26 additive language bank — optional fallback when exact parent deltas are missing

`SMGCC005:language-residual-v1` is an explicit, independently pinned opt-in candidate, not an exact continuation of the old A10 quantized statistics. It embeds the complete original A26 or SMGCC004 parent image byte-for-byte, two independent language banks learned from newly admitted FR/EN TRAIN only, and a compact pinned lineage record. No nested residuals, no overwrite, no modification of the original heads/experts/graph/CCOS scope, permissions or memory journals. The parent digest, new-bank digests, independently pinned NEW-only delta catalogs and evidence remain bound to the candidate. Parsing preserves the native graph's exact offset inside the outer container; its checkpoint scope reflects the original parent rather than claiming the new bank has already modified archived memory.

`sml-ccos-image attach-language-residual A26 PIN ROOT FR_NEW_CATALOG FR_PIN EN_NEW_CATALOG EN_PIN EVIDENCE_PIN NEW_IMAGE` runs the same native integer-to-language-bank reduction over NEW-only `SML10D01` catalogs and rejects PARENT rows in this distinct lane. New delta files come from separately admitted corpus frames and physical GPU training route in #1354; no corpus or model execution bypass follows from the format. No old Wikipedia restart or quantized inverse is needed. The same reader can still open the original image, and `--a26-read` on this wrapper is the baseline (OFF). OFF verifies the outer image and keeps only residual offsets/digests, never materializes the additional banks or loads a second reader; ON lazily reads and re-verifies them. Whole-image digest verification remains a transient startup cost.

An explicit `--a26-residual-read IMAGE PIN MODE WIDTH BYTES RESIDUAL_MILLI JOURNAL` selects a fixed blend of the two language reranking signals in the existing A26 reader. `0` runs the original scorer path with exactly the same rank inputs; `1000` selects the independent new bank signal. Do not mix the user's model across inference modes by default. The baseline, learned residual and blend are alternative candidates, not an automatic promotion. The addition affects A10 language/semantic retrieval ranking only, not the exact ANF core, memory permissions, numerical experts or other model organs; it does not establish language comprehension or ANF speed by itself.

A suitable prospective evaluation fixes the old A26 identity, same heldout documents, permissions, profiles, candidate limit, same hardware and code. Choose among `{0,250,500,750,1000}` only on a separate, preregistered DEV plan; retain all old panel outcomes, then evaluate language comprehension, metacognition, mathematics, HANS, retention and p50/p95/throughput on untouched panels. No rank or loss regression can be silently promoted. Exact parent sufficient statistics are still preferable when available; this fallback is intentionally a different candidate, not a reconstruction.

## Reuse of existing French quarantine packs

`legacy_french_candidate_stage.py ROOT RECEIPT_SHA common|fineweb NEW_OUTPUT` preserves exact old receipt/body/manifest pins and document/separator offsets. The common lane can produce bounded DataTrove-compatible JSONL candidates with original creator, source URL, group, receipt and source row identity, retaining a lossless UTF-8 parent-to-piece ledger. A source without exact HTTPS provenance, missing rights metadata or too-short piece remains explicitly withheld; original labels are never minted into reviewed authority. The FineWeb candidate lane has no document-level creator/rights and is retained in quarantine, not silently counted as TRAIN. A pre-existing candidate receipt is not a complete SEEN or near-search proof; run the new native Corpus Factory global graph and independent rights/history/split admission before training. This bridge avoids acquiring the same public source again merely to change its format. Synthetic adapter-to-R0 export verifies exact candidate metadata without minting approval. No real private candidate contents are included.

The preceding A10 integer-delta worker (accepted SML SHA `76958d11bd27c2ad9677ebb9af76772a716cea9c`) was qualified on real integrated Vulkan GPU: 33,554,432 counters and the entire 134,217,768-byte synthetic delta equal the independent CPU oracle. The owner-admitted archived-statistics search did not locate a complete matching roster within its bounded private roots. This is not a global absence claim. It is the reason to prepare a separately versioned additive candidate; physical model training, end-to-end residual influence, real source admission and paired evaluation are still unqualified. The separate numeric native ANF replay changes only the arithmetic execution arm of the existing frozen V1/V2 selector; it does not prove a semantic A26 result.

## Single-language native checked candidate

The new `SMGCC006:language-residual-single-v1` isolation format stores the full
immutable parent, a new bank for exactly one independently admitted language,
and the original bytes of the opposite language bank. The lineage contains
one NEW-only delta catalog and the selected lane; decoding refuses an altered
opposite bank even when the frame and lineage are independently re-pinned.
There is no invented empty EN or FR training delta.

```
sml-ccos-image attach-single-language-residual A26 PIN ROOT FR|EN NEW_CATALOG CATALOG_PIN EVIDENCE_PIN NEW_IMAGE
sml-tutor-a5 --a26-read NEW_IMAGE PIN EPISODIC PIN JOURNAL --language-residual 250
```

The checked ordinary reader retains the episodic reader, decisions, EPA and
historical zero-strength rollback. The optional residual acts only on the
fallback's lexical/distributional language reranking path. With a single-lane
residual, choose the language using the unchanged parent banks; an opposite
language question takes the exact OFF path. Same-language scoring uses the
new lane, without reclassifying the language against the new bank. The old
bilingual format and historical baseline reader remain available. This is a
connection and assembly contract; independently pinned source rights, corpus
history and split review, physical integer-delta learning, and real paired
model qualification are still required. No fabricated source admission or
automatic promotion.

### Private research lane with unresolved historical exposure

When the exact old sufficient statistics are absent, do not claim independent
NEW-only admission. A separate explicitly owner-approved research lane uses
`SML_A10_FRAMED_RESEARCH_V1`, `RESEARCH_TRAIN_ONLY`, source catalog/order/pin,
rights/privacy review evidence, parent pin, exact counts, and
`history_status=UNKNOWN_NOT_QUALIFIED`, `scope=PRIVATE_RESEARCH_NOT_PROMOTED`.
The ordinary admitted `--fit-physical` command refuses this receipt;
`--fit-physical-research` requires it and performs the same physical GPU-only
worker. The distinct delta catalog `SML_A10_DELTA_RESEARCH_V1` accepts only
`RESEARCH` rows, never admitted `NEW` or old `PARENT` rows.

`attach-single-language-research` emits `SMGCC007:language-residual-research-v1`
with explicit unknown-history lineage. It still checks the exact parent and
preserves the opposite bank, and ordinary checked reads still default to the
unchanged parent's bank. The additional learned bank is available only through
explicit `--language-residual` (or old experimental residual entry point).
This experimental candidate does not qualify as a production training release,
and does not change rights/history approval for the standard admitted lane.

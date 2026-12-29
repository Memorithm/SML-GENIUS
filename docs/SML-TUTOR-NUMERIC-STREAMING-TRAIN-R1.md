# Numerical reader — streaming relation learner R1 (research only)

**Status:** experimental, no production admission, no change to default reader or model weights. Destination: `sml-tutor`'s existing numerical reader (`episodic::operations::extended::ir::characterization`). The executable example `numeric_streaming_train` consumes the source-bound `grounded_problem::inventory_research` path, preserving single-part source occurrences without fabricating a passage. Existing `inventory`/`observe`/Witness admission contracts are unchanged. This work does not yet demonstrate additional autonomous answers on the frozen 1,422 cases.

## Evidence and distinctions

- Source intake: 29,837 MathQA TRAIN rows (Apache-2.0), 7,943 DMath TRAIN rows (MIT), 97,467 original AQuA TRAIN rows (Apache-2.0). 50,234 AQuA rows remained after exact deduplication against the previously ingested corpora and scope filtering. Only authorized TRAIN records were processed. No third-party dataset code was executed. Provenance pins: MathQA archive SHA-256 `7344f30456a7aef3176d4866cc953b35b41bec44eda6b00cdbcfde2876b2f07a`; DMath revision `149a7403619ac1bd6ed10f50694ad82699d5cc03`; AQuA revision `26b64ed1f22208c6742f47df547dfd65088ec30d` and TRAIN source SHA-256 `35b70c7cb1660c34d302bb932dfd3656ce3d05e8c982c797767fec31d7d1e0ba`. Attribution: [MathQA](https://aclanthology.org/N19-1245/), [DMath](https://github.com/JiwooKimAR/dmath), [AQuA](https://github.com/google-deepmind/AQuA). No data, private artifacts or trained weights are supplied in this source-only lot.
- Native read-only throughput: 50,234 unique AQuA documents (46,537 supported by current inventory), 2,095,828 candidate relations, 95,455,402 feature occurrences, 41.69 seconds; peak child RSS 49,588 KiB across preprocessing and native reader. Feature occurrences are **not** unique facts, verified relations, or learned knowledge.
- Native training replay: 9,888 TRAIN documents, 11,881 reachable weak positive relation labels, 548,013 unselected contrast candidates, 708 unreachable labels. 67,500 retained features. A candidate absent from the source annotation is not necessarily semantically false. The example is a research ranker, not a proof or a Witness replacement. The 1,355 held documents are source-only during inference; their labels are used by the separate examiner. Neither historical evaluation labels nor held labels are supplied to this learner. Exact earlier 359/1,422 score remains a reference, not a result of this candidate. No claim of sustained processing of a billion facts.
- Compared to the original two-part inventory on the same 11,197 annotated relations, the research single-part correction makes 2,035 additional relations accessible (3,030 missing → 995). This is an extraction measure, not a solved-problem count. Explicit fractions are preserved as composite quantities in preparation; their components are not silently treated as unrelated source quantities.
- Native paged key store: identical 1,355 held predictions versus the RAM-weight reference. Out-of-core immutable merge compaction observed peak 24 active runs, 16 committed at end from 39 input runs. Exact-key cache: 6,518,983 pivot lookups and 1,145,883 disk row reads, ~82.4% avoided; 20.06 s compared with 24.19 s without cache on same input, peak 9,908 KiB. These are local CPU measurements, not physical GPU qualification or a model-quality gain. Native front coding and native SHA-256 eliminate runtime shell utilities in this implementation.
- Local default-path replay after the research inventory change: 1,422/1,422 record-identical historical traces, all 359 acquired correct answers retained, zero gain/loss and no training. This is a local candidate check (other inactive diagnostics coexist in that checkout); the exact source-only PR still requires its own CI and integration qualification.
- At the same held budget the broadened ranker improves new MathQA/DMath and AQuA diagnostics, but the original GSM diagnostic does not improve over the original narrow ranker. Thus no admission/promotion. Source-role comprehension and independent semantic verification remain the active blockers.

## Run contract

The caller must supply independently licensed and qualified, family-disjoint TRAIN and held manifests. Never pass historical benchmarks, reserved evaluation data, confidential-source material without authorization, or held labels. The executable verifies exact input byte hashes, rejects identical split files, requires each JSONL record to be bounded and newline terminated, and rejects labels in held. It is not a general corpus authorization or leakage detector: the caller remains responsible for source deduplication and protecting benchmark families. The private evidence receipt explicitly did not have an exact Astra reserved list; no universal overlap claim is made.

Example CLI (Unix durable-directory semantics; files must be read-only inputs under exclusive owner control):

```sh
cargo run --locked -p sml-tutor --release --example numeric_streaming_train -- \
  NEW_OUTPUT_DIR TRAIN.jsonl HELD_source_only.jsonl EXPECTED_TRAIN_SHA256 EXPECTED_HELD_SHA256
```

Optional final argument is a stop threshold in TRAIN documents. The learner stops at a committed block boundary at or above that threshold, emits no predictions, and resumes from the latest manifest when given the same input paths/hashes without the threshold. Atomic generation publication follows sync of immutable sorted runs and manifest. Compaction reclaims only superseded runs after the new manifest is committed. A pre-commit orphan is ignored, never used. Resume checks the source hashes, cursor boundary/count and every active run digest; corrupted material fails closed. Native front coding stores exact UTF-8 bytes and 64-bit counts, not hash-only identities. The on-disk weight vocabulary uses 64-bit offsets; its cache is bounded by both 4,096 rows and 2 MiB accounting. Only single process per output directory is supported; do not run two learners against one checkpoint. A host/process supervisor supplies wall-clock, disk and CPU quotas. This is not a hostile-host security boundary or fully crash-tested distributed storage.

Input record shape (span offsets are UTF-8 byte offsets from the original question/passage):

```json
{"index":1,"question":"Ada has 5 rings and receives 3 rings. How many rings now?","passage":"","labels":[{"op":"add","left":{"question":true,"start":8,"end":9},"right":{"question":true,"start":29,"end":30}}]}
```

This example illustrates the data schema only, not a certified lesson. Held records omit `labels`. Each output is a bounded candidate ranking and explicitly `admissible:false`; no weights are promoted. Corpus receipts, predictions and exact manifests should remain private. To close SML integration, independent Witness and Tutor must validate source-grounded semantics and qualification must preserve the 359 acquired historical cases individually, with measured genuine gain at comparable budget on the complete frozen 1,422 evaluation. Until that separate gate, this is strictly an engineering/diagnostic route.

## FR — conclusion

Le changement d'échelle est réel pour le débit et la reprise de l'apprentissage par blocs. Le modèle ne possède pas encore un milliard de connaissances qualifiées. Le lecteur de référence est inchangé ; les leçons restent faibles tant que Witness n'a pas indépendamment démontré leur interprétation, et aucune hausse du score historique n'est revendiquée.

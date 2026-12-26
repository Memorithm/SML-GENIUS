# Native trainer sharded catalog preflight — read-only
The existing per-manifest bounds (16 MiB, 100,000 documents) can prevent a corpus comprising 5–10 GB of shorter texts from being represented by a single manifest. A sharded catalog is an explicit ordered set with one overall independent SHA-256 pin, one exact native manifest SHA per member, and one shared data root. It does not assign roles or declare licensing, privacy, historical independence or training approval.

```
SML_NATIVE_MANIFEST_CATALOG_V1
shard<TAB>sha256
shard-00.tsv<TAB>...
shard-01.tsv<TAB>...
```

Actual native trainer preflight: `sml-sparse-gradient-stream-fit --verify-corpus-catalog-v1 DATA_ROOT CATALOG.tsv EXPECTED_CATALOG_SHA`. The real trainer's existing roster parser and document loader validate every native manifest and source without opening weights. Each shard must be an ordinary native TSV; the complete catalog rejects duplicate source path/digest across shards, TEST or unreviewed labels, noncanonical member paths, missing/wrong pins, duplicate/unsorted/nested shards, and global TRAIN/DEV byte/count budgets. Global deterministic order is all TRAIN rows in ordered-shard sequence, then all DEV rows in that sequence. Up to 128 manifests and 1M globally unique files, max 16 GiB TRAIN and 256 MiB DEV. Existing individual manifest caps and minimum native training-data budgets remain unchanged. The overall digest binds the ordered catalog and thereby each native manifest; changing the roster yields a different pin. No loader changes in actual training commands until the independent global cohort and continuation contract are qualified.

Native verification evidence: 32 authored synthetic TRAIN files × 2 MiB (64 MiB total), 2 authored synthetic DEV files × 2 MiB (4 MiB total), 4 separate manifests, real CLI success at the minimum byte admission, no model opened and TEST unopened. Independently re-pinned duplicate across shards and TEST role controls refused, wrong catalog pin refused, same-sized source corruption refused. Two Rust unit tests cover deterministic global ordering and independent digest checks. This is native-format/digest validation, not a learning result or real admitted dataset. Real pipeline still requires coordinated global role/alias/near-history proof and reviewed rights before producing catalogs usable for training. Checkpoint transition to a different catalog must be separately authorized and qualified with retention and rollback; existing training flags reject catalogs until that gate.

## Real source-scale candidate evidence and next gate

A public Common Corpus fragment at `PleIAs/common_corpus` revision `41a168bb09f9f77ab1161c1ad2dd6c82b0172d0b`, `common_corpus_1/subset_18_7.parquet`, SHA-256 `b02738e274fda907d542c7bb155488767d6d9b5efeb5c730b4790321f7104e9b`, 421,667,030 compressed bytes, was actually acquired and verified. Census 69,266 rows (3,693 declared French, 18,601 English); no Wikipedia or other outside-profile rows staged. The previously used S1b/SMD1 shard families are not a complete exposure inventory; a different shard path is not a proof of independence. `common_corpus_scientific_stage.py` selected only English OpenAlex entries labeled unversioned CC-By with source HTTPS, date, title and creator, retains the original identifier and deliberately unsupported candidate licence `CC-By-UNVERSIONED`. 847 profile rows, 773 staged source records / 778 chunks / 46,595,393 cleaned bytes, 74 refused, 12 bounded shards. Rights and technical-domain reviews not minted. No raw text published.

Actual R0/R3/R1 chain: all 778 candidates indexed and detector checked; 89 whole-document guarded English matches (2,402,975 bytes) and 689 abstentions or mismatches. Together with DILA pro+citizen 3,684 originals, 21 input roots contain 4,462 distinct source candidates / 89,499,914 cleaned bytes, 26,772 exact/provenance postings, 8,364 edges. Full rare-first external prefix join same 208 pairs as DILA-only result (none from/to scientific candidates at the threshold), exact SHA `082e354e6ec62d8aecba179e13a3668a30bcde5be555900d5f52ef0cc8965c27`; 10,042,508 document-shingle entries, 500 unique candidate pairs, 1,825,972 exact digest comparisons, 1,157,880,795 cumulative spool bytes, 15.421 seconds wall time and 13,840 KiB peak RSS. **89.5 MB unreviewed staged**, not admitted language or training data.

Separate public [OpenAlex work metadata](https://help.openalex.org/data/works/attributes/) was read in eight bounded ID batches. Of 773 expected source IDs, 705 exact matches; 68 unmatched, 59 unexpected returned IDs quarantined rather than silently remapped. Of 705 matched works, 648 reported `cc-by` at the best OA location; 29 reported NC or ND, 20 no recognized license, 3 other OA, 3 BY-SA and 2 public-domain. For this lane require exact matched ID, `cc-by`, a published version, DOI, no retraction and an explicitly selected technical field (engineering, computer science, mathematics, physics, materials, chemistry-related engineering, environmental/earth science, energy, decisions); no field or locator is a substitute for matching the actual source version or for an individual reviewed license decision. Metadata response receipts remain private. All conflicts remain quarantined. No automatic transfer of a license from one location/version to a different body.

`common_corpus_prose_segments.py` freezes a paragraph/sentence-preferred 512-word split with 768-word maximum, losslessly reconstructs each original prepared body, retains its parent identity, attribution and duplicate group, never changes language thresholds. On the same measured 156 metadata-eligible originals / 10,196,989 bytes, old whole-document guard accepted 13 / 269,342 bytes. 3,147 exact segments preserve every eligible byte, 2,424 segments / 7,747,872 bytes passed the same language guard (76.0% of eligible bytes vs. 2.64%, ~28.8×); 107 mixed, 607 unknown, 6 malformed, 3 other segments retained as refusals. This is a paired DEV diagnosis on the previously measured source, not a held-out detector accuracy result; no corpus admission. Independent authored fixture tests for source/metadata conflicts and exact split reconstruction pass. The native global graph must include original parent and all derived segments, with unchanged provenance and exact parent-to-segment ledger, before splitting roles. Never count original body and its segments twice.

A blind Common Corpus shard is an inefficient source for this particular objective: 421.7 MB compressed yielded 7.75 MB English language-qualified candidate segments after metadata triage, ~1.84% ratio before rights/privacy/history. Pure linear extrapolation would require ~272 GB raw for 5 GB of such candidates; this is a planning warning, not a measured yield at scale. Prefer direct source-specific bulk endpoints with dated metadata and explicit rights, e.g. [DGT-Acquis](https://joint-research-centre.ec.europa.eu/language-technology-resources/dgt-acquis_en) for aligned FR/EN institutional prose and [PMC Article Datasets](https://pmc.ncbi.nlm.nih.gov/tools/textmining) using only their officially supported automated access channels and commercial-compatible article-specific license metadata (the former FTP bulk files were removed Aug 2026). PMC is a scientific/health technical candidate, not all-purpose English. Keep technical publishers and document revisions separate, preserve attribution, version and third-party exclusions. French needs diverse contemporary sources, not only one DILA publisher or legal vocabulary. DGT-Acquis cannot by itself meet both language quality and independent TEST requirements.

The 89.5 MB real test wrote ~1.16 GB cumulative rare-first spool, ~12.94× staged bytes; a 5 GB candidate job at this density could write ~64.7 GB, 10 GB ~129 GB, absent skew/near growth. This is an estimate, not guaranteed runtime. Scale must use a separately verified suitable workspace with explicit storage budget and actual job receipts, not force the current cloud scratch or occupy Dell. Do not mark 5 GB achieved by counting compressed raw archives, refused or duplicate data, or original plus derived chunks. Production-ready requires a global admitted catalog, rights/privacy and historical coverage, and the trainer's actual read-only catalog preflight followed by a separately approved learning/rerun on a copy.

## Full-stock LEGI candidate profile (not admission)

The separate `french-legi-full-stock-v1` profile uses
`native_candidate_catalog.py --source legi-full-stock CATALOG SHA` and the
existing pinned native index/language binaries. The existing 512-document
daily pilot remains unchanged. This input requires the full-stock
unreviewed candidate schema, receipt supplied with an independently
retained SHA-256, sealed private SQLite ledger, matching source version,
archive and stage lineage, complete checkpoint, exact counters and
unique article identities. Recompute the exact-body connected components
over every source ledger row (including quarantined rows), including
deterministic representative and alias identity. Stream the accepted
shard roster in order against the independently pinned ledger; every
body, title, source identity, temporal interval, family and component must
match. Each shard is limited to 800 records and 4 MiB; bodies 128–262,144 bytes, matching both native binaries. Shorter bodies remain in the private ledger; existing per-document
and global envelopes are unchanged. Any missing, changed or re-pinned
inconsistent row is refused before native staging.

The workflow calls the test file directly; the executable test entry point
now explicitly runs unittest rather than silently importing it.
The engineering test exercises the actual native candidate preparation
and cold replay when pinned local Rust binaries are available, plus
changed metadata, incorrect component and false admission refusals.
This is a contract test, not a corpus-quality result. The real complete
LEGI source projection and physical native-preparation and global-dedup
receipts remain prerequisites; no full-stock performance or learning
result is claimed. Preserve whole component families, all alias lineage
and existing rights/PII/SEEN, independent evaluation and parent admission
gates. Use a private, bounded workspace with sufficient disk and inodes
(including SQLite temporary storage); never publish body text or private
receipt digests. Rollback: use the unchanged prior profile and retain
the source snapshot; no model mutation.

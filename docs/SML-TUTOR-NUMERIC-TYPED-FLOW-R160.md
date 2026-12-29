# Numeric reader: source-bound data flow and obligation closure (R160)

**Status:** experimental, no production admission, no historical learning.

## Purpose

Transport source observations, typed rate hypotheses, exact source spans, candidate dependencies and exact arithmetic certificates without discarding reverse or competing paths. Keep numerical agreement distinct from closure of the semantic obligations in the question. The native flow is callable as `characterization::typed_flow::audit`; the reader's existing default admission policy is unchanged.

- The original scalar inventory and all unparsed spans remain in the report. Rate witnesses remain available even if their source occurrence cannot be linked or its type remains unresolved.
- Candidate dependency closure traverses both directions of rate edges, without changing their physical direction. Reverse arithmetic use is division. It does not assert relevance or truth.
- At most eight arithmetic programs per document, four edges per path, and a bounded search. Alternate paths are retained where budget permits; per-occurrence receipts distinguish missing goal/item/path, ambiguity, arithmetic rejection and truncation.
- The independent raw-span obligation checker binds exact occurrences/operator trees rather than equal numerical values. Local expense subgoals cannot become balance answers without the other required stock and expense obligations.
- The independent native arithmetic verifier checks each program and its source-bound certificate. No diagnostic candidate can cross the production admission boundary.

## Reproducible scope and measured result

Rust 1.101.0, local isolated CPU, fixed 3,990 source-only TRAIN document selection from 4,094 rows; prior annotated holdout exclusions and content exclusions preserved. No answer columns were supplied to the probe. No training or tuning on the 1,422 historical records. The same candidate budget was used when comparing the R159 and R160 constructive path lanes.

| Measurement | R159 | R160 |
|---|---:|---:|
| Original occurrence slots | 15,928 | 15,928 |
| Unparsed spans retained | 612 | 612 |
| Reconstructed scalar candidates | 15,490 | 15,490 |
| Local rate witnesses | 1,351 | 1,351 |
| Unlinked rate witnesses retained | 29 | 29 |
| Candidate dependency IDs | 6,836 | 6,951 |
| Exact arithmetic candidate programs transmitted | 160 | 287 |
| Documents with candidate programs | 114 | 140 |
| Prior candidate identities lost | — | 0 |
| Independently source-bound expense subgoals | 3 | 3 |
| Complete supported source obligations | 12 | 12 |

Baseline graph had 5,424 candidate dependency IDs. R160 preserves 1,527 additional candidates in 943 documents. These are candidate dependencies, not certified semantic relations. R160 diagnostics: 5,788 slots have an unresolved goal, 5,264 no path, 1,923 unresolved item, 56 ambiguous paths, and 9 candidate-budget flags. The narrower state/budget checkers close only 12 source fragments, all transferred to the arithmetic verifier; **the additional 127 arithmetic programs produce no additional whole-statement proof**.

The R160 source-only request stream SHA-256 is `6ceac6637e99617fc90e351f043abe5f941eb15e90417b5bc5d54a327e5e57f1`; output SHA-256 `6d6631e2cdf77216bf190b3a621025f317be5625b7a148a2493779b74caaf3ba`. These private source documents and outputs are not included in the repository. The native probe reports its computation latency separately from JSON serialization. Observed p50/p95 R160 were 0.210/0.845 ms; this is not a production throughput or controlled performance claim.

The default-route frozen historical replay preserved all 1,422 records byte-for-byte, including all 359 correct cases (zero gains or losses); trace SHA-256 `0010679799b1767cba254f2ec3c0d1374298199d56fc4fd319405842d10c6318`. Candidate binary SHA-256 `4591996198eb534fd6d14fb46af54c07a3e050ea99905cfa78cf7e81f85275d4`. No historical examples were used to change the candidate.

## Remaining bottleneck

The data conduit no longer discards the additional bounded arithmetic paths, but role/event assignment, goal identification and semantic coverage are still insufficient. The next research lane must compose rates into event intervals using source-bound actor, item, time and other dependency scopes, and verify closure independently instead of selecting the highest arithmetic candidate. Any future admission requires an independently measured semantic proof and non-regression, not this transport receipt alone.

---

**Résumé français :** la circulation native des informations est élargie, avec 127 programmes arithmétiques supplémentaires à budget égal et aucune perte des programmes précédents. Les 359 acquis sont préservés individuellement; aucun nouveau succès historique n'est revendiqué. La priorité suivante est la fermeture sémantique complète des événements et des dépendances.

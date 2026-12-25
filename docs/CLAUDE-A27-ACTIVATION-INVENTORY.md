# Claude contribution inventory and A27 activation boundary

Source: GitHub pull-request bodies matching explicit Claude Code attribution markers, searched on 2026-12-25. 95 distinct merged PRs identified in Memorithm/SML-GENIUS; authorship is based on explicit annotations, not the shared Git account. This is a discovery inventory, not proof that every module is called in A27. The exact integration base is `0fbf4f4420fc8372a1a04f3e0f7ef89a7d219e5e`.

## First activation tranche

- CSL-1 (#1340/#1343): Tutor's normal ANF and mixed mathematical entry points select Compose mode, preserving explicit Witness-only rollback. Witness learns a new XOR over previously certified composed features, with own GF(2) full-rank fit, independent TRAIN holdout, complete existing examiner and retention. Legacy checkpoint formats remain unchanged; registry provenance distinguishes actual Witness, Compose, sparse-ANF and Witness-transfer outcomes. No actual A26 weights modified. The actual Tutor destination on two deterministic twelve-input lessons with 64 TRAIN rows per lesson certified both in Compose mode, with explicit Compose then Witness-transfer provenance, and 8,192 exhaustive re-examination decisions. This is a bounded synthetic learning test, not language-model performance.
- Episodic (#1334): A26 now defaults to checked episodic+EPA via `--a26-read IMAGE PIN EPISODIC PIN JOURNAL` (both pins required). Explicit historical replay remains available via `--a26-baseline-read IMAGE PIN MODE WIDTH BYTES JOURNAL`; the original six-argument syntax is an explicit legacy profile selector. A27 is a compatibility entry to the same checked reader, not new weights. Owner-selected A26 default does not establish regression-free production qualification. Real quality and latency require owner-authorized replay with the actual private lesson image. Claude's report observed HANS 15,002→29,508 /30,000, LongMemEval-S strict 25→58/280, but 17→13 correct refusals and 16→8/160 unseen maintenance wordings; these are reported historical results, not current A27 qualification. Do not equate the old A26-only replay with an episodic evaluation. Independent CPU-isolated check on 2026-12-25 recovered the exact private lesson artifact and historical 30,060-row input/gold fingerprints, then ran the episodic-only reader: HANS 29,508/30,000, industrial NLI 33/60, zero abstentions. This reproduces the former HANS report; no paired A27 unified or fresh holdout result, no raw private artifacts committed.
- SMD/SMM (#1336/#1338/#1342/#1344): connect via native manifests and the existing MSB trainer; rights, SEEN, independent DEV/TEST separation and resource admission remain mandatory. No automatic ingestion of restricted or unverified corpora.
- MSB tree (#624/#626): the current stream trainer offers the explicit MSB path; preserve old checkpoint semantics and choose that path for new admitted A27 learning. Do not silently reinterpret IndependentBits snapshots.
- A27 orchestration must schedule compositional curricula in addition to the historical dense mathematical curriculum. The latter remains unchanged for existing cumulative job identities; changing them would invalidate restart/cardinality invariants. Use the actual Compose-enabled Tutor entry and the separately versioned compositional curriculum, not a pure byte-stream trainer as evidence of Compose learning.
- The remaining PRs are inventoried below for endpoint-by-endpoint audit. Existing safeguards stay enabled; experimental arms, negative findings, external Qwen adapters and unrelated compression campaigns are not blindly promoted into A27. Each eligible item needs an actual destination, comparable evidence, and a rollback. A27 is not ready until remaining relevant gates are closed.

## Attributed PRs by family

### Tutor, learning and operational safeguards

- [#1343](https://github.com/Memorithm/SML-GENIUS/pull/1343) — CSL-1 : correctifs de revue (coût LUT exact, familles trop larges refusées) + note ARITY-01
- [#1340](https://github.com/Memorithm/SML-GENIUS/pull/1340) — CSL-1 : apprentissage compositionnel du moteur ANF, raccordé à Tutor
- [#1221](https://github.com/Memorithm/SML-GENIUS/pull/1221) — docs(tutor): handoff with the 72 h physical endurance
- [#1213](https://github.com/Memorithm/SML-GENIUS/pull/1213) — ci: free hosted runner disk before the workspace test build
- [#1113](https://github.com/Memorithm/SML-GENIUS/pull/1113) — Fix #789, harden tutor archives, dedupe SHA-256, 6x faster sml-core tests
- [#1103](https://github.com/Memorithm/SML-GENIUS/pull/1103) — docs(tutor): handoff with the 48 h physical endurance
- [#1079](https://github.com/Memorithm/SML-GENIUS/pull/1079) — docs(tutor): handoff with the 6 h physical endurance (RSS plateau after #1071)
- [#1071](https://github.com/Memorithm/SML-GENIUS/pull/1071) — sml-tutor supervisor: compact succeeded jobs beyond keep_succeeded (bounded RSS)
- [#1069](https://github.com/Memorithm/SML-GENIUS/pull/1069) — docs(tutor): handoff update with phase E, endurance, systemd and archive results
- [#1068](https://github.com/Memorithm/SML-GENIUS/pull/1068) — sml-tutord: archive_cycles=1 packs successful cycles into verified archives
- [#1067](https://github.com/Memorithm/SML-GENIUS/pull/1067) — sml-tutord: cycle_gap_ms pacing for continuous runs
- [#1065](https://github.com/Memorithm/SML-GENIUS/pull/1065) — docs(tutor): production handoff to ChatGPT and full sml-tutor API inventory
- [#1064](https://github.com/Memorithm/SML-GENIUS/pull/1064) — store: group commit of objects (one directory fsync per commit, parallel file syncs)
- [#1063](https://github.com/Memorithm/SML-GENIUS/pull/1063) — sml-tutord: cap inputs at MAX_INPUTS, consecutive-quarantine circuit breaker
- [#1061](https://github.com/Memorithm/SML-GENIUS/pull/1061) — SML-TUTOR P1: sml-tutord permanent supervisor (state machine, chained log, persistent queue, retries/quarantine, resource gate, health, rollback)
- [#1056](https://github.com/Memorithm/SML-GENIUS/pull/1056) — SML-TUTOR P1: continual-learning engine foundation (registry, DAG, parallel scheduler, 100% examiner, transactional store, resume)
- [#1066](https://github.com/Memorithm/SML-GENIUS/pull/1066) — sml-tutord: l1-retention job kind and per-cycle host lock

### Episodic reader

- [#1334](https://github.com/Memorithm/SML-GENIUS/pull/1334) — Episodic reader: reason over dated statements across sessions

### Corpora and rights

- [#1344](https://github.com/Memorithm/SML-GENIUS/pull/1344) — SMM-1: metacognition and reflection corpus builder (native manifest, disjoint from SMD-1)
- [#1342](https://github.com/Memorithm/SML-GENIUS/pull/1342) — SMD-1 v1.2/v1.3: rights audit, SEEN inventory, scale-campaign preregistration
- [#1338](https://github.com/Memorithm/SML-GENIUS/pull/1338) — SMD-1 builder: one rights label per merged document, full section attribution, shared code namespace
- [#1336](https://github.com/Memorithm/SML-GENIUS/pull/1336) — SMD-1: multidisciplinary FR+EN+code corpus in the native manifest format
- [#655](https://github.com/Memorithm/SML-GENIUS/pull/655) — docs(sml-d): pre-admission protocol for Hugging Face cybersecurity datasets

### Causal and external-model research

- [#1234](https://github.com/Memorithm/SML-GENIUS/pull/1234) — SML-BCD: wire BCD-2/10/14 panels, split crate sml-bcd, reusable panel workflow, async_sparse shadow
- [#1229](https://github.com/Memorithm/SML-GENIUS/pull/1229) — QWL-07B: SML Boolean mechanisms next to Qwen4 hidden states (software phase)
- [#1228](https://github.com/Memorithm/SML-GENIUS/pull/1228) — QWL-07A: Memorithm associative memory adapters for Qwen4 (software phase)

### Training/runtime contracts and controlled research

- [#1241](https://github.com/Memorithm/SML-GENIUS/pull/1241) — BASE-1 results; reframe paper A as a negative-results report
- [#1195](https://github.com/Memorithm/SML-GENIUS/pull/1195) — V888 delayed-XOR protocol v4: echo-state dynamics (declared before any run)
- [#1185](https://github.com/Memorithm/SML-GENIUS/pull/1185) — V888 delayed-XOR protocol v3 (declared before any run)
- [#1179](https://github.com/Memorithm/SML-GENIUS/pull/1179) — V888 delayed-XOR protocol v2 (declared before any run)
- [#1142](https://github.com/Memorithm/SML-GENIUS/pull/1142) — feat(v888): bind V888-BOOL-4.0 to SciRust #1520 and add the delayed-XOR campaign harness
- [#1131](https://github.com/Memorithm/SML-GENIUS/pull/1131) — Wire #593 BPTT policy, RTRL-3 generation resume, and entry points for unconsumed research modules
- [#1124](https://github.com/Memorithm/SML-GENIUS/pull/1124) — docs(BASE-1): amendement 1, détails d'exécution avant tout run
- [#1123](https://github.com/Memorithm/SML-GENIUS/pull/1123) — docs(BASE-1): gel du protocole des témoins externes de l'article A
- [#1122](https://github.com/Memorithm/SML-GENIUS/pull/1122) — docs(SCALE-1): gel des seuils et table complète des verdicts
- [#1121](https://github.com/Memorithm/SML-GENIUS/pull/1121) — docs: plan de publication PUB-1, préenregistrement SCALE-1 et brouillon d'article A
- [#1120](https://github.com/Memorithm/SML-GENIUS/pull/1120) — Native run tools: RTLR-V2 generation resume (#608 gate 4) and UORO audit args (#603)
- [#1119](https://github.com/Memorithm/SML-GENIUS/pull/1119) — RTRL-3b: audit UORO eligibility against exact dense RTRL (#603 hypotheses 1, 3)
- [#1118](https://github.com/Memorithm/SML-GENIUS/pull/1118) — HYB-2: exact block-boundary frozen-weight recurrence gradient (#595 DoD 1-3)
- [#1117](https://github.com/Memorithm/SML-GENIUS/pull/1117) — RTLR-V2: immutable checkpoint generations and cross-process bitwise resume (#608 gates 1-3)
- [#1116](https://github.com/Memorithm/SML-GENIUS/pull/1116) — BPTT: restore historical lr*g/denom order for unclipped steps (#593 follow-up)
- [#1115](https://github.com/Memorithm/SML-GENIUS/pull/1115) — BPTT: explicit loss reduction and per-group clip policy (#593)
- [#1114](https://github.com/Memorithm/SML-GENIUS/pull/1114) — RTRL-3: fail-closed full MOR checkpoint and bit-exact reopen (#602)
- [#627](https://github.com/Memorithm/SML-GENIUS/pull/627) — bench: RTLR-V7 composed, noisy and context-switched delays vs the calibrated Boolean control
- [#626](https://github.com/Memorithm/SML-GENIUS/pull/626) — feat(core): optional MSB-first byte factorization in the paged MOR/ANF model (−1.37 bit/byte DEV)
- [#624](https://github.com/Memorithm/SML-GENIUS/pull/624) — fix(core): optional MSB-first byte factorization for the sparse gradient atlas (−1.57 bit/byte DEV)
- [#623](https://github.com/Memorithm/SML-GENIUS/pull/623) — feat(core): TRAIN-calibrated joint delay readout as the Boolean control for recurrence studies
- [#625](https://github.com/Memorithm/SML-GENIUS/pull/625) — fix(core): precise pack_bits sub-word error and overflow-safe ParameterBudget totals
- [#622](https://github.com/Memorithm/SML-GENIUS/pull/622) — fix(core): lag discovery tests independence (phi), keeps inverted lags, block partitions

### Native decision / retrieval research

- [#948](https://github.com/Memorithm/SML-GENIUS/pull/948) — DEC-13: 50-wording reserved set and negation scope for the question router
- [#825](https://github.com/Memorithm/SML-GENIUS/pull/825) — feat(dec8): fresh reserved wording set and DEC-8 preregistration
- [#824](https://github.com/Memorithm/SML-GENIUS/pull/824) — docs(dec6): record DEC-6 lexicon word-code results (DEC6_SEEN_ONLY)
- [#823](https://github.com/Memorithm/SML-GENIUS/pull/823) — feat(dec): DEC-1 typed-decision bench results and DEC-2 Boolean decision heads
- [#822](https://github.com/Memorithm/SML-GENIUS/pull/822) — feat(g1): pre-register search-key encoder v2 (windowed SimHash) + record v1 real-text run
- [#821](https://github.com/Memorithm/SML-GENIUS/pull/821) — docs(g1): pin real-text corpus g1-pes2o7-v1 manifest (NOT_MEASURED)

### Compression, hybrid and Boolean-bank experiments

- [#947](https://github.com/Memorithm/SML-GENIUS/pull/947) — HYB H-3c: H-2c copy expert in the native engine, preregistered on EVAL6
- [#828](https://github.com/Memorithm/SML-GENIUS/pull/828) — HYB H-2c: copy expert judged once on EVAL4 — GO (results)
- [#826](https://github.com/Memorithm/SML-GENIUS/pull/826) — HYB H-2c: preregister the copy expert on EVAL4 (not run)
- [#731](https://github.com/Memorithm/SML-GENIUS/pull/731) — HYB H-2c: third CAL run results (COPY_FEASIBLE)
- [#730](https://github.com/Memorithm/SML-GENIUS/pull/730) — HYB H-2c v3: copy mixer that cannot recalibrate the head, judged beyond the donor
- [#729](https://github.com/Memorithm/SML-GENIUS/pull/729) — HYB H-2c: second CAL run results (COPY_NOT_FEASIBLE)
- [#728](https://github.com/Memorithm/SML-GENIUS/pull/728) — HYB H-2c: first CAL results and the owner-requested controls for the second run
- [#726](https://github.com/Memorithm/SML-GENIUS/pull/726) — HYB H-2t results and H-2c copy-expert diagnostic on CAL (no held-out sample read)
- [#724](https://github.com/Memorithm/SML-GENIUS/pull/724) — HYB H-2t: template feasibility diagnostic on CAL (no held-out sample read)
- [#721](https://github.com/Memorithm/SML-GENIUS/pull/721) — HYB H-2 and H-3 results, and the H-0 to H-3 summary
- [#718](https://github.com/Memorithm/SML-GENIUS/pull/718) — HYB H-3: native hybrid engine (frozen P1 + head + binary coder), EVAL5 judge and preregistration
- [#716](https://github.com/Memorithm/SML-GENIUS/pull/716) — HYB H-2: MOR routing over H-1d bank-head experts (preregistration, judge, EVAL4 trace)
- [#713](https://github.com/Memorithm/SML-GENIUS/pull/713) — docs: HYB H-1d-cost results (COST_PASS, ratio 1.17, H-1d now GO)
- [#710](https://github.com/Memorithm/SML-GENIUS/pull/710) — HYB H-1d-cost: fused bank-head kernel and preregistered cost re-measure
- [#707](https://github.com/Memorithm/SML-GENIUS/pull/707) — HYB H-1d: S5h EVAL3 results (GO_DIAGNOSTIC_COST, gain 0.15 BPC, cost 1.74x)
- [#702](https://github.com/Memorithm/SML-GENIUS/pull/702) — HYB H-1d: keep EVAL3 untraced until the CAL-SEL gate passes; check P1 weights identity
- [#701](https://github.com/Memorithm/SML-GENIUS/pull/701) — HYB H-1d: ternary head over every P1 bank, CAL-SEL gate, judged on peS2o EVAL3
- [#700](https://github.com/Memorithm/SML-GENIUS/pull/700) — HYB H-1c: S5h EVAL2 results (NO_GO, gain 0.016 BPC under the 0.02 gate)
- [#699](https://github.com/Memorithm/SML-GENIUS/pull/699) — HYB: fused ternary head inference path and same-host head bench
- [#695](https://github.com/Memorithm/SML-GENIUS/pull/695) — HYB H-1c: averaged ternary head, popcount kernel, EVAL2 traces and preregistration
- [#694](https://github.com/Memorithm/SML-GENIUS/pull/694) — HYB H-1b: S5h results (NO_GO)
- [#689](https://github.com/Memorithm/SML-GENIUS/pull/689) — HYB H-1b: calibrated ternary residual head on frozen-model CAL traces
- [#687](https://github.com/Memorithm/SML-GENIUS/pull/687) — HYB H-1: S5h results (NO_GO)
- [#686](https://github.com/Memorithm/SML-GENIUS/pull/686) — GB-11 P1: S5h results against the 15M witness
- [#683](https://github.com/Memorithm/SML-GENIUS/pull/683) — HYB H-1: ternary residual head over GB-11 P1 S5h traces
- [#681](https://github.com/Memorithm/SML-GENIUS/pull/681) — GB-11 P1: Boolean-addressed count banks on S5h against the 15M witness
- [#680](https://github.com/Memorithm/SML-GENIUS/pull/680) — HYB H-1: preregister ternary residual head on S5h, coupled to GB-11 P1
- [#678](https://github.com/Memorithm/SML-GENIUS/pull/678) — research GB-11: learn routed shared-input sparse ANF banks (P0 failure, P0b hard-EM success)
- [#677](https://github.com/Memorithm/SML-GENIUS/pull/677) — HYB H-0: exact ternary bitplane kernel and hybrid engine preregistration
- [#674](https://github.com/Memorithm/SML-GENIUS/pull/674) — research GB-9: exact bit-sliced Pvp6Bank arm through SBG experts/atlas and full-cost benchmark
- [#560](https://github.com/Memorithm/SML-GENIUS/pull/560) — ENG-1d: bmx-v5, ten history projections beyond the last 8 bytes
- [#558](https://github.com/Memorithm/SML-GENIUS/pull/558) — ENG-1d docs: Pascal GF(2) context projection (negative result)
- [#557](https://github.com/Memorithm/SML-GENIUS/pull/557) — ENG-1d: bmx-v4, collision-checked slots and three mixer weight sets
- [#556](https://github.com/Memorithm/SML-GENIUS/pull/556) — ENG-1d: SML ANF byte model as a mixer side input (negative result + tooling)
- [#554](https://github.com/Memorithm/SML-GENIUS/pull/554) — ENG-1d: Boolean byte-mask contexts for the bit mixer (bmx-v3)
- [#552](https://github.com/Memorithm/SML-GENIUS/pull/552) — ENG-1d: adaptive Boolean context-mixing bit predictor (bmx-v2)
- [#550](https://github.com/Memorithm/SML-GENIUS/pull/550) — ENG-1d: exact Boolean arithmetic coder driven by the paged n-gram
- [#548](https://github.com/Memorithm/SML-GENIUS/pull/548) — ENG-1d: configurable escape policy for the paged n-gram + DEV-only grid
- [#532](https://github.com/Memorithm/SML-GENIUS/pull/532) — EL-NG1: frozen-corpus run

### Other identified contributions

- [#675](https://github.com/Memorithm/SML-GENIUS/pull/675) — docs(gb9): confirmation native Dell/Thor sur main fusionné 1a61a9a

FR : les travaux attribués ne doivent pas être confondus avec les résultats A27. Une recherche négative doit rester un contrôle, pas un chemin obligatoire. Chaque contribution pertinente doit être reliée, testée et vérifiée avant le lancement d'A27.

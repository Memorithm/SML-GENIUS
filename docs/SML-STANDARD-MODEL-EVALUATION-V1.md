# SML-GENIUS — standard model evaluation V1

Decision requested by the owner on 29 December 2026: replace the internally selected historical question panel as the performance objective with recognized public benchmarks. Historical material is retained only for traceability and excluded from learning; do not spend routine qualification resources replaying it. Synthetic tests validate mechanisms, not model quality.

## Benchmark matrix (frozen provenance, not a pooled accuracy)

| Benchmark | Official evaluation roster | Primary metric / protocol | Current measured scope |
|---|---:|---|---|
| GSM8K TEST | 1,319 | Numeric exact match, full denominator | Numerical reader 191/1,319 = 14.48%; 310 abstentions |
| SVAMP | 1,000 | Numeric exact match | Numerical reader 258/1,000 = 25.8%; 185 abstentions; historically exposed |
| MATH-500 | 500 | Mathematical answer equivalence on full roster | Reader: 3 exact scalar answers; 420 abstentions; conservative scalar checker only, not standard MATH-500 score |
| MMLU official HF TEST | 14,042 / 57 subjects | Standard multiple-choice accuracy; disclose 0-shot vs 5-shot and scoring method | Full model pending; native Q-only zero-shot A26 diagnostic is distinct |
| MMLU-Pro TEST | 12,032 / 14 domains | Multiple-choice accuracy, declared shots and decoding | Full model pending |
| GPQA Diamond | 198 | Expert multiple-choice accuracy; fixed option shuffle/seed | Source pinned; not run |
| ARC Challenge / Easy | 1,172 / 2,376 | Multiple-choice accuracy, declared continuation score protocol | Source pinned; not run |
| HellaSwag validation | 10,042 | Continuation log-likelihood acc, acc_norm | Source pinned; not run |
| IFEval | 541 | Official strict and loose instruction/prompt accuracy | Source pinned; not run |
| HumanEval | 164 | Functional pass@1, one generated completion per task | Source pinned; completion and qualified sandbox required |
| MBPP original TEST | 500 | Functional pass@1, original three-shot IDs 2/3/4 | Source pinned; completion and qualified sandbox required |

Total 43,886 task rows across 12 benchmark panels (ARC Challenge and Easy separately). These are not 43,886 independent families; MMLU-Pro derives partly from MMLU, and source overlaps must be handled. The table must never be reduced to a pooled average that obscures a failed capability or incompatible metric. Additional recognized axes: MGSM (per-language), BBH, TruthfulQA, LongMemEval-S/LoCoMo, exact next-byte bits-per-byte and inference latency/throughput/memory. Only publish scores after an actual exact run and specify the scored model identity.

## Source pins and boundaries

- GSM8K: OpenAI grade-school-math revision `3101c7d5072418e28b9008a6636bde82a006892c`; official TEST SHA-256 `3730d312f6e3440559ace48831e51066acaca737f6eabec99bccb9e4b3c39d14` (MIT).
- SVAMP: arkilpatel/SVAMP revision `78e727689e1c1bebfc4be39c446898e8e10b0518`, blob `aad093525105c6331581d7082250b9c22578271e` (MIT).
- MATH-500: openai/prm800k revision `7ecc794703b2877f63226f2477a49b34f9b25163`, author LFS content SHA-256 `35dc41080a3680858b27fa7e0533d2d547825316fc5dafe5d316f4ccc5a06132` (MIT).
- MMLU: `cais/mmlu` revision `c30699e8356da336a370243923dbaf21066bb9fe`, TEST parquet SHA-256 `74a41822ce7d3def56e1682f958469c04642a5336a5ce912fa375fdb90fb25d7`; MMLU-Pro: `TIGER-Lab/MMLU-Pro` revision `b189ec765aa7ed75c8acfea42df31fdae71f97be`, TEST parquet SHA-256 `0e24a191921c2f453518a537a8b2117bd137e7714d4ef1565e9ba06c1ecb9ad8` (dataset metadata MIT).
- GPQA: `idavidrein/gpqa` revision `56686c06f5e19865c153de0fdb11be3890014df7`, official Diamond member SHA-256 `41d1213cd7a4998605a26c2798500652572007161b3a92817ba46b35befcd305`, author shuffle seed 0, CC BY 4.0, never expose examples or use for training.
- ARC: `allenai/ai2_arc` revision `210d026faf9955653af8916fad021475a3f00453`, Challenge SHA `62f03257e737aed263f55c6abf87c7bb0028a44a6bdd2a26eb1279eb42c1d1e9`, Easy SHA `4160597d618ae851c7eb04e281574f3f654776216ac6b6641588d64527b47177` (CC BY-SA 4.0).
- HellaSwag: `Rowan/hellaswag` revision `218ec52e09a7e7462a5400043bb9a69a41d06b76`, validation SHA `899813071e1e95efafec90f856e1987d2150fa4d020fc005df6962c259f660cd`. MIT declared in the dataset card; evaluation only, no redistribution of raw data.
- IFEval: google-research/google-research revision `b58316bfe718ba898b4a6f332624186b17140061`, input_data.jsonl SHA `67ffeee0fcb87c317c5b08a2de85557b4a7e96ada6178aa645b4954fe4b53d49` (Apache 2.0).
- HumanEval: `openai/human-eval` revision `b9453e8f1865df0a0057a1383767caa400acfbcf`, compressed file SHA `b796127e635a67f93fb35c04f4cb03cf06f38c8072ee7cee8833d7bee06979ef` (MIT).
- MBPP: google-research/google-research revision `b58316bfe718ba898b4a6f332624186b17140061`, file SHA `ccf64ceae9c5403bf50a044cb6d505bfd2a2963ee58338ba268fd65beab92a9f`, original TEST task IDs 11–510, prompt-only examples IDs 2/3/4 (dataset CC BY 4.0).

Full test data, hidden labels, prompts/test suites, raw model output and private weights remain outside Git. Only source pins, aggregate receipts and original evaluator code may be shared. Full declared test denominators retain abstentions, invalid output and explicitly unsubmitted items; do not replace failed or restricted items. A score with a different prompt, decoder, shots, scoring method or safety scope is a distinct metric and cannot be advertised as the original official leaderboard score.

## Corrective loop and separation of organs

1. Measure the actual model, not a mock score, using the frozen candidate identity and protocol. A numerical-reader-only score is a component diagnostic, not general model quality.
2. Diagnose aggregate failure families. Use separate licensed TRAIN/DEV sources with exact/family/near-overlap exclusion; never tune to official test answers, choose a threshold from TEST, generate teacher labels from official solutions, or use evaluation documents as hidden retrieval evidence. A bounded rare-shingle filter is not a universal proof of no contamination; report unknown historical exposure.
3. Correct perception, goal closure, semantic relations, learner, program synthesis, arithmetic, proof, and generation as separate interventions. Use independent source-grounded Witness evidence, not just numerical agreement. Preserve the existing meaningful competencies and compare actual paired gains and losses at matched budgets on independent diagnostics.
4. Re-evaluate the standard suite only at a prespecified release/candidate boundary; no feedback loop on repeated public TEST scores. Record model/weights, source, prompt and evaluator revisions, accuracy, refusal, invalid output, resource usage and scope. No promotion on a synthetic success, a throughput count or compilation alone.

## Native interface blockers

The checked A26 EPA route (`sml-tutor-a5 --a26-read IMAGE PIN EPISODIC PIN JOURNAL`) is a grounded evidence reader, not yet proof of a free-running general-purpose language model. Its native fallback explicitly refuses when no evidence context exists. The `Generator` is a grounded span decoder; the ordinary journal input rejects multiline text. Thus the closed-book benchmark first measures the actual route without external documents, privately with the exact A26/episodic image on Thor using [RemoteOps #2819](https://github.com/Memorithm/RemoteOps/pull/2819). No synthetic score or prompting trick substitutes for that measurement. The test-specific zero-shot answer-letter adapter is explicitly distinct from the MMLU 5-shot/logit protocol.

A true completion interface must accept the original UTF-8 prompt including newline/indentation; return an unconstrained but bounded native model continuation, token/byte accounting, termination and refusal state; use only the immutable admitted model knowledge and no test-specific external retrieval. For HellaSwag, use actual continuation probability rather than pretend the grounded answer route provides log likelihood. Existing R3 lexical Q4 organ sees only the preceding two bytes and is not the full model. Measure it separately if useful; do not relabel it as A26. HumanEval/MBPP require an independently qualified isolated code execution environment with no secrets, network, host filesystem or privileged resources, strict time/memory/output limits. A normal process, or failed namespace setup, is not a security sandbox. No generated code is executed until that gate passes.

**FR :** les bancs officiels sont maintenant l'unité de mesure principale. Le lecteur numérique a des résultats réels, faibles mais utiles. Le modèle complet, son moteur de génération et le correcteur de code doivent être effectivement éprouvés avant toute comparaison aux autres modèles.

## First corrective fragment: explicitly closed expressions (R215)

The new `characterization::symbolic_expression::read` entry point emits a source-bound exact rational postfix program. It is not the general word-problem reader and never admits an answer to production. The probe consumes source-only JSONL (`index`, `question`, `passage`). A Pratt parser and a recursive-descent grammar must agree on every operation, occurrence span, dependency and exact value. Arithmetic is independently replayed using rational arithmetic; unknown premises, unsupported operators, ambiguous mixed division/fraction notation or a budget violation refuse. The shared lexical representation is not an independent semantic interpretation; it has its own explicit ambiguity guard.

On 19,080 separately sourced TRAIN-derived diagnostic records (exact/family/near filter, no official TEST labels, no held replay), the previous explicit-expression fragment emitted 88 certificates, 75 agreeing with annotations. The ambiguous-notation guard emits 87: all 75 previously agreeing certificates remain byte-identical; 12 source-arithmetic/teacher disagreements stay quarantined; one ambiguous prior certificate is now refused. On the previously identified source-only 92-certificate cohort the earlier numerical reader refused all 92. These are narrow corrective diagnostics, not a measured model gain, and do not establish that the teacher annotations are semantically correct. No lesson or weight was admitted. Independent exact audit receipt SHA-256 `2249d4d8e582672cc0f6dde0c2cb2ae64f2fd0b76f7a5c263e54c8cc5e0f6486` (private; includes only internal IDs and no official-test data). The scoped Rust tests cover positive arithmetic, negative syntax and the mixed-notation ambiguity. Keep the candidate opt-in; production behavior is unchanged.

## Exact multiline Q-only evaluation transport (R218)

The original native journal rejects control characters in a question. 114 of the 541 unmodified official IFEval prompts contain line breaks; the single-line route can represent only 427/541. Do not remove those line breaks or silently replace them with spaces, because formatting may be the instruction under examination.

The explicit `sml-tutor-a5 --a26-read IMAGE PIN EPISODIC PIN SOURCE_JSONL --eval-jsonl SOURCE_SHA256` route accepts a bounded, pinned document containing only JSON objects of the form `{"prompt":"..."}`. It validates the entire panel before access to the model, preserves the UTF-8 prompt bytes including LF/CR/TAB, rejects other control characters, empty/oversize requests, unknown fields (including reference answers), truncated files and wrong SHA-256. No memory rows or evaluation-provided external evidence are accepted. Each request starts a new checked conversation and empty evidence archive, invokes the same actual checked episodic and native EPA fallback, resets transient notes, and emits a JSON response record with the exact source digest, ordinal, backend, refusal and latency plus separate observed reasoning trace. JSON encoding preserves multiline output without injecting a newline-delimited fake record. The original TSV route is unchanged. The separate `--supervised-read - - EPISODIC PIN epa SOURCE_JSONL --eval-jsonl PIN` form is explicitly a no-native-model probe, never a full-model score.

The pinned source-only IFEval transport of all 541 prompts (`23d1bd1bad0184a7a2f713b6b43b3d6c1447fc24845548b1ce3a367943f9f6e0`) passed prevalidation by the actual native CLI before the intentionally missing model artifact was rejected, with zero answer outputs. The wrong input pin was independently rejected before model access. The 17 `episodic_cli` integration tests pass, including source digest for multiline requests, single-line checked-probe response parity and wrong-pin/label/control/truncated-file rejection. This is eligibility and transport evidence only; full A26 parity and official IFEval output quality are not yet measured. The official grader at Google Research revision `b58316bfe718ba898b4a6f332624186b17140061` requires separately available reference dependencies and score protocol. Do not substitute a homegrown instruction score or mark refusals as successful solely due to formatting. No raw benchmark prompts, responses, private model or examiner labels in Git.

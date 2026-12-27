# SML reason trace R1 — observed reasoning, not a generated narrative

The checked episodic and native A26/A27 readers should explain what they actually did, including unsuccessful attempts, not generate a plausible post-hoc chain. This research-only, opt-in route preserves the ordinary answer and existing journal grammar. At present it emits bounded events for the shared plan, each operation actually dispatched, candidate observations/values and cited IDs, settlement and evidence budget, specialized routes, grounding and candidate verification, NLI compared premise, final epistemic refusal/unknown/answer and the native fallback (selected context, actual A10 reader invocations, POSIT NLI, chronology or facet branches, veto and actual final output). The events distinguish selected context from cited evidence. A traced route is not an independent proof of semantic correctness. Guard outcomes distinguish `candidate_not_refused` from `no_candidate_not_refused`; neither claims a proof. `answer:returned` records delivery, not correctness. Evidence IDs are conversation-local and must be resolved with the original journal/session mapping for a future replay bridge.

## Use (private local diagnostics)

```text
sml-tutor-a5 --a26-read IMAGE PIN EPISODIC PIN JOURNAL --reasoning-trace
sml-tutor-a5 --a26-read IMAGE PIN EPISODIC PIN JOURNAL --memory FILE --reasoning-trace
sml-tutor-a5 --a27-read IMAGE PIN EPISODIC PIN JOURNAL --reasoning-trace
sml-tutor-a5 --supervised-read - - EPISODIC PIN ccos JOURNAL --reasoning-trace
```

The existing normal TSV is written to stdout with no additional columns. The optional JSON observations are emitted on stderr, one `reasoning_trace_v1` record per actual Q/R/N. Each record includes a question ordinal and digest, not a separate raw question copy. The trace is bounded to 96 steps, 32 evidence IDs per step and 256 UTF-8 bytes for an observed candidate value; counts and truncation markers distinguish an incomplete trace. Values may contain excerpts of the already processed private passage, so keep diagnostic stderr private. It must not be sent to a network service or public CI artifact. The trace cannot create a new evidence object, answer or route, and is not used as input to model decisions. No special experimental reader combination except `--memory FILE` is admitted by the new A26/A27 diagnostic suffix.

## Observed reference replay

The actual supervised reader (zero-vote engine, not trained A26 or A27) was run with trace off, trace on, and trace on again over 728 real institutional source documents derived from MESRE SISE, Open Licence 2.0, with 7,280 prepared DEV questions. All ordinary output fields except timing matched exactly; every trace matched on repeat, with zero omitted steps. The reader returned 1,652 answers and 5,628 unknowns; those are delivery counts, not correctness scores. 9,500 operations were attempted. The two grounding outcomes distinguish the 1,652 candidates not refused from 5,628 cases with no candidate not refused; no arithmetic or semantic correctness gain is claimed. No held-out official test, external service, trained weights or private trace was published. The dataset uses templated questions over actual institutional values; this is a trace invariance and determinism test rather than a language-generalization benchmark.

## Acceptance

- Exact paired output columns outside timing with trace disabled and enabled, including correction, missing evidence and NLI; deterministic replay and exactly one trace per question. Negative pin tests and bounded trace protections.
- Compare returned native output before and after the trace in actual A26 with pinned private images and representative real questions before claiming end-to-end qualification. A no-model synthetic engine probe validates CLI wiring but does not establish model-quality or physical GPU evidence.
- Future work: trace precise numeric operands and per-operation proof records from Numeric IR; independent Witness outcome, thresholds and discarded alternatives where actually observed, Compose learning steps and memory update provenance; integrate into the TUI and Tutor's error curriculum. Do not invent internal states for opaque learned components. Trace-enabled and ordinary latency measured separately; no default activation or weight promotion.

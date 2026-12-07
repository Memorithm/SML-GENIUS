# QWL-07A — Memorithm associative memory for Qwen4 (software phase)

Status: **software-only qualification on synthetic corpora**. No Qwen4 model,
tokenizer, activation or Thor/Dell hardware was used. Nothing here is a
physical or cognitive result.

Base: `main` at `217fc86a391b8c6ff2e792671d6df2632d7e6eae`. Crate:
`crates/sml-qwl07` (module `assoc`), binary `sml-qwl07a-bench`.

## 1. What is reused (A1 audit summary)

| Need | Reused native component | Maturity found on `main` |
|---|---|---|
| Exact memory | `sml_core::memory::BoundedAssociativeMemory` | deterministic, explicit collisions; no standalone benchmark verdict before this PR |
| Rewritable memory | `sml_core::delta_kv::DeltaKvMemory` (Q12 normalized delta rule) | reference semantics; DKV-4 "scientific/model promotion remains BLOCKED" (`SML-DKV-4-FINAL-REPORT.md`); DKV-2c not promoted |
| Semantic index | `sml_core::semantic::{SemanticState, SemanticBitField, masked_score}` | SBG track research-only; CONTEXT-3 retrieval fixture-only (`SML-CONTEXT-3-RETRIEVAL.md`) |
| Structured projection | `sml_core::boolean_fourier::fwht_in_place` | F1 oracle gate |
| Source integrity | `sml_core::elastic_ngram_paged_sha::sha256` | in-house SHA-256 |

Not reused, on purpose: `sml_store::context_retrieve` (CONTEXT-3) is
file-backed; QWL-07A starts **without persistence of user data**. It remains
the designated persistent C3/C4 path for a later phase. DKV-2c dynamic
re-keying and DKV-4 controllers are not used (not promoted on `main`).

## 2. Components (all in memory, bounded, reversible)

| Sub-phase | Type | What the adapter adds to the native component |
|---|---|---|
| A2 | `ExactAssociativeMemory` | `(context, key bytes)` addressing; 32-bit witness (alias → `Alias`, never a hit); tombstone retraction (native memory has no delete); exact byte codec |
| A3 | `DeltaAssociativeMemory` | deterministic ±1 Q12 key per `(context,key)`; codec bits as ±1 target; sign decoding + witness + payload check (fail-closed) |
| A4 | `SbgProjector` / `SbgIndex` | dense → V/M/A/R: V = sign, M = outside ambiguity band, A = ¬M, R = V∧M on route prefix; bucket shortlist with bounded ambiguous-bit expansion; ranking by native `masked_score` on `M_q ∧ M_e`; abstention; exhaustive control; Gaussian / Hadamard / fitted projections |
| A5 | `HierarchicalMemory` | C0 `key=value` ingestion with byte spans; C1 bounded recent ring; C2 = A2 storing record ids; C3 = A4; C4 append-only versioned records; every restitution re-hashed (SHA-256) and returned with `Provenance` (record, source, span, version, logical time, level) |
| A6 | `assoc::bench` + `sml-qwl07a-bench` | disjoint dev/qual seed domains, frozen arms, 8 query categories, cost metrics |

Interfaces kept distinct (never merged in this crate): external memory read
(this PR); prompt injection (`hierarchy::prompt_block`, measured only as
bytes); logit correction, activation edit, parameter learning (none here).

## 3. A6 protocol

* Corpora: synthetic `k:<10 chars> → 12-char` values; context twins (1/8),
  rewrites (1/4), retractions (1/16), a final fresh block (1/8), one-byte
  distractors, absent keys. Sizes 64/256/1024 base facts.
* Split domains differ (`Split::domain`); corpus SHA-256 printed per run.
* Frozen arms: exact (reject / replace, capacity = 2 × ops), Delta-KV
  (d = 256, 1024; full rate; margin 0), hierarchy C1+C2+C4, conventional
  bounded map, exhaustive log scan. No parameter is tuned on any split.
* **Protocol history.** v1 (no payload check) was run once on qual seeds
  1, 2, 3: Delta-KV returned *wrong values* (witness intact, payload bits
  corrupted; up to 118 wrong values out of 448 queries for d = 1024, n = 256).
  v2 adds a 16-bit payload check to the codec — a generic integrity rule,
  not a tuned threshold — and uses **fresh qual seeds 101, 102, 103**. Qual
  seeds 1–3 are consumed and are not reported as independent.

Reproduce:

```bash
cargo run --release -p sml-qwl07 --bin sml-qwl07a-bench -- --split dev
cargo run --release -p sml-qwl07 --bin sml-qwl07a-bench -- --split qual
```

## 4. Results — qualification split v2 (seeds 101–103, software)

Correct / total per category, summed over 3 seeds.

**n = 64 base facts (112 queries/seed)**

| Arm | fresh | context | rewritten | untouched | far | distractor | absent | retracted |
|---|---|---|---|---|---|---|---|---|
| exhaustive scan (control) | 24/24 | 24/24 | 48/48 | 108/108 | 24/24 | 48/48 | 48/48 | 12/12 |
| conventional map | 24/24 | 24/24 | 48/48 | 108/108 | 24/24 | 48/48 | 48/48 | 12/12 |
| SML hierarchy C1+C2+C4 | 24/24 | 24/24 | 48/48 | 108/108 | 24/24 | 48/48 | 48/48 | 12/12 |
| SML exact, reject | 17/24 | 15/24 | 44/48 | 87/108 | 24/24 | 48/48 | 48/48 | 12/12 |
| SML exact, replace | 24/24 | 19/24 | 43/48 | 87/108 | 13/24 | 48/48 | 48/48 | 12/12 |
| SML Delta-KV d=1024 | 24/24 | 24/24 | 48/48 | 108/108 | 23/24 | 48/48 | 48/48 | 12/12 |
| SML Delta-KV d=256 | 24/24 | 10/24 | 39/48 | 7/108 | 0/24 | 48/48 | 48/48 | 12/12 |

**n = 1024 base facts (1 792 queries/seed)**

| Arm | fresh | context | rewritten | untouched | far | distractor | absent | retracted |
|---|---|---|---|---|---|---|---|---|
| exhaustive / conventional / hierarchy | all | all | all | all | all | all | all | all |
| SML exact, reject | 271/384 | 266/384 | 705/768 | 1375/1728 | 381/384 | 768/768 | 768/768 | 192/192 |
| SML exact, replace | 377/384 | 335/384 | 695/768 | 1325/1728 | 262/384 | 768/768 | 768/768 | 192/192 |
| SML Delta-KV d=1024 | 253/384 | 0/384 | 0/768 | 0/1728 | 0/384 | 768/768 | 768/768 | 192/192 |
| SML Delta-KV d=256 | 63/384 | 0/384 | 0/768 | 0/1728 | 0/384 | 768/768 | 768/768 | 192/192 |

Across all v2 runs (dev and qual, every arm, every size): **0 wrong values,
0 stale values, 0 false memories.** Dev results (seeds 1–3) agree to within
3 points with qual and are not reported as independent.

Costs (qual, n = 1024, median of 3 seeds, release build, 4-core cloud VM,
single thread; wall-times are indicative only):

| Arm | storage bits | traffic | write ns/op | read p50 / p99 ns | rejections / evictions (3 seeds) |
|---|---:|---|---:|---:|---|
| exhaustive scan | 352 256 | 1 680 000 events scanned | 35 | 1 495 / 3 854 | 0 / 0 |
| conventional map | 272 384 (payload only) | 1 792 lookups | 301 | 119 / 214 | 0 / 0 |
| SML exact | 1 027 393 | 5 410 slot ops | 709 | 428 / 485 | 743 rejected or 875 evicted |
| SML hierarchy | 2 047 297 | 494 079 (C4 fallback dominates) | 1 905 | 962 / 2 991 | 728 C2 rejections, all recovered by C4 |
| SML Delta-KV d=256 | 786 624 | 2.45e8 MACs + updates | 525 264 | 37 765 / 58 711 | n/a |
| SML Delta-KV d=1024 | 3 145 920 | 9.81e8 MACs + updates | 2 107 735 | 190 747 / 340 877 | n/a |

Prompt bytes: memory restitution ≈ 26–81 kB per 1 792 queries versus a
full-context baseline of 56.7 MB (whole live corpus per query). Tokens are
**not measured** (no Qwen4 tokenizer in the loop).

## 5. Reading

* **Exact restitution with provenance is solved by the hierarchy**, but its
  perfect score at n = 1024 comes from the bounded C4 scan after C2
  collisions (≈ 12 % of keys at load 0.5). C2 alone is a direct-address table:
  collisions are explicit misses, never wrong values.
* **Delta-KV is a recency memory, not a capacity memory.** With ±1 random keys
  its capacity is ≈ 0.06–0.1 × d associations of 136 bits before recall
  collapses; after collapse only the latest writes survive. It rewrites
  correctly (n = 64, d = 1024: rewritten 48/48, stale 0) and never returned a
  wrong value under protocol v2, but at > 100× the cost of the exact memory.
  It is not a substitute for the Qwen4 KV cache.
* The conventional map matches the hierarchy on these corpora at a lower
  cost. **No SML advantage over a conventional external memory is shown** for
  exact key–value recall. The SML contribution demonstrated here is bounded,
  counted, fail-closed behaviour and SHA-256 traceability, not accuracy.
* SBG (A4) is unit-tested on surrogate Gaussian vectors only. Real Qwen4
  embeddings are needed before any statement on semantic recall.

## 6. Limits and next steps

1. No Qwen4 in the loop: the end-to-end comparison (Qwen4 alone, Qwen4 +
   prompt block, Qwen4 + conventional memory) requires Thor admission.
2. Synthetic keys are exact strings; paraphrased queries need C3 with real
   embeddings (`llama_get_embeddings` returns `result_norm`).
3. Delta-KV keys are random; SBG-derived correlated keys (DKV-2a projector)
   would increase interference and are left for a preregistered run.
4. Persistence (CONTEXT-3 file store) is intentionally out of scope.

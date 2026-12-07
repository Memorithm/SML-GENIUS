# QWL-07B — SML Boolean mechanisms next to Qwen4 hidden states (software phase)

Status: **SIMULATION on surrogate hidden states**. No Qwen4 activation,
weight, tokenizer or Thor/Dell hardware was used. Nothing here is a model,
physical or cognitive result. Crate `crates/sml-qwl07`, module `boolean`,
binary `sml-qwl07b-bench`. Builds on QWL-07A (`docs/QWL-07A-ASSOCIATIVE-MEMORY.md`).

## 1. B1 — interface map of `qwen4exp` (llama.cpp `59b716523f1ba73be12a9f0f51eb4c072b7fa523`)

Read-only reading of `src/models/qwen4exp.cpp` (1 514 lines) at the pinned
commit. Qwen4 is **not** a conventional Transformer:

| Element | Finding (file:line at the pinned commit) |
|---|---|
| Layer mix | gated-delta-net linear (recurrent) layers and full-attention layers: `is_recr = (i+1) % full_attn_interval != 0`, default interval 4 (`qwen4exp.cpp:153-157`); full layers are QSA top-k sparse when `dsv4_compress_ratios[il] > 0` (`:1029`) |
| Residual stream | hyper-connections: wide residual `res_hc` `[n_embd, hc, T]`, `hc > 1` (`:49`); block output enters via `build_hc_combine`: `res + out * 2*sigmoid(inject)` (`llama-qwen4exp.cpp:430-455`). There is no single `ffn_inp` residual tensor |
| Block output | callback `l_last` (`:562`) |
| MoE | router `ffn_gate_inp` (`:308`), softmax + top-k (`llama-graph.cpp:2456`, `:2522`), experts summed into `ffn_moe_out` (`:1251`), shared expert `ffn_shexp` with sigmoid gate (`:1262-1272`), `ffn_out` (`:1275`). Expert counts come from GGUF metadata (not verified here) |
| PLE | `per_layer_token_embd`, hashed n-gram rows computed host-side (`:1311`+), one PLE layer, `ple_embd` / `ple_gate` / `ple_conv_out` callbacks (`:1437-1511`) |
| Recurrent states | conv state `get_r_l(il)`, SSM state `get_s_l(il)` (`:1151-1152`), PLE conv history `get_p_l(il)` (`:1495`); hybrid memory `llama_memory_hybrid` |
| MTP | excluded from the trunk (`n_layer = n_layer_all - n_layer_nextn`), built only for `LLM_GRAPH_TYPE_DECODER_MTP` (`:337-341`, `:590`) |
| Logits | `result_norm` (final hc mixer, `:582`) → `result_output` (`:586`); `llama_get_embeddings` returns `result_norm` |

Instrumentation points:

* **read-only**: the eval callback (`cb_eval`, `examples/eval-callback`)
  sees every named node above (`l_last`, `ffn_moe_out`, `ffn_out`,
  `linear_attn_out`, `attn_output`, `result_norm`, …);
* **activation write**: `--control-vector` / `llama_set_adapter_cvec` are
  **silent no-ops for qwen4exp** — the graph never calls `build_cvec`
  (grep; `llama-adapter.cpp:24-31`, `llama-graph.cpp:1822`). An activation
  intervention `h' = h + alpha Delta(h)` therefore requires a patched graph
  (a `build_cvec`-like hook after `build_hc_combine`), i.e. a separate,
  non-production llama.cpp build;
* **logits**: `llama_sampler_init_logit_bias` (architecture-independent).

Consequence: interfaces are kept separate — (1) external memory / prompt
block (QWL-07A), (2) logit correction (sampler side), (3) activation
correction (needs a patched non-production build), (4) parameter learning
(out of scope).

## 2. Data

`boolean::surrogate`: deterministic 2 048-wide surrogate with low-rank class
structure (rank 64), Student-t noise (5 dof) and 6 outlier coordinates of
≈ 20× typical magnitude ("massive activations"). Distribution fixed by a world
seed; dev and qual draw different samples. `ActivationFile` (`QWL7ACT1`, raw
f32, finite-checked, row cap) is the format for future captures, to be
written and read **on Thor only**.

## 3. B2 — projections (d = 2 048; 3 worlds × 512 qual samples)

Fitting on 512 dev samples only. NN recall: query = sample + N(0, (3 rms)²),
retrieved among the 512 qual samples. Centroid: class centroids from dev
signatures.

| Encoding | Payload bits | Rel. L2 error | Cosine | NN recall@1 | Centroid accuracy | Encode ns |
|---|---:|---:|---:|---:|---:|---:|
| float control | 65 536 | 0 | 1 | 1536/1536 | 1536/1536 | — |
| sign | 2 080 | 0.748 | 0.663 | 1512 | 1536 | 5 251 |
| adaptive threshold (fitted) | 2 048 | 0.475 | 0.881 | 1513 | 1536 | 3 280 |
| learned PCA sign, r = 256 | 256 | 0.490 | 0.872 | 627 | 1327 | 404 161 |
| GF(2) mixed (native `Gf2LinearMap`, invertible) | 2 080 | 0.748 | 0.663 | **6** | 805 | 79 779 |
| SBG Hadamard V/M (native `SemanticState`) | 4 128 | 0.441 | 0.897 | 1532 | 1536 | 68 170 |
| ternary (dead zone 0.7) | 4 128 | 0.656 | 0.754 | 1536 | 1536 | 12 979 |
| sign + 16 outliers kept | 2 848 | 0.459 | 0.888 | 1512 | 1536 | 54 448 |

Reading: sign codes keep identity and class almost perfectly on this
surrogate but reconstruct poorly (cos 0.66) because of the outlier
coordinates; keeping 16 outliers, fitted thresholds or the SBG V/M field
recovers cos ≈ 0.88–0.90. **The invertible GF(2) mixing preserves all
information (exact inverse tested) yet destroys Hamming locality** (NN 6/1536):
GF(2) transforms are not a similarity-preserving projection. The low-rank PCA
code (8× smaller) loses fine identity. None of this shows cognitive utility.

## 4. B3 — residual modules `h' = h + alpha Delta(h)` (d = 256)

`ResidualAdapter`: α = 0 or disabled ⇒ bit-identical copy without evaluating
Δ; ‖αΔ‖ ≤ 0.25‖h‖ (clipped and flagged); atomic kill switch; non-finite Δ
discarded. Δ families with 16 unit directions: native ANF polynomials and
GF(2) map on 16 sign bits, random-sign control, linear low-rank control.

Over 3 worlds × 512 samples: α = 0 ⇒ 1536/1536 bit-identical for every family.
α ∈ {0.05, 0.1, 0.25, 1}: frozen-head decisions kept 1536/1536 for every
family; mean |Δlogit| grows linearly with α (ANF 0.045 → 0.909, GF(2) 0.036 →
0.714, random 0.077 → 1.549, linear 0.155 → 2.969); the linear control hit
the amplitude bound at α = 1 (733/1536 clipped). Cost ≈ 4.7–6.9 µs per
application (unoptimized reference, single thread).

## 5. B4 — selection of additional mechanisms

`MechanismSelector` drives the native `mor::MixtureOfRouters` with two
routers built from the SBG state (ambiguity confidence; per-route-bucket table
fitted on dev). Page 0 = abstain and is always proposed; the Qwen4 MoE router
is untouched. Unit-tested (unseen bucket ⇒ abstain; learned bucket ⇒ its
mechanism; fully ambiguous ⇒ abstain). **Not benchmarked** in this phase.

## 6. B5/B6 — corrections at identical budget (simulation, d = 256)

Frozen linear head (class centroids, dev) = "base model". Teacher shifts the
label `c → c+1` when a hidden rule holds; a correction learns a gate g(h) and
applies `logits + g (P logits − logits)` = `W(h + g M h)`. Budget
`(d+1) × 32 = 8 224` bits for every family; training on 4 096 dev samples,
metrics on 4 096 disjoint qual samples, 3 worlds (12 288 qual decisions).

| Rule | Base correct | Numeric ridge | ANF | Boolean table* | Ternary | Hybrid ternary+ANF | Random-ANF control |
|---|---:|---:|---:|---:|---:|---:|---:|
| none (control) | 12288 | 12288 | 12288 | 12288 | 12288 | 12288 | 12288 |
| linear | 6151 | **11220** (481 new err.) | 9782 (1031) | 9771 (1230) | 10814 (582) | 10838 (602) | 9950 (1127) |
| xor2 | 5476 | 9439 (1654) | **12288** (0) | 12202 (0) | 8988 (2020) | **12288** (0) | 9434 (1679) |
| and3 | 10747 | 11314 (284) | **12288** (0) | 12259 (0) | 11176 (170) | **12288** (0) | 11393 (220) |

\* the truth table uses 4 240 bits (doubling k exceeds the budget).
Non-finite outputs: 0 everywhere. Inference ≈ 2.3–7.1 µs; training 36 ms
(table) to 2 s (ternary).

Reading: at equal budget, ANF/Boolean corrections express and *find* the XOR
and AND rules exactly (exact bitset search over all pairs and a 16-coordinate
triple pool), while the numeric gate cannot express XOR (1 654 new errors).
The numeric gate wins on the linear rule. The hybrid keeps both
strengths on Boolean rules but not the full linear gain. Random ANF supports
perform like the linear gate: **the gain comes from the support search, not
from the ANF form alone** (consistent with BAF-XOR2 "search, not
expressivity"). With no rule, no family introduced any new error.

These rules are designed: they show which families can represent which
structures under a fixed budget, not that Qwen4 has such structures. The
surrogate head is perfect without a rule, so "conservation of correct
decisions" is only tested in the easy regime.

## 7. Rejected or not pursued

* Replacing Qwen4 MoE routers with MOR (forbidden by protocol; also H-2
  NO_GO on `main`).
* Control vectors as the activation hook: no-op for qwen4exp.
* GF(2) mixing as a similarity code (NN 6/1536).
* d = 2 048 correction training on CPU in CI (numeric ridge and ternary
  fitting are O(d² n); left to Thor/Dell runs).

## 8. Reproduce

```bash
cargo test -p sml-qwl07
cargo run --release -p sml-qwl07 --bin sml-qwl07b-bench -- --section all --worlds 1,2,3 --dim 256
```

## 9. Next (requires admission)

1. Capture real `result_norm` / `l_last` states for a public synthetic prompt
   set with the eval callback on Thor into `ActivationFile`, kept on Thor; rerun
   B2 on them.
2. Logit-side correction through a sampler hook (no graph change) compared
   with Qwen4 alone on QWL-05C tasks.
3. Activation-side correction only in a separate patched llama.cpp build,
   never in the resident service.

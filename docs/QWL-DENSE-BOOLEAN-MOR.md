# QWL-DBM-01 — learned dense Boolean memory with ANF/SBG/MOR

Starting point: SML-GENIUS main 6d945124e7d710de419755760babcc36489656aa.
RemoteOps physical run 48652910523: base recall 23/24, dense float
24/24, untrained sign 22/24; secondary controls 7/8, 6/8, 7/8.
The small corpus has a ceiling effect. This is not a general model gain.

## Reusable kernel

Implemented in sml-qwl07::boolean::dense_memory. Caller supplies complete
episodes of 2–64 finite 2048-dimensional vectors. At most 16 episodes per
split. Teacher uses the same RMS-normalized float similarity, temperature
8 and residual mix 1/16 as the layer-11 pilot. Causal visibility includes
the current token. The teacher is absent from infer().

1. Feature TRAIN: learn 2048 median thresholds and lower-decile absolute
   deviation bands. Native SBG V/M/A/R masks represent sign, meaning,
   ambiguity and four routing bits.
2. Learn a configurable 64–2048 nonlinear ANF feature bank (default 256)
   using eight candidate families with fan-in 3, 8, 16, 32 or 64.
   Reuse native WideAnfGate, with explicit monomial, mask and DAG budgets. Select by squared teacher
   similarity error on bounded causal TRAIN pairs; ambiguous inputs
   are masked. Native sml_core::anf_wide_sparse evaluates the fitted polynomials.
   Tune a global ANF mixture coefficient from 0, 1/8, 1/4, 1/2 by
   Brier loss of the complete causal teacher distribution on TRAIN.
   A zero coefficient is valid and means no ANF contribution.
3. Separate ROUTE-CAL episodes learn page wins via Brier loss. Reuse
   MechanismSelector, itself built on native MixtureOfRouters:
   ambiguity and learned SBG bucket evidence select off, raw-sign,
   masked SBG, or ANF+SBG. Reset routing history per query.
4. Hybrid retrieval: packed Boolean similarities select weights over
   original F32 values. Apply bounded convex residual mixing. No dense
   teacher, persistent writes, model tensor changes, or Qwen MoE changes.
   OFF bypasses encoding entirely and preserves original bits.
5. Frozen evaluation: report distribution Brier, output MSE and page
   counts for all five ablations. Refuse overlapping episode IDs.
   Caller must additionally establish independence; IDs alone are not
   corpus provenance. Software tests do not establish task accuracy.

The logical state contains a 2048-bit raw sign signature plus native
four-field 2048-bit SBG and four-field N-bit ANF states: 1,280 + N/2
logical bytes per key (1,408 at N=256; 2,304 at N=2048), before vector
allocation overhead. This is not a 256-byte complete key. F32 values still
require 8,192 bytes per token. Fitted thresholds, bands, ANF rules,
router and temporary allocations are additional. No measured memory
or latency reduction is claimed. This is exhaustive causal retrieval
over packed keys, not a bucket-shortlist index or GPU kernel.

## Qualification

Hosted CI exercises fitting and separate calibration/evaluation,
negative split checks, exact prefix agreement, finite normalization,
signed-zero neutrality and native selector/packed regression tests.
Synthetic losses are diagnostic and need not favor any one arm.
Capacity tests cover 64, 256, 1024 and 2048 features, with an explicit
64-input native gate check. Wide candidates can abstain if any support
coordinate is ambiguous; their selection and effective coverage must be measured.
Do not declare model admission from synthetic metrics.

Next integration boundary: capture layer-11 attn_mix.cur token rows
with proven neutral observation on the pinned Qwen4 graph, split by
independent sequence families, fit the frozen module on TRAIN and
ROUTE-CAL, compare DEV to the float teacher and strong matched controls,
then integrate the learned candidate in the private graph and test
new independent difficult recall and regression tasks. Persistent
weight modification and GPU qualification are separate gates.

## Revised programme: SML-TUTOR-driven self-improvement of Qwen4

Memory distillation is a bootstrap stage, not the research objective.
The objective is persistent acquisition of verified capabilities through
SML-TUTOR's existing OBSERVE / GAP / TEACH / LEARN / EXAMINE / VALIDATE /
CONSOLIDATE / REVISE loop. Use immutable base weights plus versioned
learned Boolean pages initially; MOR activates pages, and SBG indexes
context and uncertainty. Wider ANF structures and selective weight
updates may be candidates, not unconstrained writes to resident weights.

Reuse the actual sml-tutor engine, independent mastery examiner (100%
on declared finite exact domains), gap planner, content-addressed store,
retention checks and compare-and-swap publication. R7l's exhaustive
curriculum validation is a precedent, not a proof of Qwen4 competence.
Train observations may nominate a candidate but cannot certify it.
Continuous Brier/MSE scores are diagnostic, not exact-skill certificates.
A Qwen4 backend must provide a pinned runtime, canonical reloadable
candidate bytes, independently scored new tasks and prior-skill retention,
with separate DEV/TEST/TESTTEST and rollback. No automatic self-publication
or untrusted generated code execution. A successful bounded lesson must
improve a declared capability over the parent and preserve certified skills.
For open-ended language tasks use separate statistically defined qualification;
never call that exhaustive mastery. RemoteOps remains the physical control
plane. No tutor backend or continual learning on real Qwen4 is delivered by
this memory PR alone.

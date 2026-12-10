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
2. Learn 64 nonlinear ANF feature functions from four fixed families per
   predetermined triple of coordinates. Select by squared teacher
   similarity error on bounded causal TRAIN pairs; ambiguous inputs
   are masked. Native sml_core::anf evaluates the fitted polynomials.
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
four-field 2048-bit SBG and 64-bit ANF states: 1,312 logical bytes per
key before vector allocation overhead, not 256 bytes. F32 values still
require 8,192 bytes per token. Fitted thresholds, bands, ANF rules,
router and temporary allocations are additional. No measured memory
or latency reduction is claimed. This is exhaustive causal retrieval
over packed keys, not a bucket-shortlist index or GPU kernel.

## Qualification

Hosted CI exercises fitting and separate calibration/evaluation,
negative split checks, exact prefix agreement, finite normalization,
signed-zero neutrality and native selector/packed regression tests.
Synthetic losses are diagnostic and need not favor any one arm.
Do not declare model admission from synthetic metrics.

Next integration boundary: capture layer-11 attn_mix.cur token rows
with proven neutral observation on the pinned Qwen4 graph, split by
independent sequence families, fit the frozen module on TRAIN and
ROUTE-CAL, compare DEV to the float teacher and strong matched controls,
then integrate the learned candidate in the private graph and test
new independent difficult recall and regression tasks. Persistent
weight modification and GPU qualification are separate gates.

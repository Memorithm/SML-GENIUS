# QWL-07.3L — packed retrieval and controlled independent evaluation

## Motivation and scope

RemoteOps QWL-07.3J observed 26/32 bilingual signature retrieval
for Sign and AdaptiveThreshold, compared with 13/32 raw float cosine,
on 48 real Qwen4 final-mixer vectors (16 DEV, 32 test).
Evidence is preserved by RemoteOps PR 2274, merged commit
ee9a3239ac7d7b51b7914c140e1523b9bf40a2ef.
This is development-only evidence, not general qualification.
SignPlusOutliers has the same retrieval signature as Sign.
The prior native projection representation stores dense i8 signatures
and f32 reconstructions; logical payload ratios do not establish
actual packed storage or inference speed.

This lot supplies a reusable CPU-only packed retrieval component in
sml-qwl07. It does not change model weights, activations, runtime,
production configuration, or existing reconstruction code.

## Exact binary representation

2048 coordinates, 32 u64 words, 256 canonical little-endian bytes.
Bit i is set iff x[i] > 0 (Sign), or x[i]-median[i] > 0 (adaptive).
Equal values and either signed zero map to the negative polarity.
The scalar cosine of two dense +/-1 signatures is exactly
1 - 2*HammingDistance/2048, computed with XOR and count_ones.
The retrieval signature needs no reconstruction scale.
Adaptive median uses the same upper median as the existing
ProjectionFamily::AdaptiveThreshold, fitted exclusively on DEV.
For retrieval only, 2048 f32 thresholds require 8192 shared bytes.
This differs from the earlier reconstruction-capable format, which
also charges scales. No reconstruction equivalence claim is made.

The wire size is actual fixed-size serialized signature bytes, not
overall process RSS or a measured speedup. Test all Hamming distances,
canonical bit ordering, round-trip, and exact scalar agreement and
ranking against the existing native SML projection on synthetic rows.

## Preregistered evaluation method

Independent corpus selection and source pinning belong to the next
RemoteOps preparation step, before any real test activations are
observed. Target 16 disjoint DEV translation pairs and 64 test pairs,
with thematic hard negatives and a fixed interleaved FR/EN ordering.
The module accepts bounded even row counts, up to 128 pairs per
split; the future capture wrapper must enforce the exact preregistered
split, fixture digest, language alignment, uniqueness and token budget.
The module alone cannot attest corpus provenance or semantic labels.

The four arms use identical test candidate sets:
- raw float cosine;
- float cosine centered using coordinate means fitted only on DEV,
  with f64 accumulation and centered values;
- packed Sign (primary candidate);
- packed adaptive threshold (secondary candidate).

Every query ranks all opposite-language test candidates. A score
within 1e-12 of the maximum counts as tied, not an arbitrary winner.
A zero-norm centered vector gives zero similarity. Nonfinite input,
all-zero original rows and incorrect geometry are rejected.
Per direction, record correct/wrong/tie counts and paired gains,
losses, both-correct and both-not-correct against EACH float control.
Also report candidate mutual correct translation pairs; no row
identifiers, signatures or individual predictions are returned.
The directions of a pair are dependent, not independent samples.

Sign is the primary predeclared candidate. Replication requires
strictly more correct test queries in aggregate than both float
controls, with no negative net gain in either language direction
against either control. Adaptive is secondary and reported separately;
do not select a winning arm after inspecting the test as if it were
the preregistered primary. A positive result is bounded to the chosen
corpus; no statistical or general model superiority is implied.
A separate physical procedure must preserve the observation method,
verify canary neutrality, model identity, resource admission and
complete restoration. No raw activations leave the worker.

For 128 test rows, raw float storage is 1048576 bytes, packed Sign
32768 bytes, adaptive 40960 bytes including thresholds, and centered
float 1064960 bytes including the f64 mean. These are specified
payload/parameter bytes, not allocator or RSS measurements.
Do not infer model-weight compression, or substitute signatures for
internal activations. POSIT integration remains deferred.

## Admission

Hosted CPU tests at Rust 1.89.0 validate packed bits, all 2049
Hamming distances, native scalar/ranking agreement, wire round-trip,
geometry and nonfinite rejection, tie and paired-count accounting
and synthetic retrieval. Independent physical corpus and runtime
integration remain unqualified. No access to Thor or Dell is
needed for this lot.

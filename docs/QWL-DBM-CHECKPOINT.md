# QWL-DBM-03 — persistent learned Boolean memory

This implements a bounded, canonical experimental patch packet for the
learned memory introduced in #1232. It does not publish to SML-TUTOR
or mutate Qwen4 weights. Keep the current #2364 physical-fit source
pin until its offline comparison is completed.

## QWLDBP01 binary contract

Little endian, exact lengths, maximum 32 KiB. Fields in order:
- 8-byte magic, u32 width (2048), u32 ANF capacity (64..2048, multiple of 64)
- base model SHA-256 (32 bytes), runtime Git SHA-1 (20), learner Git
  SHA-1 (20), TRAIN SHA-256 (32), ROUTE-CAL SHA-256 (32)
- one byte selecting alpha from [0, 0.125, 0.25, 0.5]
- 2048 IEEE binary32 thresholds, 2048 IEEE binary64 nonnegative bands
- one byte per selected ANF family in feature order (0..7)
- u32 fitted-episode count, strictly increasing u64 episode identities
- u32 MOR bucket count, sorted u16 bucket IDs and four u32 vote counts
  per bucket (abstention, sign, SBG, ANF+SBG)

Reconstruct the native WideAnfGate from the fixed family catalogue,
and the native MechanismSelector from its calibration table. No
training, teacher, raw activations, transient hysteresis, or executable
code in the packet. The caller must independently verify model,
runtime, learner and corpus identities, and supply the expected packet
SHA-256. A digest is not a signature, a physical attestation or a
mastery certificate. This format is specifically versioned for the
current catalogue and selector; changes in semantics require explicit
compatibility qualification or a new format.

For N=2048 the maximum length from these fields is 27353 bytes:
16 header + 136 binding + 1 alpha + 24576 thresholds/bands + 2048
family IDs + 4+256 fitted IDs + 4+288 calibration. This bounds
persistent experimental parameters, not live inference memory.

Tests require deterministic byte round-trip, exact selected mechanisms,
weights and binary32 outputs across all five ablations, four capacities,
retention of split-overlap checks, and rejection of altered digest,
wrong binding, wrong capacity, truncation, trailing data, NaN,
unknown family and oversized calibration count. Same-runtime synthetic
reconstruction only; independent physical process/architecture replay
is a separate qualification.

Next: bind the physical fit to a reviewed learner revision, emit frozen
candidate packet(s) before DEV opens, independently reload and compare
their behavior, then test the candidate inside the Qwen4 graph.
SML-TUTOR publication must remain gated on its independent exact
capability examiner and prior-skill retention, not memory Brier loss.

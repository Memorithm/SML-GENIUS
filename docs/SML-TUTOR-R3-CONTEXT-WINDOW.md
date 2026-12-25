# R3 context window: diagnostic, not model promotion

Base audited: `e04ba8b2883c58ab3c3610efd28adea8729cb3ce`. Final workspace gates used accepted base `546f7b2d3adc2113a22ec9ee57ac4aaab5e797ee` with the unrelated five Corpus Factory changes incorporated. The two-byte R3
atlas represents a 16-bit context, not a theoretically established optimum.
Both CPU and resident GPU paths encode that geometry; changing an integer
without changing the trainer and reader cannot increase its receptive field.
The frozen parent stays immutable. No A26 or A27 image is replaced.

## Reference implementation

The probe compares 2, 64, 128, 256, and 512 **bytes**. The first is a
bit-identical short-context control. The dense residual learns signed Boolean
lag taps; the sparse contrastive residual learns exact eight-bit equality
conjunctions at discriminating lags of equal-length paired TRAIN examples.
Only the first shared divergent MSB head is trained in the latter. No
hash collisions, no labels supplied by the prior, and no modification of Q4.
The residual does not yet participate in normal inference.

Run the bounded authored diagnostic:

```sh
cargo run --locked -p sml-core --bin sml-r3-context-window-probe -- --uniform
# Physical diagnostic: bind a private, already admitted checkpoint.
# All three independently recorded SHA-256 values are required.
cargo run --locked -p sml-core --bin sml-r3-context-window-probe -- \
  --q4 PRIVATE_DIRECTORY Q4_SHA256 METRICS_SHA256 MANIFEST_SHA256
```

All widths use identical fixed TRAIN/DEV rosters, four epochs and rate 0.4,
with no protected TEST access. These are experimental conditions, not
selected hyperparameters. Each width and model arm starts afresh. The probe
checks source bindings, distinct histories, window isolation, normalized
probability law in tests and immutable parent/DEV. Report paired correctness,
not just marginal classification, latency, learned coefficients and logical
payload (not allocator/RSS cost).

## Synthetic observations

The optimized probe binary built from the current source, linked against the
newly compiled exact core library, produced the following *paired* results
with both the uniform prior and the synthetic Q4 fixture:

| Width | Delayed cue (384 pairs) | FR/EN fixed question (128 pairs) | Inverted unseen question (128 pairs) |
|---:|---:|---:|---:|
| 2 | 0 | 0 | 0 |
| 64 | 128 | 32 | 0 |
| 128 | 192 | 64 | 0 |
| 256 | 256 | 96 | 0 |
| 512 | 384 | 128 | 0 |

The fixed-question DEV uses new equipment names and filler words; the inverse
questions deliberately reverse the expected answer using the same evidence.
This is binary first-answer-byte prediction, not fluent generation or
independent natural-language comprehension. The failure on inversion shows
that increased receptive field and state discrimination alone do not learn
question/evidence relations. The sparse residual activated twelve coefficients
in the delayed-cue panel at width 512, and eighty in the bilingual fixed
question panel. This is not a general model size or a semantic result.
A production candidate must learn compositional state/question interactions
and pass a separately partitioned real bilingual panel, including unobserved
relations, negation, paraphrases, distractors, long histories and abstention.
Require improvement versus frozen R3 and the protected A26 competencies
before integration. Do not select or promote using the protected TEST set.

## Other limiting constants: audit and priority

These are static source findings, not measured optimum values. A configured
resource envelope can legitimately be fixed; distinguish it from a learned
model's ability to see and use evidence. Preserve schema/format/security caps
until their contracts are replaced, rather than globally increasing numbers.

| Priority | Observed location and constraint | Risk / calibration |
|---|---|---|
| P0 | R3 byte atlas, two immediate prior bytes (16 bits); GPU tape 17 updates per bit | Older distinctions unobservable. Sweep above; compare question/evidence interaction and resource costs before GPU redesign. GPU execution batching is not context. |
| P0 | `sml-tutor/src/engine.rs`, native ANF lessons: at most 12 inputs; `anf_lesson.rs` | Wide 1,024-input solver capability does not automatically enter Tutor's native path. Test sparse wide lessons and disjoint independent labels. |
| P0 | `sml-tutor/src/engine.rs` LEARN branch: Witness first, Compose/transfer only if Witness does not determine the function | A valid but expensive Witness may hide composition gains. Compare candidates on TRAIN and independent DEV with complexity and time budgets; never select on TEST. |
| P0 | `sml-tutor/src/compose_backend.rs`: take first 32 checkpoints before filtering; circuit size <=512 nodes, blob <=64 KiB | An invalid/wrong-width prefix can suppress a valid certified feature. Separate scan/decode envelope from admissible feature capacity; retain proof checks. |
| P0 | `sml-tutor/src/episodic/engine.rs`: premise <2048 bytes else top four lexical hits | Abrupt discontinuity and potential evidence loss. Sweep 2047/2048/2049 bytes and evidence rank 1/4/5/8; include conflicting memory and abstention. |
| P1 | Episodic reader top 12 lexical results, native memory 16 pages and 64 candidates, dialogue suffix 256 bytes | Relevant evidence may be discarded; calibrate recall versus latency, page budget and no-evidence behavior. |
| P1 | A10 first 80 informative words; A9 maximum 48 keywords; A10 six excerpts examined/three retained; A11 2–96-byte spans and three proposals before deduplication | Long/late evidence and competing spans lost. Sweep 80/160/320 words, 48/96/192 keywords, 96/192/384 span bytes with fixed DEV. |
| P1 | Numeric operation parser 48 candidates, first 12 tokens for roles, six digits and negative-value exclusions | Parsing and arithmetic circuit width must move together. Test signed values, seven-digit values, late roles, distractors and overflow. |
| P1 | `stream-fit.rs`: learning rate .15, eight epochs | No optimum inferred; compare .0375/.075/.15/.3 and 1/2/4/8 epochs on DEV, report forgetting, samples and wall time. |
| P2 | Compose pivots 16, recursion 10, visit/node budget 4096; memory score thresholds and weights | Budget and hypothesis selection affect useful complexity; sweep with negative controls and resource accounting. |

Do not confuse the sixteen possible two-input Boolean truth tables with a
tunable count of model experts. They exhaust the mathematical two-input
functions. The useful degrees of freedom are variable arity, connected
circuits, adaptive routing, learned factorization, and actual training.

### First concrete audit repair: Witness learns from eligible Compose circuits

The prior selector truncated the checkpoint list before checking eligibility.
The repair separates 32 admitted models/features from a bounded metadata
scan of up to 128 entries (four metadata checks per previous slot). It
retains a strict cumulative 2 MiB decoder input allowance, and the previous
64 KiB checkpoint and 512-node caps. The cheap circuit prefix is only a
rejection filter: the full checkpoint decoder and independent examiner remain
authoritative. The new scan cap is an explicit resource envelope, not a
claim that 128 is optimal; if meaningful prerequisites exceed it, measure
coverage before changing it. The regression fixture places a certified
circuit after 32 ineligible entries with unchanged TRAIN labels and checks
all 256 oracle cases. It separately checks truncated, oversized, malformed,
foreign, over-node-budget and budget-boundary inputs. This does not yet
change candidate preference when Witness independently solves a lesson.

A second, distinct Witness transfer bottleneck is the requirement
`n - floor(n/5) >= u + k + 7`, conditional on full independent rank
where `u` is the input count and `k` the retained independent nonlinear
features (intercept plus six spare FIT rows). For u=12, n=24, k=1,
the margin is satisfied; k=2 makes it fail even if the second feature's
true coefficient is zero. n=26 supplies the necessary FIT size. This is
a verified algebraic implication of the source, not a measured model
failure. Test nuisance-feature and rank dependence at 24/26, measuring
refusal causes; do not lower the margin or use exam labels to choose features.

For subsequent role binding, construct balanced four-cell held-out sets
(fact A→B/B→A crossed with question A→B/B→A), with identical vocabulary
and controlled distances; require all four answers and cited roles.
Compare fact-only, question-only, joint roles, and oracle, not simply
marginal answer accuracy.

A secondary local smoke used the existing Q4 test-fixture trainer (8 pages,
8,192 parameter slots, artificial text) and the same new Rust diagnostic
sources with the newly compiled exact core library. Its pinned Q4,
metrics, snapshot and COMPLETE files were hashed before and after the
complete diagnostic, with exact equality; an intentionally incorrect
manifest digest was refused. Paired sparse results reproduced the table
above, including all inverse failures. This verifies the Q4 entry-path
mechanics with synthetic weights, not the private R3 checkpoint.

The separate deterministic `witness_margin_nuisance_diagnostic` confirms
that this is consequential, not just algebra. On 64 seeds at 12 inputs
and the exact target `(x0 AND x1) XOR x11`, the additional irrelevant
`x2 AND x3` circuit changes admission from 60/64 to 1/64 using 24 TRAIN
rows. With 26 rows, both arms admit 61/64. Every admitted circuit is exact
on all 4,096 possible inputs, including the independent cases. This is
a controlled synthetic transfer diagnostic (not a language score).
A suitable next change is TRAIN-only subset selection with a preserved
margin and independent examiner, rather than blindly adding examples or
discarding the margin.

The consolidated adaptive repair uses a bounded minimum-feature search
only when the entire nonlinear basis exceeds the unchanged FIT margin.
It tries at most the existing library feature quota of single-feature
exact solves, in stable order, with only FIT labels. HOLD is not consulted
until selection is frozen; the previous full-TRAIN and external examiner
remain unchanged. If no permissible single-feature hypothesis exists, it
abstains rather than weakening the margin or trying other HOLD candidates.

On the exact same 64-seed nuisance diagnostic, admission with 24 TRAIN
rows is restored from 1/64 to 60/64 (the one-feature arm remains 60/64).
Both 26-row arms remain 61/64. A negative-control target that actually
requires both nonlinear features has 0/64 admissions with insufficient
24-row margin and 0/64 with only one feature at 26 rows; at 26 with both
features it admits 60/64. Every admitted model is exact on all 4,096
domain points. This is bounded synthetic evidence of improved Witness
selection, not a measured improvement of A26/A27 language, and no
unqualified model is promoted.

Final local workspace gates on Rust 1.89.0: formatting and strict Clippy
passed, 3,891 tests passed, zero failed, 22 ignored; actual probe binary
ran successfully with the uniform parent. These do not replace the pinned
physical R3 diagnostic or independent language qualification.

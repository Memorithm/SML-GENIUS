# R3 grounded support residual on the ordinary checked reader (candidate)

Base for the isolated patch: reviewed #1389 head
`b02ed9147fa43379fa4e547dbbf98659d13ec3ee` on accepted #1388
`3505393b73e5bffff7d995495eb7932f7ed4af25`. Apply only after that head's
acceptance and an exact source comparison. No default, image, Q4 or production
weight change; no real corpus or model score is claimed here.

The first R3 organ consumes explicit L rows. The optional literal binding
operator consumes a narrowly typed Q/R request. Neither is ordinary NLI or
general open-ended QA. A two-byte parent cannot infer the truth of a claim
from lexical likelihood, and the previous exact-lag diagnostic did not
generalize inverted questions. This candidate learns **whether an already
checked assertion has sufficient evidence to be emitted**, not the assertion
itself.

## Learner and frozen evidence boundary

The feature extractor scans all supplied complete evidence strings within
the explicitly admitted byte/feature envelope. It uses exact normalized
word keys, query/answer coverage and the relative order of *all* occurrences
of adjacent request words, including missing or ambiguous order. Exact sparse
keys and generic order features are trained rather than fixed answer weights;
no hash collisions or absolute lag. The frozen R3 bit prior contributes
bounded lexical-cost features over every eligible byte of every supplied
observation, independently per statement; count the actual MSB head calls.
Its context remains two bytes. A separately fitted R3-off residual uses
the same structural features with no parent calls. This does not claim
that the raw parent's training already supplies semantic competence.

Fit online on matched *support / nonsupport* evidence contrasts: the same
language, query, authoritative answer/class, and differing genuine evidence.
The labels must come from an independent examiner of the reader, not the
language prior or regex claims. Use TRAIN-only updates and threshold
calibration, frozen before DEV. Compare identical held-out examples with
the separately fitted structural R3-off control. A lane can veto only if
correct assertions are never withdrawn on DEV, correct support is scored,
and R3-on withdraws more wrong assertions than R3-off, with incremental
vetoes in at least two independently pinned examiner families. Distinct
SHA and family identifiers do not by themselves prove semantic independence:
the operator must verify provenance and exclusions. A wrong-answer veto
is a refusal, never a newly correct assertion.

The native fit driver streams, checks the exact file pin on every pass,
refuses duplicate cases and cross-TRAIN/DEV family/case overlap, verifies
the immutable Q4 checkpoint, and writes private artifacts only after
the fit and examination complete. No protected TEST access, automatic
admission, or training from live journals. A zero admission mask permits
only an explicitly marked shadow/control mode.

## Executable private route

Input TSV contains one row per independently labelled contrast:
`family_sha256<TAB>fr|en<TAB>q|follows|open|contradicts<TAB>query_hex<TAB>answer_hex<TAB>support_evidence_hex_csv<TAB>nonsupport_evidence_hex_csv`.
Each evidence component is one complete cited/compared observation, hex
encoded to preserve its exact UTF-8 bytes and boundaries. For NLI answer_hex
is empty: the kind binds the authoritative class. Keep exact source receipts
locally, including baseline reader/lesson identity, case and family origin,
and labels; do not generate DEV from the TRAIN prompts or read embargoed TEST.

With locked Rust 1.89.0 after exact accepted merge/gates:

```sh
cargo build --locked --release -p sml-core --bin sml-r3-support-fit
cargo build --locked --release -p sml-tutor --bin sml-tutor-a5
sml-r3-support-fit "$ROOT" "$Q4" "$METRICS" "$MANIFEST" \
  "$IMAGE_PIN" "$LESSON_PIN" "$TRAIN" "$TRAIN_PIN" "$DEV" "$DEV_PIN" \
  "$NEW_PRIVATE_OUT" "$CASE_BYTES" "$FEATURES" "$PAIR_UPDATES" "$PASSES"
sml-tutor-a5 --a27-r3-read "$IMAGE" "$IMAGE_PIN" "$LESSONS" "$LESSON_PIN" "$JOURNAL" \
  "$ROOT" "$Q4" "$METRICS" "$MANIFEST" \
  --support-shadow "$MODEL" "$MODEL_PIN" "$RECEIPT" "$RECEIPT_PIN"
# --support-control CONTROL CONTROL_PIN RECEIPT RECEIPT_PIN (R3-off shadow)
# --support MODEL MODEL_PIN RECEIPT RECEIPT_PIN (only a qualified nonzero mask)
```

All inputs and receipts are private and independently pinned. The old
nine-argument R3 profile retains the explicit L protocol unchanged. The
support profile opens one frozen parent, does not ingest lexical choices,
and uses ordinary Q/R/N. The episodic-only probe has a special synthetic
image identity and is shadow/control only; it cannot activate a veto.

The authoritative checked reader runs first. For Q/R the support input
consists only of exact cited statements and the asserted value. Native
pages must be whole observations, not the tail of an overlapping chunk.
For N the support input is the actual complete premise compared by
episodic/POSIT; the first POSIT premise is not conflated with all ranked
pages. Typed/governed clocks, procedures, chronology, quoted turns, G25,
existing abstentions, missing citations, fragmented evidence and
unsupported lanes do not enter this lexical residual. Over-envelope
evidence is an explicit coverage bypass with the original checked answer
unchanged, never silently truncated. A qualified active veto can only
withdraw an assertion and its citations, emit language-specific abstention
or the NLI "-" marker, and must not fall through to another reader. The
shadow and off controls must preserve the baseline output byte-for-byte.

Each ordinary row has one support status; terminal receipt distinguishes
scored rows, unscored, bypass, raw/admitted/applied veto, bytes, actual R3
head calls, page loads and feature nanoseconds. No data or answer text
is emitted in support diagnostics; outputs and raw proof remain private.

## Independent qualification

`scripts/r3_support_replay.py` accepts a private JSON manifest with pinned
binary, image, lessons, ordinary journal, independent labels, model/control,
receipt, parent pins and explicit CPU/RAM/time/repetition limits. It checks
paired output invariants on baseline, R3-on shadow, R3-off control shadow,
and active only for a qualified mask. Labels are TSV rows
`ordinal kind language SHA256(baseline_payload_without_elapsed_time) correct|wrong|abstain`
prepared by the existing independent scorer. No gold reaches the reader.
The verifier reports p50/p95 row latency including feature work and all
coverage bypasses, feature latency separately, parent counters, wrong
withdrawals and correct-answer losses with no reclassification. A raw
wrong answer withdrawn is still not an asserted correct response. All
non-vetoed payloads must be identical to baseline, shadow/control cannot
modify any, and vetoes may only produce the exact abstention with zero
assertion bytes/citations. Rotate process order and verify file identities
before/after. A synthetic probe cannot satisfy this full-reader comparator.

The next meaningful real experiment needs exact owner-authorized R3,
A26/episodic artifacts, independent FR/EN paired TRAIN and DEV with full
reader provenance, and actual ordinary replay via the admitted infrastructure.
Report no promoted result until the full native build/test gate and this
paired replay are complete. No current evidence that the R3-on veto
improves a real corpus, or that its cost is justified. The hook remains
opt-in. A future retrieval-ranking variant must separately demonstrate
gains without omitting genuine contradictory evidence or violating typed
gates; do not reinterpret a lexical likelihood as an inference class.

Local draft validation: Rust-1.89 direct independent module/interface
compile with warnings denied, exact SHA implementation and a test-only
synthetic MSB prior; tests of relative order beyond 512 bytes, unseen name
control, ambiguity, complete prior calls, canonical checkpoints, resource
refusal, two-family admission, exact citations and prior-off separation.
Standalone synthetic driver smoke produced no admission (mask zero), and
a cross-family overlap was refused before output. The actual CLI fixture
using the existing real synthetic Q4 trainer is prepared, not yet run.
No full native binary or real qualification run was performed in this draft.

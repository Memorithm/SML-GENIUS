# Idle study: native Corpus Factory → Tutor handoff (stage 1)

**Status:** bounded offline packet verification and cooperative inference priority.
No learning, source download, model mutation, or automatic promotion is enabled by
this stage. The current reader's behavior is unchanged unless the host explicitly
configures the priority root. The host remains the source of authorization.

## Motivation / objectif

Corpus Factory is intended to become SML-GENIUS's knowledge acquisition organ:
Tutor identifies a measured knowledge gap, requests a small relevant packet,
checks rights and lineage, learns on an isolated candidate, and qualifies that
candidate without compromising the currently served model. Human inference
has priority. This change establishes the native packet/priority boundary, not
a claim of continual-learning performance.

## Native interface

Create a private, new, canonical priority directory:

```sh
sml-tutord study init /absolute/private/priority
```

The host may configure the ordinary reader with the absolute canonical path:

```sh
SML_STUDY_PRIORITY_ROOT=/absolute/private/priority sml-tutor-a5 --a26-read ...
```

The demand is a canonical two-column UTF-8 TSV with precisely these fields:
`schema=SML_IDLE_STUDY_NEED_V1`, `parent_sha256`,
`gap_evidence_sha256`, `source_catalog_sha256`, `topic`,
`max_documents`, `max_bytes` (where separators are TABs, not equals).
The values of the last two fields are explicit host limits, not tuned optimal
sizes. The initial validation envelope is at most 256 documents and 32 MiB,
with nonempty TRAIN and DEV. Per-document 256 KiB matches the existing
R0 factory bound, not a model-context limit. Topic values: `fr-language`,
`en-technical`, `math`, `logic`, `rust`, `metacognition`, `memory`.

```sh
sml-tutord study packet PRIORITY_ROOT NEED_TSV NEED_SHA256 FACTORY_ROOT FACTORY_RECEIPT_SHA256 NATIVE_MANIFEST_SHA256
```

Paths and digests must match a committed R0 Corpus Factory result. The code
uses the existing frozen manifest loader and per-document verifier, including
TRAIN/DEV separation. TEST stays outside the learner data root and is never
opened by this command. The packet receipt binds the need, committed factory
receipt and native manifest; the host must independently bind the demand to
the currently authorized parent and source catalogue. An offline preflight
receipt is not training admission. The result either reports
`SML_STUDY_PACKET_VERIFIED ... training_started=false promotion=none test_unopened=true`
or `SML_STUDY_DEFERRED`, or fails closed.

## Cooperative priority

The ordinary A23–A27 reader obtains shared inference intent before waiting for
the shared resource. Packet verification acquires the exclusive intent and
resource locks nonblocking, then drops intent while holding resource. It checks
pending inference between documents and at the final boundary. A reader that is
already waiting prevents the next study unit from starting. No running process
is killed. This is a cooperative protocol: unconfigured readers, unrelated
services, and the historical daemon do not automatically share this arbitration;
it does not promise a numerical latency or GPU scheduling guarantee.

## Required next gates

* Durable host queue, exact approved source routes and immutable handoff receipts;
  retry interrupted acquisition only from trusted sources, with explicit rights,
  deduplication and SEEN review before admission.
* Bind current parent and actual native trainer. Train bounded units on a copy
  with resumable checkpoints, cooperative yield, bounded resources, and
  independent held-out assessment. Never expose TEST to Tutor.
* Independently measure improvement and regression, verify provenance,
  and allow promotion only through the host's authorized release controls.
* Qualify the complete path on real target hardware and preserve an audit trail.
  No uncontrolled web access, implicit rights escalation, or model self-approval.

The synthetic contract exercises the real R0 factory and native cohort checker,
the actual Tutor packet CLI, a withheld TEST directory, invalid pin refusal,
and actual ordinary reader intent under an exclusive resource lock. It does not
measure learning success, production inference speed, GPU or model quality.

## Stage 2: real small-packet A10 framing (candidate only)

The earlier bulk A10 transport requires at least 64 MiB TRAIN and 4 MiB DEV,
and both languages; the stage-1 idle packet has a **combined 32 MiB cap**.
Those envelopes cannot overlap. Do not silently relax the historical bulk
training policy. This separate small-packet route emits the same native binary
frame layout using the shared encoder also used by the existing bulk transport,
but has a **distinct, unadmitted** receipt schema that the existing bulk seal
rejects. It never certifies a Tutor lesson, runs a trainer, or opens model
weights. A proof of useful ongoing learning still requires a reviewed
small-packet admission contract, a checkpointable physical worker and
independent model examination.

```sh
sml-tutord study frames PRIORITY_ROOT NEED_TSV NEED_SHA256 FACTORY_ROOT FACTORY_RECEIPT_SHA256 NATIVE_MANIFEST_SHA256 VERIFIED_PACKET_SHA256 CURRENT_PARENT_SHA256 LANGUAGE_ATTRIBUTION_TSV ATTRIBUTION_SHA256 NEW_PRIVATE_OUTPUT
```

The packet pin comes from the independently retained previous native packet
preflight. The parent digest is supplied independently by the host and must
match the demand. Attribution uses the existing
`SML_A10_LANGUAGE_ATTRIBUTION_V1` framing, bound to the exact **single native
manifest** and covering every TRAIN row in manifest order; each language
and review-evidence pin is independently reviewed. A French-language or
technical-English need must have at least one corresponding reviewed TRAIN
document. Bilingual packets are allowed; a one-language packet is allowed.
No claim of technical-English domain quality follows from its language tag.
For any other subject the A10 route refuses instead of treating mathematical
or Rust learning as language statistics.

The native controller re-verifies packet bytes and checks cooperative priority,
then emits only actual TRAIN documents in canonical native manifest order.
Each present language is a length-delimited UTF-8 frame stream, with its own
terminator and byte/count/SHA receipt. DEV digests are verified by the
controller during packet preflight, but DEV bytes are never framed or handed to
a trainer. TEST stays unopened. The proposed order is **not** a certified
Tutor plan and cannot be substituted in the existing bulk training recipe.
The new directory is private and exclusive; the final catalog is committed
last. If the controller is interrupted or a reader requests priority,
an incomplete directory has no final catalog and remains unadmitted;
retry only in a new private destination. There is no automatic deletion.

The new schema `SML_A10_IDLE_STUDY_CANDIDATE_V1` binds packet, need, manifest,
parent, approved-route catalogue and review/SEEN/attribution evidence,
proposed order and frame bytes. `SML_IDLE_STUDY_A10_FRAME_CATALOG_V1` binds the
whole candidate directory. Neither schema grants TRAIN permission. Keep the
original bulk 64 MiB/4 MiB and bilingual gate, original seal and physical
worker unchanged; no live GPU or weight change has occurred.

The synthetic CI fixture also runs the existing standalone native A10 CPU
statistics reference on authored fixture frames only, checks the exact
SML10D01 length, document/byte counters and trigram-event conservation, then
discards its synthetic delta. This proves the frame transport is understood by
the actual A10 parser; it is not a GPU test, admission, or a run of the private
model.

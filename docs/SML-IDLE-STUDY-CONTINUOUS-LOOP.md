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

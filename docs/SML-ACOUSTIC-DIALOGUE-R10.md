# R10: Causal listening, yielding and confirmed reply gate (experimental)

## What is actually learned

R10 uses the retained authorized AMI IHM source: exact 12 Parquet files
(3,632,139,068 bytes), exact manual annotation ZIP, exact R9 causal past-only
1.5 s features. Each file and retained R9 row is reverified, no new download.
The label is the next observed annotated lexical onset by a different
participant versus the same participant within 1.5 s, at an annotated act end.
Exclude overlapping participant speech, near-simultaneous onset (100 ms)
and no next onset within the horizon. Future timestamps construct the target
only; no future features and no identities, transcript, or raw audio in model.
This is **observed speaker transfer**, not a human-agent semantic end of turn,
audibility, continuous VAD, or permission to interrupt. In the retained corpus,
labels and input features are real, but act endpoints are gold.

The split inherits R9 fixed metadata-only grouping (speaker/meeting family
disjoint). Historical AMI TEST is not a new independent test source. Fixed
28 prosody features, 16 quantized Boolean vote rounds, no geometry, threshold
at the 95th percentile of development negatives; write the immutable
checkpoint before calculating TEST scores. Training rows 1,502 (223 positive),
DEV 416 (64 positive), TEST 943 (120 positive), 35/8/12 voices in 9/2/3 families.
TEST AUC 0.65374646; 10 TP, 26 FP, 110 FN, 797 TN. No strong deployment claim.
Weak candidate, especially recall 8.33%; it is not activated by default.
Original R9 act-end cue stays distinct with its type and checkpoint.

Addressee annotations on this subset: TRAIN 55 single +301 multiple,
1,658 unknown; DEV 578 unknown, TEST 1,282 unknown. Unknown is never a
negative. No direct-address model is trained/qualified here: no held-out
positive labels or human-to-model recipient labels. No personal conversations.

## Native control contract

`sml_core::tutor::acoustic_turn::TurnController` consumes a typed
ObservedSpeakerTransfer checkpoint and bounded monotonic observations. Actions
Listen/Hold/Answer/Yield are advisory proposals only, not host commands.
Activity must come from an echo-isolated inbound stream; unknown never
authorizes a reply. Explicit current-turn address + independent confirmed
release + actually observed speech + quiet are mandatory. Valid past-only
transfer cue can shorten confirmed pause from 900 ms to 300 ms; otherwise
fixed confirmed pause fallback. No feature or low score alone is an endpoint.
A side conversation or unknown recipient cannot invoke Answer. Audible or
unknown inbound activity while speaking proposes Yield. Wait for output Idle;
same interrupted turn cannot restart; new incoming turn can rearm.
No duplicate Answer in the same turn; stale, malformed or missing observations
cannot authorize a fast reply. The host must acknowledge and manage output.

The actual native tester `sml-tutor-acoustic-dialogue-probe --fit-pinned
INPUT SHA NEW_PRIVATE_CHECKPOINT` runs the real training and uses the new
controller on all 943 real historical TEST feature rows under controlled
address/release/activity context (not a real-time mic replay). Zero control
failures; 36 early proposals, 10 true transfers/26 same-speaker examples.
The fixed independent-release baseline still supplies the fallback. The
checkpoint is byte-identical across two executions, wrong input SHA and reused
output path refused. No default SML reader change, no A26/A27 weight mutation.

## Boundaries and next real integration

Not an autonomous conversational model yet: it needs native continuous
waveform/DSP/VAD with echo cancellation, a streaming ASR or text input
contract, independently calibrated EOT, explicit addressee from dialog/ASR
context, then native reader answer routing and cancellable speech synthesis
on Answer/Yield. Wire the proposal to the persistent checked A26/A27
conversation session, preserve journal order and prevent stale/partial output
from being committed to Tutor or memory. Do not emulate actual model speech
with an unrelated classifier. Existing native reader and acoustic research
entrypoints are separate until that end-to-end route is qualified. LiveKit
FR/EN external TEST remains sealed and must stay uncalibrated. New FR native
conversation candidate SUMM-RE (CC BY-SA 4.0) needs source/version/consent
and anonymity/rights audit, disjoint meeting/speaker groups, and full
data lineage before acquisition. Basis Conversations 1500 is gated with
custom terms; no access request or acquisition without owner approval.
Neither is admitted in this lot.

Actual private runner code `prepare_transfer.py` / aggregate receipt live
with the RemoteOps acoustic research work, no private text/audio/features,
checkpoints or identifiers in repository/public artifacts. Exact sources
and aggregate metrics only. This is a research candidate, not promotion.

## Verification scope

13 focused native Rust tests passed (including the causal controller and shared
SHA/identity modules); two fixed-fit checkpoints are byte-identical. Exact
current main is `3505393b73e5bffff7d995495eb7932f7ed4af25`. The prior R1
workspace gate was on the earlier #1385 source, not this R10 candidate. The
full mandatory local workspace gate was not rerun because isolated scratch
space was exhausted; draft PR CI and exact-head review remain required. No
actual A26 answer invocation or continuous audio, direct address, EOT, full
model or production qualification is represented.

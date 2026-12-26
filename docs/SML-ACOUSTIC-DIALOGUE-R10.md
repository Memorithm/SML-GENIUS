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

## R10-W — native causal waveform replay (explicit opt-in)

The prepared feature path is unchanged. The new `acoustic_waveform` module
accepts mono finite f32 samples at 8 kHz or the retained AMI rate of 16 kHz.
A ring holds at most 1.5 s of already received samples; an incomplete window
is refused. Snapshot normalization, ratio-two Kaiser-windowed sinc
resampling, 40 ms frames / 20 ms hop, Hann-windowed direct autocorrelation
and the 28 prosodic observations implement the historical layout. Centered
resampling is restricted to that **past-only window**, with zero padding
at the edges; it does not fetch future stream samples. Different chunk
partitions yield exactly identical Rust snapshots. Other input rates,
nonfinite samples, silence, insufficient activity and pitch coverage refuse.
This is binary32 numerical parity within a tested tolerance, not a claim
of cross-library bit identity.

Offline native controller replay:

```bash
sml-tutor-acoustic-dialogue-probe --waveform-pinned JOURNAL SHA CHECKPOINT SHA
```

The two inputs must be canonical absolute regular files with exact nonzero
lowercase SHA-256 pins; no output file is written. `SMLWAV01` journal format:
magic (8 bytes), sample rate (u32 LE), then records:
- `T` + u64 turn identity + u64 sample-clock origin ms; increasing,
  nonoverlapping turns reset the ring and cached cue.
- `C` + u32 sample count + that many mono f32 LE, count 1 through complete
  1.5 s window; chunks stay in arrival order.
- `O` + u64 monotonic now ms + four u8 fields: activity
  (0 unknown, 1 speech, 2 quiet), address (0 unknown, 1 to model,
  2 elsewhere), confirmed release (0/1), output (0 idle, 1 speaking).
  The host supplies these as separate evidence. A timestamp before the
  actual received sample endpoint refuses. Sample timestamps ceil
  fractional milliseconds.

The last complete **speaking** snapshot is frozen for the subsequent quiet
observations; samples arriving in silence never move this cue forward.
Unknown activity clears it, and refusal supplies no acoustic feature.
The existing controller still requires independent activity, explicit
addressee, independently confirmed release and pause before proposing
Answer. Its independent fixed-pause path remains labeled separately;
neither proposal actuates a response. The replay has explicit operational
limits (16 MiB journal, 1 MiB checkpoint, at most 4096 observations/turns
and 100000 chunks); these are resource guards, not signal thresholds.

### Retained real-waveform parity (TRAIN only)

A deterministic predeclared 32-pair subset of one previously pinned AMI
TRAIN shard: 64 endpoints requested, two refused by the historical
boundary-window completeness check, 62 evaluated. No historical TEST,
DEV or external LiveKit data opened for this comparison.

| Result | Measurement |
|---|---:|
| Accepted in historical Python and native Rust | 62/62 |
| Admission mismatches | 0 |
| Maximum absolute feature difference (all 28 components) | 7.153e-7 |
| Mean absolute feature difference | 5.300e-8 |
| Prespecified absolute numerical tolerance | 2e-5 |
| Rust chunked versus single-ingest snapshot differences | 0 |
| Score mismatches, same pinned R10 transfer checkpoint | 0/62 |
| Cue proposal mismatches | 0/62 |

The source archive, retained mapping, original extractor, and actual
ObservedSpeakerTransfer checkpoint were verified against existing digests.
No raw samples, identifiers, per-window features or weights are published.
The checkpoint was read, not refitted or changed.

Cloud CPU timings, per accepted window (p50 / p95):
- Original Python waveform-to-features, including in-memory WAV preparation:
  2.518 / 10.303 ms.
- Rust ingestion and waveform-to-features: 2.305 / 5.011 ms.
- Independent same-window Rust ingestion, waveform features and actual
  checkpoint score: 2.103 / 3.834 ms.

These are two separate bounded diagnostic measurements; noise and differing
timing boundaries prevent treating their ratio as a production speedup.
No microphone acquisition, ASR, synthesis, network, GPU or physical Thor
latency is measured. The score parity is not an EOT accuracy result.

17 focused exact-source Rust tests passed (including existing head/controller
tests). The actual new CLI was executed with a pinned real checkpoint and a
synthetic controlled waveform journal, yielding one separately attributed
fixed-pause proposal and no response activation; both incorrect journal and
checkpoint pins refused. Controlled tests additionally prove a genuine
waveform-derived cue can reach the cue-supported branch, while missing
address/release refuses it, incomplete/new-turn history cannot borrow an
old cue, and future quiet samples do not alter the speaking snapshot.
Strict targeted Clippy passed. Full workspace CI remains necessary before
merge; no runtime activation or A26/A27 qualification is asserted.

**FR.** Ce raccord ajoute une fenêtre acoustique native causale et un rejeu
hors ligne explicitement activé. Les 62 fenêtres TRAIN réelles donnent les
mêmes scores et décisions de cue que l'extracteur historique. La réponse
reste une proposition contrôlée par des preuves indépendantes; aucune
conclusion sur la fin réelle d'un tour, l'adresse ou la conversation A26.

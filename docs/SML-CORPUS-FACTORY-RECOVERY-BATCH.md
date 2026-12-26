# Corpus Factory: durable global preparation and native idle-study batch

Integration boundary: SML-GENIUS main de5abc2a2ac153b2143d8fc0dd05d7bf25a46de8 (#1380). This lot makes the preparation and native framing stages restart-safe and reduces redundant frame/delta materialization without admitting training. The real corpus and skill-specific cold-load comparison remain distinct gates.

## Durable global corpus join

The optional --durable execution keeps a private sibling stage and exclusive
lock. Every writing subprocess inherits that same open lock descriptor, including the native children of the hierarchical merge wrapper; an orphan worker excludes a resume even if the orchestrator and wrapper were killed. After validated merge (including exact input catalogue and native
index/edges), capacity, collision census and near receipts, it commits
an fsynced checkpoint with the catalog pin, binary pins, profile, totals,
output path and exact budgets. Existing legacy mode is unchanged except for
a stronger native merge receipt/artifact verification. A fresh run refuses
an existing stage. Resume requires --durable --resume-durable plus
--resume-checkpoint-sha256 from a separate verified audit. Revalidate each
completed receipt and the exact binary/body catalogue; neither a different
budget nor a modified artifact can silently inherit old work. Complete
near output is hashed before checkpointing; positive rechecks are executed
again if interrupted. Failed partial folders are retained rather than
overwritten. The nested native programs retain or clean their own work
according to their existing contracts; no claim that an interrupted
individual Rust sort is resumable. An ended capacity-limited run remains
terminal, not automatic permission to increase budgets.

The actual Rust index, prefix and language binaries were used in the existing
engineering integration test. New cases: exception before collision census,
explicit matching resume skips completed merge/capacity, rejects changed
checkpoint pin/budget and altered merged bytes; resumes after near completed
without recomputing prefix stages; actual SIGKILL before the collision phase
leaves valid checkpoints, resumes from them and produces the same exact
positive edge file. A separate bounded engineering control kills the orchestrator while a direct prefix worker is alive, and both orchestrator and merge wrapper while the nested worker is alive. Resume is refused until the last worker exits. This is format/integrity/recovery engineering only;
the full stock and resource/throughput qualification require real Thor
inputs and a reviewed, one-shot RemoteOps route.

No model, corpus rights admission, role assignment, training or promotion.
No automatic retry. Keep original source and failed artifacts private.

## Native A10 idle-study batching

A training packet currently produces a dense integer delta of exactly
134,217,768 bytes per language (40-byte header, 33,554,432 i32 coefficients).
Independently fitting every small packet multiplies dense output and reduction
I/O. The native batch operation instead combines same-parent, independently
pinned TRAIN frame candidates; at most one frame stream is produced per
language. Each original document boundary and within-language packet order
are preserved. A host pins the roster and specifies the aggregate byte
budget, limited by the existing 2.1-billion-byte A10 fit envelope and a
bounded 512-packet catalogue; no permission or resource increase is implied.

The CLI operation is explicit and still under the existing cooperative
study-arbitration lease:

    sml-tutord study batch ROOT PACKET_ROOT ROSTER ROSTER_SHA CURRENT_PARENT_SHA NEW_OUTPUT

Roster format:
    SML_IDLE_STUDY_A10_BATCH_INPUT_V1
    <exact currently checked parent SHA256>
    <operator-approved maximum UTF-8 bytes>
    packet_dir<TAB>catalog_sha256
    one<TAB><independently pinned native frame catalog SHA256>
    two<TAB><independently pinned native frame catalog SHA256>

Inputs must be canonical private directories inside PACKET_ROOT. Each
native frame catalog, individual lane candidate receipt, original TRAIN
order, exact frame hash, document count, UTF-8 byte count, and all common
binding fields are rechecked. The frame reader refuses malformed lengths,
missing/extra terminators, order drift, duplicate packets/manifests/bodies
across the whole batch and stale parents. No DEV or TEST bodies are accepted
by this transport. Yield requests leave an uncommitted partial directory,
never a training admission or overwrite opportunity.

The output has distinct UNADMITTED_IDLE_STUDY_BATCH framing; no bulk A10
trainer accepts it. It explicitly does not certify near/family overlap or
cross-packet DEV/TEST/SEEN exposure. The final independent admission must
verify **every** original packet and their union of family, source,
near-duplicate and held-out provenance before a real bounded fit. Parent
quantized statistics must never be treated as invertible; new-only residual
separate and retention measured before any promotion. No claims of model
learning, speedup, or generalization here.

Engineering validation: two distinct native Corpus Factory fixture packets
were produced via the actual native study packet/frames CLI. The exact
per-language byte sequence in the merged candidate matches original frames
with only intermediate terminators removed; cold replay is byte-identical.
Repeated catalog, parent mismatch, insufficient host budget and altered
input frame are refused, pending inference defers. The independent Rust CPU
fit oracle verifies both languages' 67,108,864 integer coefficients plus
all eight header totals equal the sum of two source deltas. This is a
synthetic format/arithmetic equivalence test, not a representative model
or corpus qualification. A real admitted campaign and GPU path remain open.

Expected batch output size per fitted language is 134,217,768 bytes instead
of N such deltas when N nonempty independent packets are combined.
That is an exact transport/storage comparison, not a measured physical
speedup. No original packet, DEV/TEST or model data may be modified.

# SML-TUTOR — G25 vector quadratic backend, V1 candidate

2026-12-12. Baseline SML-GENIUS `5dca61b1ee5ef85b10e493f6d210cedd03964263`.
The requested training backend is native Rust, GF(2), 256 input and 256 output
bits, local degree two. This software lot qualifies at most one synthetic
lesson per engine instance, not a population or a production service. No new
external dependency, model download, machine reservation, or hardware run.
No code copied from a private destination repository.

## Frozen synthetic software test

Canonical TRAIN queries: zero, 256 single bits, then 32640 lexicographic
pairs. Exact 32897 labels; at most 256 proposals per batch, each bound to
lesson, unit, revision, index and 32-byte input. Independent oracle verifies
32-byte output. Reject an entire batch on wrong identity, order, width or
answer. Learner consumes only verified, matching contiguous batches.

Coefficient identification is triangular: c0=f(0), ci=f(ei) XOR c0,
cij=f(ei+ej) XOR c0 XOR ci XOR cj. No matrix of 32897 squared entries.
One dense candidate: 32897*32=1052704 bytes. Expected 98176 vector XORs in
learning. Payload is ordered raw bytes, no header or padding; the store binds
content digest and lesson identity. Restoration checks shape; it is not a
mastery proof. Inference visits active monomials, with an explicit XOR cap.

Fixture: f(x)=x XOR rotl(x,17) XOR (x AND rotl(x,1)). Teacher computes byte
rotations, oracle computes individual output bits. DEV, TEST and TESTTEST:
32 deterministic rows each, SplitMix64 seed 0xa4093822299f31d0 XOR (split<<32)
XOR row, four little-endian words, replace bytes 0 and 1 by split and row,
set low three bits of byte 2. Split IDs 1,2,3. Each row has weight >=3 and
identity distinct from all other rows. Check digests and reject duplicates
before examination. TRAIN_RECALL all 32897 basis inputs; RELOAD both held
cohorts TEST and TESTTEST (64). Exact 100% in every nonempty cohort. Compare
full 256-bit outputs, not bit-level rounding. No TEST labels enter learning.
Negative teacher flips output bit 0 of row 1; whole batch rejected, no
checkpoint published. Unit bounds, cursor, revision, byte cap, work cap,
stop and malformed format tested. One worker, one lesson per instance,
one attempt; no prerequisites in this first profile. No prior-skill retention
claim: additional curriculum and retention profiles must be qualified later.

## Integration and limits

The existing EngineBackend drives the existing journal, scheduler,
certification and transactional store. The synthetic entry point refuses
other worker/wave/attempt limits. It uses an internal fixture, not a real
remote teacher. Engine's internal lease is logical and does not prove host
admission. RemoteOps must authorize any future actual deployment. The
checkpoint is not a signed inter-repository transfer; no such transfer
occurs here. Independent destination qualification and the real bounded
teacher adapter, retention, cooperative credit and production curriculum
remain open. No model quality, speed or energy claim. The fixed fixture is
not a generalization experiment. Ordinary tests are software correctness.

Validation required before publication: repository hooks and full workspace
fmt, Clippy and tests; do not bypass. The candidate is not yet validated.

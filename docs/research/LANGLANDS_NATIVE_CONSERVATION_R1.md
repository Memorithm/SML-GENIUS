# LANGLANDS native conservation R1 (research, not promoted)

Base: `0d6454513c311ceeef828323398152465feba3f7` SML-GENIUS.
Langlands source: `9924a353b78b2920c20fdf585ae0e302d6206451`.

## Connection

The existing numerical reader's source-local role inventory and relation-frame
extractor feed `CertifiedTutor` in
`crates/sml-tutor/src/episodic/operations/extended/ir/characterization/semantic_transform.rs`.
The original Tutor and default reader remain unchanged. The new route is an
explicit option of the actual `sml-tutor-a5` binary, not a production solver:
`--numeric-semantic-transform-certified` or
`--numeric-semantic-transform-certified-chain`.

* [Span theorem](https://github.com/Memorithm/Langlands/blob/9924a353b78b2920c20fdf585ae0e302d6206451/ForMathlib/LinearAlgebra/SmallEntries/Span.lean):
  augmented exact GF(2) constraints. A label is entailed iff the augmented
  query lies in the span, given consistency proved by a separator for the
  pure-label vector. The independent verifier replays the source rows and
  checks membership/nonmembership. All TRAIN pairs are read and independently
  checked; identical constraints share a representative, retaining source
  digests solely for partition isolation. No cap at 128 examples, but the
  actual feature schema still has six cues (64 ANF monomials).
* [Fibre resampling](https://github.com/Memorithm/Langlands/blob/9924a353b78b2920c20fdf585ae0e302d6206451/ForMathlib/Probability/FibreResampling.lean):
  the joint entry/table transformation has an inverse. The source-local
  transfer witness establishes equality of giver, receiver, amount, item and
  tense; an independently witnessed and learned alternate clause defines a
  two-entry exact fibre, with forward and inverse state replay. Unlike XOR
  signatures, source clauses remain available in the pinned input roster.
* A proposed chain closes only when each linked step preserves the same
  original typed fact, is entailed by TRAIN and has a verified inverse.
  Disconnected, unknown or changed facts stop at the first unverified step;
  repeated surface or geometric stability alone does not close it.

## Execution

Both options accept:
```
TRAIN.jsonl TRAIN_SHA256 DEV.jsonl DEV_SHA256 MAX_BYTES_PER_FILE MAX_ROWS_PER_FILE MAX_BASIS_WORDS MAX_BASIS_OPS MAX_FIBRE_BYTES
```
JSONL records: `{"family":1,"before":"...","after":"..."}`.
TRAIN and DEV must have independent families and exact source text. Digests
pin the actual bytes; source IDs in certificates are one-based TRAIN ordinals.
The caller must validate semantic split independence and rights before invoking.
No TEST, official benchmark labels, weights, output admission, deployment or
hardware launch. The CLI reports every DEV ordinal including refusals; chain
mode reports the requested length, accepted prefix and first unresolved step.
The basis budget is cumulative; independent verifier budgets are per query;
these are logical bounds, not a process-wide memory cap.

## Limits

The independent witness is intentionally restricted to closed English
transfer clauses. The new route cannot certify unrestricted paraphrases,
ambiguous scope, pronouns, arbitrary mathematical reasoning or full-document
closure. Reversibility does not establish semantic truth. A declared exact
field schema is not automatically a faithful model of all language. The
proposal is not activated on the general SBG recurrent/A26 paths; broader
typed obligations, read/write support and end-to-end benchmark gains remain
open. There is no official performance claim.

The executable comparison on the same small contract fixtures is a
correctness/non-regression test, not a quality benchmark. Formal conservation
on altered representations comes before a held-out real-corpus qualification;
later official tests must remain frozen and outside training.

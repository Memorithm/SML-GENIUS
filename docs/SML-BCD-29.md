# SML-BCD/29 — adaptive singleton and run encoding

BCD-27 expanded alternating sparse reports because every run of length
one still paid two bytes for its length. BCD2 preserves the BCD1 header
layout except for the four-byte magic. Source coordinates and payload
formats are unchanged. Tags 0..3 denote single steps with implicit
length one. Tags 4..7 denote repeated runs, followed by little-endian
u16 length (at least two), then the original sparse or bitmap payload.
The low two bits retain the original bitmap and readout meanings.

For a step with d changed coordinates at width W, the canonical payload
cost P is min(1+d, ceil(W/8)). A singleton costs 1+P; a repeated run
of length r>=2 costs 3+P. Compared with canonical BCD1, singleton runs
save two bytes and longer runs have equal size. Compared with the
declared raw comparator (three bytes per step plus d coordinate bytes),
both 1+P <= 3+d and 3+P <= r*(3+d) hold. Thus canonical adaptive
output cannot exceed either comparator, including equal header and
source costs. This is a byte-length bound, not a CPU or RSS guarantee.

The new decoder reads both BCD1 and BCD2, retaining shape, logical
budget, coordinate, padding, run and trailing-byte checks. Older
BCD1-only decoders cannot read BCD2. Existing encode and direct capture
APIs continue emitting BCD1; encode_adaptive and into_adaptive opt in.
Conversion consumes a trusted compact object, walks its runs and
copies payloads without constructing a decoded report. It temporarily
holds two encoded vectors, so it is not direct BCD2 streaming.

Tests cover bitmap boundaries, alternating coordinates/readout, empty
and dense changes, long and single runs, exact roundtrips, size bounds,
idempotent conversion, malformed tags/run lengths and truncation.
The hosted panel replays the 48 BCD-27 controlled configurations,
seven repetitions each (336 roundtrips), asserting both size bounds
and exact reconstruction. Conversion timing excludes cloning the
legacy input, includes its destruction, and does not include initial
BCD1 encoding. Decode timing includes full report reconstruction.
No physical-host measurement or automatic format change.

Run:
    cargo test --locked -p sml-core --lib boolean_causal_compact
    cargo run --locked --release -p sml-core --example boolean_causal_adaptive

Next: direct BCD2 streaming and a bounded reader for consumers that
need only selected source/depth summaries. Qualify separately.

## Observed result

Hosted run 47292576483, job 144904260489: 48 cases, 336 exact
roundtrips. No expansion against either comparator; 36 cases smaller
than BCD1, 12 equal. Aggregate raw/BCD1/BCD2 bytes 782724/188364/158784.
All 12 previously expanding alternating sparse cases now shrink
(aggregate 29598 raw, 36942 BCD1, 22254 BCD2). 63 focused tests passed
in job 144904259947; rustfmt corrections applied.

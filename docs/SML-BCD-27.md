# SML-BCD/27 — lossless compact intervention reports

The frozen-reference study (BCD-26) improved repeated interventions on
the same context. This phase addresses retained report storage without
changing the propagation kernel or the logical report ABI.

CompactReport encodes a validated InterventionReport as a versioned
byte sequence. BCD1 header: magic (4 bytes), width, horizon and source
count (three little-endian u16 values). Source order is preserved;
each source uses one u8 coordinate. Depth is implicit and reconstructed.
Each run has a positive u16 length and one tag (readout-change bit,
bitmap bit). Sparse payload is a u8 count followed by sorted u8
coordinates; dense payload is ceil(width/8) bytes. Select sparse only
when count plus one fits within the bitmap length. Consecutive steps
with identical changes AND readout flag share a single run, including
extinction. Width is bounded to 256 and horizon to 1024.

The encoder validates unique sources, ordered unique coordinates,
one-based depth, complete horizons and original logical gate cost.
The decoder rejects truncation, trailing bytes, bad tags, padding bits,
invalid dimensions/coordinates, zero/oversized runs and budget excess.
It is a structural codec, not authentication or proof of causal claims.
External noncanonical valid encodings may decode; encoder output is
deterministic. Decoding allocates a complete original report within
the existing logical work bound. No external dependencies.

Qualification uses 48 controlled report configurations, seven
roundtrips per case (336), extinction, constant sparse changes,
alternating sparse changes and varying dense changes. The fixtures
are synthetic structurally valid reports, not measured network
trajectories. Record encoded length, a declared uncompressed binary
comparison (10-byte header, one byte per source, u16 count and readout
byte per step, one byte per changed coordinate), estimated retained
Rust object bytes including vector capacities (excluding allocator
metadata), and encode/decode median time. Some patterns can expand
relative to the compact uncompressed binary comparator. Report all
losses. RSS covers the combined benchmark process, not either arm.
No memory or throughput claim until measurement.

Run:
    cargo test --locked -p sml-core --lib boolean_causal_compact
    cargo run --locked --release -p sml-core --example boolean_causal_compact

Existing execution still returns full owned reports. Post-hoc encoding
does not eliminate their transient allocations. No default change,
no model throughput claim, no physical target-host dispatch. Next:
streaming compact assembly directly from intervention effects, with
exact full-report equivalence and peak-memory qualification on actual
network trajectories. Cross-project reuse requires independent tests.

## Observed result

Hosted run 47238430490, job 144723386676: 48 controlled cases, 336
exact roundtrips. Smaller payload in 36 cases; all 12 alternating
sparse cases expanded relative to declared binary comparator.
Sum of comparison payload sizes 782724 bytes versus 188364 compact
bytes. Best single-case ratio 8218/106 = 77.5283. Combined process
RSS 9780 KiB (includes decoded and original reports). Retained
capacity estimates are not peak allocation measurements. 60 focused
tests passed in job 144723386075; rustfmt corrections applied.

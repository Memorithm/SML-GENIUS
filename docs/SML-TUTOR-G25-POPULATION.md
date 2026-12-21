# G25 native population connection
This optional library entry point connects one **pinned** G25 coefficient generation to native SML MOR selection. POSIT dense 256-to-256 and Tutor G25 dense checkpoints use 32,897 little-endian 32-byte coefficient vectors per unit. It is not the five-input P02 encoding, C24 recall policy, or a new training/admission authority.

- Build the private catalog from an independently validated generation: 25,000 ordered `Slot` rows, IDs `0..24999`, unique knowledge keys plus matching lesson, certificate, and object digest. The operator pins the immutable Tutor snapshot and the domain-separated catalog identity. A valid certificate field is not independently re-examined here. No keys or private population belong in this repository.
- `g25_population::Population::open` validates all entries against `PinnedKnowledge` without reading coefficient bodies. It rejects incomplete/reordered/aliased metadata. Loading a valid index alone does not prove that all objects are present, trained, or examined.
- `Population::route_and_evaluate` asks the existing `MixtureOfRouters` to decide; `evaluate` accepts its decision when the caller already routed. Reject empty, duplicate, over-limit, or out-of-range selections and preflight the exact active-term XOR cost. Read and verify only selected checkpoint bodies, one unit at a time; pass the vector to the existing G25 evaluator. Keep labelled outputs and the native decision. No arbitrary output fusion, projection to a smaller state, implicit fallback, mutation or service.
- Dense coefficient storage for a full bank is 26,317,600,000 bytes before metadata. Active work and residency are different. The local payload limit is a logical quota for source and decoded coefficient payload, not a physical RAM limit. Physical admission and any later campaign remain operator actions.
- The integration test uses a fixture catalog of 25,000 metadata entries actually addressed by native MOR, two dense bodies, and one independently certified synthetic Tutor lesson. Outputs, budgets, missing/checkpoint-tamper cases and refusal are exercised. No population training or deployment is implied. No change to CUDA weights or to the existing small-state recurrence.

## Optional consumption by the native SBG model

Memorithm, 2026-12-21. Base [#1293](https://github.com/Memorithm/SML-GENIUS/pull/1293)
at `196a4abf578ad705dc71c1a6c2108c5a9ee6b8fc`.
See [G25 training contract](https://github.com/Memorithm/POSIT-BOOLEEN/blob/aaba9c4552aeb4b048e0c481b9e463b932eab1d8/docs/P12-G25-SML-TUTOR.md)
and [Tutor dense fixture](SML-TUTOR-G25-V1.md).

The new entry point is `sml_tutor::g25_population::coupled::G25Loop::new(model, &population, mode)`.
The caller supplies a fresh native `sml_core::pvp6_sbg_coupled::CoupledSbgLoop<K, 256, D, Q>`.
Use this adapter with the ordinary `run_semantic_recurrent`. The unbound loop
remains the default and needs no catalog. Recreate it from the original
configuration to disable G25. No service, text generator, journal reader,
weight or training policy changes. The small-state LargeBankRecurrent
constructor cannot accept 256 bits. No truncation or expansion is performed.

The ordinary ANF, semantic routing and PVP page execution run first. The new
`rewrite_with_value` stage receives only the current MOR decision and staged
value field. It calls `Population::evaluate` on four little-endian words,
with no second routing decision. Both modes load and verify the same selected
objects, evaluate the same terms and require full agreement across outputs.
Disagreement refuses the cycle. `Mode::Observe` discards the replacement.
`Mode::Apply` feeds the complete 256-bit result to the native Delta-KV projection.
Delta-KV may then edit its configured coordinates. Only a committed cycle
updates the last labelled receipt. A failure leaves owned state, memory,
routing and usage unchanged. Discard external side effects in callbacks.
Native work limits and the per-step G25 quotas apply independently.

### Reproduce the software check

Run with Rust 1.89.0 on Linux. No private inputs are needed.

~~~bash
RUST_TEST_THREADS=1 cargo test --locked -p sml-tutor --test g25_population -- --nocapture
RUST_TEST_THREADS=1 cargo test --locked -p sml-tutor --test g25_population -- --ignored --exact coupled::footprint --nocapture
~~~

The [test](../crates/sml-tutor/tests/g25_population/coupled.rs) uses one
LocalAnfRewriter, two native pages, a fixed route signature per case and one
memory coordinate (254). The high page flips bit 1 before G25. The 256
distinct inputs have weight above two and a first byte outside the three
Tutor exam tags, even after the flip. Half route to a hand-coded identity
(page 0), half to the synthetic Tutor quadratic lesson (page 24,999).
The test checks all 256 pre-memory bits against an independent bitwise
oracle, then scores the model's one-bit ANF readout at coordinate 64.
A separate two-cycle check follows the returned state. Routing is supplied,
so this cannot measure learned selection or language understanding.

Local Linux x86-64, Rust test profile, one serial run. The same 256 rows in
rotating arm order, one cycle each. Timings cover the recurrent call including
selected reads, excluding training, model construction and catalog opening.
The separate peak RSS probe uses a fresh process for each arm over 32 rows
including catalog admission when required. Repeated reads can hit the OS cache.

| Arm | Correct readouts | Median µs | p95 µs | Peak RSS KiB |
| --- | ---: | ---: | ---: | ---: |
| Unbound | 194/256 | 92 | 235 | 2960 |
| Observe | 194/256 | 5485 | 8570 | 15472 |
| Apply | 256/256 | 5501 | 8022 | 15496 |

Observe and Apply used 2,130,406 G25 vector XORs each with identical selected
checkpoints and native work. Applying the output changed 127 memory keys and
108 read vectors. There were 62 corrected readouts and no losses. All 128
identity trajectories matched the original. The admitted fixture files
(HEAD, manifest, ordered keys and two valid objects) total 9,555,537 apparent
bytes including 2,105,408 bytes of coefficients. No cache or latency claim
for a deployed model follows. Only synthetic software evidence is available.

### Explicit inventory

Run only on an authorized, immutable, operator-provisioned bundle. The
read-only binary takes a Tutor store, a binary array of 25,000 raw 32-byte
keys in unit order and independent pins on standard input (decimal version,
64 hexadecimal manifest characters, 64 hexadecimal catalog characters,
whitespace separated). Never put private inputs in Git, logs or artifacts.

~~~bash
cargo run --frozen -p sml-tutor --bin sml-g25-inventory -- "$STORE" "$KEYS" < "$PINS"
~~~

The index must pass all `Population::open` checks. The explicit inventory reads
each distinct object digest once, verifies the content and restores the dense
shape. Counts of missing, malformed and corrupt objects are by digest.
Exit 1 refuses invalid input or an incomplete scan. Exit 2 reports a complete
scan with fewer than 25,000 distinct usable objects. Exit 0 confirms distinct
payloads at scan time only. A complete scan can read 26,317,600,000 coefficient
bytes, plus metadata and at most one overflow byte per digest. Supply a
trusted, bounded store without links or special files. Neither raw bytes nor
lesson and certificate identifiers establish provenance or mastery.
The owner must independently validate the binding, origin, authorization,
exam and retention evidence for each selected unit before qualified use.

**Recherche validée, intégration en attente.** The owner of the private
generation still needs to provide those admissible inputs. A paired test
on held-out model tasks with real weights remains open.

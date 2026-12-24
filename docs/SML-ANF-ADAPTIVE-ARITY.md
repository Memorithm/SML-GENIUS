# ARITY-01 — Adaptive local ANF gate fan-in

Status: bounded native research candidate. No production model or language-quality claim.

## Why this search

The 16 two-input Boolean functions are exhaustive for that input count, not a
limit on Boolean computation. A gate with k Boolean inputs has 2^k truth rows.
It is wasteful to allocate every gate the same number of inputs or enumerate
all possible truth tables at larger k. The existing `LocalAnfGate` supports
dense GF(2) coefficient vectors through k=8; the existing A6-C1 constructive
learner searches jointly through k=4. `WideAnfGate` already executes sparse
higher-arity polynomials but is not a general wide-gate learner.

ARITY-01 builds on the actual native constructive residual path rather than
replacing SBG, POSIT, CCOS or the model reader. The original C1 interface is
unchanged. The new `anf_constructive::fit_validate_adaptive_arity` entry
fits exactly one nominated recurrent gate using existing native
`LocalAnfNetwork`, `LaneData`, `Trajectory` and `LocalAnfGate`.
There is no new runtime dependency, new format, physical access or
production checkpoint mutation.

## Frozen fitting and validation

1. Require declared candidate inputs (at most 16), reject any dependence on
   the target gate, duplicate input, malformed data or resource overflow.
2. Bound k to 1..8 and 2^k to the declared logical coefficient-bit cap.
   Preflight all subset counts and packed TRAIN truth-row probes:
   sum over k of C(n,k) * 2^k * packed TRAIN timesteps.
   Also cap packed DEV timesteps multiplied by the number of finalists plus
   the parent. These counters are not measured CPU time, total RAM or
   end-to-end computational cost.
3. Simulate TRAIN using the frozen network once. Fit majority truth tables
   from the XOR residual of the current baseline input. For every admitted
   k, exhaustively visit the source subsets, and keep the first minimum TRAIN
   error finalist in deterministic caller-supplied source order. Compile via
   the existing Möbius transform. No labels or future state enter the gate.
4. Only after all finalists are frozen, compare them against the unchanged
   parent using the actual native recurrent residual readout on DEV.
   Require a strict improvement, prefer lower arity on equal DEV error, and
   mutate only the nominated gate after all comparisons succeed. A budget
   refusal, invalid data, or no improvement leaves the parent unchanged.
5. The caller must enforce source-disjoint TRAIN/DEV/TEST when applicable.
   There is no TEST argument. This local contract does not certify external
   data provenance, independent acquired competencies, or production fitness.

## Qualification boundary

The synthetic fixtures use fixed SplitMix64 seeds and independent generated
TRAIN, DEV and TEST rows. The eight-input parity fixture exercises a complete
joint interaction with no useful lower-order marginal. The comparator limits
one recurrent site to at most two or four input bits under the same maximum
coefficient budget; it is **not** a matched deep network of binary gates.
The unary fixture checks that a larger admitted budget does not force
larger tables. Contradictory DEV checks rejection. Explicit resource caps and
dependency guards check unchanged parent.

A network of seven two-input XOR gates can compute eight-input parity with
28 logical truth-table bits, while a dense eight-input ANF table has 256
logical coefficient bits (eight active monomials for pure parity). Dense
`LocalAnfGate::evaluate_lanes` currently computes the full product table.
Therefore the result cannot establish an efficiency advantage over composed
binary gates, or a language-model accuracy improvement. A larger gate is
not intrinsically faster. Native latency, memory, full topology cost and
sparse execution require separate measurements.

Next: compare dense and sparse execution of the **same** ANF, including
prefix-sharing and a binary composition control, then test adaptive
composition and budget allocation across gates on task-level data. Keep
the original runtime path as the comparator and prove OFF/ON before
claiming model-level integration.

## Local receipt (24 December 2026)

Base `ddd31fe4813b1ffd9b88361703116bb0c80bc5cf`. Rust 1.89.0.
`cargo fmt --all -- --check`, `cargo clippy --locked --workspace --all-targets
-- -D warnings`, and `cargo test --locked --workspace` completed; 3,768
tests passed, zero failed, 21 ignored. The initial default-profile link
failed for local disk space, not a test assertion; the full gate was
rerun in a separate target with test/dev debug symbols disabled to fit.
No tests, examples, crate or warning checks were removed. Hosted CI remains
the independent default-profile gate.

On the same 4,096 reserved synthetic eight-input parity cases:

| One-site cap | Errors | Correct |
| --- | ---: | ---: |
| 2 inputs | 2,011 | 2,085 |
| 4 inputs | 2,016 | 2,080 |
| Adaptive, up to 8 | 0 | 4,096 |

All arms use the same coefficient budget ceiling of 256 logical bits; the
reference arms have a stricter fan-in ceiling and are not matched composed
circuits. TRAIN probes are 839,680, 255 distinct nonempty source subsets.
The adaptive gate has eight nonzero monomials. The unary case chooses
two logical coefficient bits and has zero errors on 2,048 reserved cases.
A contradictory DEV split refuses all finalists, and resource caps and
dependency rejection preserve the original network.

The later AL6 reader merge `0951258fa0a690c3097be64177a5b17e51c9271e`
changes no ANF source or this document. Local receipt applies to the tested
branch head; hosted CI/review must check its merge against the newer main.

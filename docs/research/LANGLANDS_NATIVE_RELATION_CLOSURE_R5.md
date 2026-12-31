# Langlands R5 — exact provenance closure beyond a fixed recurrence depth

At base ca6e618671454d54adde53576c7623438f8f5ab6, the real broad numerical
reader's relation algebra encodes supports in u128, refuses more than 128
graph edges, caps products at 65,536 and terms per cell at 64; it takes exactly
four reachability rounds without checking convergence. The latter can report
a partial reachable relation as if the operation completed. Source graph
construction, goal dependencies and binding have other legacy limits.

This separate opt-in alternative uses sorted variable-width exact edge
ordinals, inclusion-minimal alternative support sets, typed relational
composition and idempotent evidence-set union (never XOR). It checks the
actual fixed point rather than imposing a recurrence depth. Resource
limits are explicit caller-owned work/storage envelopes, and exhaustion
refuses the whole result; source graph incompleteness does the same.
Goal-source anchors remain separate. Existing path and production defaults
are unchanged. This design does not certify meaning or accept an answer.

Independent verification uses direct graph traversal, checks every reachable
quantity per source anchor, every reported support path and the absence of
a removable edge, and refuses on an explicit examiner step budget.
It does not independently enumerate all alternative minimum supports of
arbitrarily large graphs, nor certify the input graph's semantic truth.
An exact transformation can propagate an inaccurate input.

## Full actual native input measurement (development, not accuracy)

Same entire 7,473 GSM8K TRAIN source-only roster and native pipeline as R3.
No labels, fitting, benchmark TEST or adaptation. Native source graph present
7,112 rows. Maximum 124 edges and 72 vertices in this stock: the u128 cap is a
real structural limit but is **not the cause** of the observed missing
dependencies in this corpus.

A separate actual native-dependency harness compared the old relation algebra
to the staged fixed-point candidate with an independent BFS verifier. Primary
product budget 65,536 (same maximum as the old comparator, not equal executed
work). Caller-authorized extension to 1,000,000 products on explicit resource
refusal only; 20,000 terms, 300,000 evidence ordinals per intermediate relation,
same output term/ordinal bounds and context budget derived from observed graph
size. All source graph rows reported; no data or model weights published.

- Old report complete and new fixed point: 7,110. Exact canonical support
  relation matches 7,065; 45 differences (33 support alternatives only).
- **12 old supposedly-complete rows had 27 missing context-quantity pairs.**
  All 27 recovered in the primary matched product envelope. No old reachable
  pair lost; every old support is equal to or contains a new minimum support.
- One old exhausted row yields 48 verified reachable pairs after the explicit
  widened envelope. Another remains refused in both arms. Primary fixed
  point 7,108, four resource-refused rows tried the wider envelope, three
  completed, final fixed point 7,111/7,112.
- Independent traversal and per-edge removal verified 18,432 reachable
  context-quantity pairs and 65,185 minimal supports. This verifies graph
  reachability and support minimality, not correctness of entities.
- Actual products: old 342,782; primary candidate 701,997; widened work
  844,976. Additional cost recorded rather than hidden.
- Goal-dependencies exhausted in 72 rows, goal binding in two rows; these
  separate bottlenecks are still unchanged.

All 7,474 output records in order, aggregate digest SHA256
b3c7045f0dd1fbe45c0ae013894b20222e28a61880f3279c30330640d0076c23,
3,276,015 bytes; entire native-dependency diagnostic 7.02s.
Harness source SHA10461abf20f6b1e0b0be0e9bd5ea77d84f38f64125d46f43cbc11055e201d2a2,
binary bf76643a0fd7596c80f5dd6b3e9fb79ffb6bc8f1bf9742e23d0dd1eba4130b8e.

## Actual opt-in A5 entry

```
sml-tutor-a5 --numeric-relation-closure DEV SHA MAX_FILE_BYTES MAX_ROWS MAX_SOURCE_BYTES MATCHED_PRODUCTS EXTENDED_PRODUCTS TERMS_PER_RELATION EVIDENCE_IDS_PER_RELATION OUTPUT_CONTEXTS OUTPUT_SUPPORTS OUTPUT_EVIDENCE_IDS EXAMINER_STEPS
```

All limits are explicit. Source digests, graph counts, refusal, old and new
candidate support digests, independent examiner receipt and full denominator
are exported; source text, answers, and raw corpus are not. Exact supports
can be inspected through the Rust API under the caller's retained source.
Actual A5 requalification and the mandatory full workspace gate remain
required before publication. No recognized benchmark accuracy gain is claimed;
this is a measurable structural correction of the acquisition/propagation
organ.

### Native A5 integration qualification

Actual Rust 1.89 native targeted tests: R2 document closure 8/8,
R3 source custody 5/5, R5 relation closure and independent examination 2/2;
separate real native-dependency property controls 3/3. No dropped assertions.

Frozen actual A5 executable SHA256
4f261f13c7286a3efc75c0be043f7f06fea983c537a3f9aae9abc998c0ad54af,
same pinned source roster; actual command budgets:
```
sml-tutor-a5 --numeric-relation-closure ROSTER 64d112cb44186dc338e955a29be7988ffc41b77b579877464eea2429a7c80898 1961408 7473 989 65536 1000000 20000 300000 124 20000 300000 100000000
```
The context envelope 124 is the observed maximum edge count for these
documents, not a model representation limit. Examiner used 12,429,860
actual steps across the full corpus. All 7,473 source row ordinals and
both original source digests independently matched, and every eligible
row's old and new exact canonical support digest, closure/refusal,
per-row dependency count and verified support count matched the earlier
native-dependency harness. 7,111 verified graphs, one refused graph,
361 absent graphs; all accounted for. Output 6,092,727 bytes SHA256
cf2a181b4fda21552f3f8b02749d6c3701b20f125a0f403edb26503ff82dece4.
Thus the structural result is reproduced by the actual A5 entry point,
without any new answer, training, or production admission.

# Langlands: native document custody and reduced goal projection (R2)

**Baseline:** SML-GENIUS `ca6e618671454d54adde53576c7623438f8f5ab6` (R1 merged).
**Source research:** Memorithm/Langlands `9924a353b78b2920c20fdf585ae0e302d6206451`, especially
`ForMathlib/Combinatorics/Setoid.lean:3–16` (determination of one observation by another),
`ForMathlib/Elimination/SameSmallRelations.lean:14–15` (relational conservation), and
`AbcConjecture/Foundations/HadamardValuedLattices/PositivePrimitiveCalculus/NormalForm.lean:60–72`
(join witnesses must be shared, not selected independently). The references motivate
the separation below; this is not a port or formal Lean proof of the Rust implementation.

The old transfer witness checks a complete passage and then produces a much smaller
goal-specific polynomial. Two distinct states can yield the same result, especially
when movements cancel within a sum. The entire ordered, source-linked inventory must
survive separately from the computation. The native closed EN/FR grammar is unchanged.
This research mode does not certify general language meaning or change model decisions.

## Native path

- `transfer/check.rs::reference_plan`: extract the same independently rebound plan and
  certificate from the existing goal reference. The old reference still returns its
  original reduced terms and value. No extra learner or supplied answer enters it.
- `transfer/document.rs::read_document`: full source byte custody (borrowed text, hashes,
  exact spans) and typed ordered occurrence records. Preserve metadata, outside-support
  and cancelling events. Build each account history with signed quantities, global
  transfer ordinal, observed anchors, exact initial and subsequent balances when known,
  and a minimum feasible opening when unknown. Replay reads the goal from these
  histories and checks agreement with the previous exact goal reference.
- `compare_documents`: read both sources independently. An equal number or identical
  reduced polynomial cannot establish full conservation. Changed direction, order,
  quantity, metadata or identity remains observable. A changed verb or perspective
  can preserve inventory only: selling and giving are not proved synonymous.
  Same closed facts is not full semantic equivalence, nor an admission decision.
- `sml-tutor-a5 --numeric-document-closure DEV DEV_SHA MAX_BYTES MAX_ROWS`: explicit
  offline diagnostic over a pinned DEV pair roster. The caller must enforce data rights
  and provenance. Output contains row ordinals, refusal/comparison, complete denominator
  and aggregate counts, not source text. For a local detailed trace, the Rust
  `read_document` API returns all records and original source references; the caller
  retains the exact source. No source or trace is published by this implementation.
  All previous reader switches and default paths are unchanged.

Each JSONL row contains `before_question`, `before_passage`, `after_question`,
`after_passage`. The loader accepts no answers, silently dropped rows or unknown fields.
The inherited closed grammar and its row/source bounds still apply; out-of-fragment
inputs refuse, not become zero. An ordinal is a global transfer rank; the underlying
reference rejects unresolved alternative time cuts. The comparison conservatively
aligns source occurrences by row order, not an inferred reordering. No support for
cross-script identity resolution, general coreference, open-domain semantics or
noninventory operations is claimed.

## Qualification

The regression tests exercise the actual existing witness and A5 entry point, including
the case where two reciprocal transfers disappear from a joint total while changing
intermediate balances. They also cover reversing direction without changing a total,
commercial verbs, exact repeated-valued spans, unknown/closed accounts, source
metadata, global time, unsupported data, and pinned-roster accounting.

These are functional controls, not evidence of increased SML-GENIUS accuracy. Before
any promotion, measure raw and admitted coverage on independent legally admissible
data, independently annotated facts and held-out comparisons, then a frozen full
recognized benchmark protocol with no TEST feedback to training or selection.

### Real-corpus coverage (not a benchmark accuracy score)

On the complete official **GSM8K training partition**, used here only as an
unfitted development coverage diagnostic, the result was negative:
**0 / 7,473 complete documents were admitted** by the closed witness.
No answers were supplied to the candidate, no TEST split was fetched, no
parameters were fitted, and no gain is claimed.

- Source: [OpenAI grade-school-math train.jsonl](https://github.com/openai/grade-school-math/blob/3101c7d5072418e28b9008a6636bde82a006892c/grade_school_math/data/train.jsonl),
  MIT licensed [repository](https://github.com/openai/grade-school-math/blob/3101c7d5072418e28b9008a6636bde82a006892c/LICENSE).
- Exact source SHA-256 `17f347dc51477c50d4efb83959dbb7c56297aba886e5544ee2aaed3024813465`, 4,166,206 bytes.
- Extract only the question field. Split at the last punctuation followed by
  whitespace matching the regular expression `[.!?]\s+`, if the trimmed text
  ends with `?`. Preserve the prefix through that punctuation as passage and
  strip the succeeding question. Otherwise retain the whole question and empty
  passage. Every row appears once as an identical before/after pair.
  7,112 segmented, 361 unsegmented. No paraphrases or repairs.
- Pair-roster SHA-256 `66545473c36a1f53f1eb61d9963616ac3e913af558b44356dcc6c950bee03c30`,
  4,102,168 bytes. Generated UTF-8 compact JSONL with keys in the CLI schema
  order, non-ASCII retained, one LF per row. The original source remains private
  to the evaluation workspace, not bundled into this patch.
- Frozen native executable SHA-256 `228ee6b8f827258ab22e9cc7dea102f0d543a43da9bb4b9aea82a60e315b196e`;
  command: `sml-tutor-a5 --numeric-document-closure PAIRED_JSONL 66545473c36a1f53f1eb61d9963616ac3e913af558b44356dcc6c950bee03c30 4102168 7473`.
- Complete returned denominator 7,473; refusals: Unsupported 6,982,
  Source 361, Ambiguous 92, Dimension 38. Zero comparison accepted, no score.
  This result reflects the closed grammar and the disclosed conservative
  question/passage split, not overall SML-GENIUS capability.

**Decision:** retain the mechanism as an opt-in safety/trace control only.
A practical extension must attach explicit unresolved obligations and retained
source spans to the existing more general reader, rather than pretending the
closed transfer grammar handles grade-school mathematics. The old independent
witness remains the certification boundary wherever it applies.

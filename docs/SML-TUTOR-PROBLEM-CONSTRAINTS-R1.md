# Numeric problem construction R1: affine goal certificates

Destination: `sml_tutor::episodic::operations::extended::ir::characterization::problem`,
checked against the preserved B16 reader at revision
`2837b5385d6f650c499d1ec24d39abd29dcaa547`. The diagnostic executable is
`cargo run --locked -p sml-tutor --example numeric_problem_probe`. It accepts
one JSON object per line with question, passage and independently supplied problem.
No corpus, private trace, learned weights, model default or production release
is included.

The ordinary numeric IR already evaluates a directed expression graph. This
stage introduces a distinct mathematical object, a bounded system of affine
constraints over identified variables, each with a dimension and domain.
Relations have source byte ranges. Evidence ranges are checked for structure,
not for correspondence between text and proposed mathematical semantics.
A relation may combine variables of one canonical dimension with dimensionless
rational coefficients; cross-dimension units and nonlinear relations are not
yet handled. Source normalization and semantic verification precede future
admission. Unknown variables are not protected by a forced answer fallback.

The solver performs reduced row-echelon elimination on exact bounded rational
arithmetic and tracks each resulting row as a combination of original rows.
A candidate is accepted at this diagnostic boundary only if:

* The full system is consistent; the requested variable has a pivot independent
  of all remaining free variables.
* A satisfying assignment meets declared domains. Free variables are zero in
  the particular witness; when that choice violates a domain we abstain.
  This is not a complete integer solver.
* A separate substitution-only verifier independently checks the assignment
  and verifies that the weighted sum of original equations yields precisely
  the target variable and its claimed value, without mixing dimensions.
* The exact question, passage and serialized problem identities match the
  certificate. Byte identity is not evidence that the proposition is true.

Bounds: 32 variables, 64 relations, 16 source ranges per relation, bounded
exact rational arithmetic, fixed request size, no external solver. Source
ranges, equation order, variable identity, values and multipliers are explicit.
The same input and order give deterministic certificates. This lane is a
reference CPU solver, not native ANF execution or a proof of natural language
understanding. A mathematically correct certificate for the wrong premise
does not authorize an answer.

## Next experimental gates

1. A semantic graph constructor learns explicit and implicit quantities,
   co-reference, owners, unit and time relations, and the query target before
   selecting a formalism. Compare a forward extractor, a backward goal
   decomposer and a bidirectional relation graph under the same evidence.
2. Independently validate the binding against the original text, including
   omitted information, reversed relations, uncertain quantities and ambiguity.
   Keep the full prior prediction as comparator only, not a proof.
3. Extend the algebraic contract with typed multiplicative/rate relations,
   rational and integer domains, and select the formalism on actual input. Lower
   admitted expression calculations into the existing typed IR and native ANF
   path. Cross-check the arithmetic and keep the semantic proof separate.
4. Use paired real development and separate prospective source families,
   compare all acquired answers, wrong outputs, refusals, coverage, cost and
   source support. A diagnostic manually supplied problem is not a model score.

Rollback: omit the diagnostic entry point. The ordinary reader and B16 modes
retain their original behavior. No dependencies were added.

## R2 numeric provenance (still an opt-in diagnostic)

The diagnostic probe also accepts a `grounded_problem` instead of `problem`.
`characterization::grounded_problem` builds affine relations from structural
0/±1, whole source-number spans, small explicit mathematical word primitives,
percent markers, exact unit ratios, unit measures and adjacent count nouns.
It reuses the established rational and unit normalization table. The terms
carry span identities; a caller cannot pass a separate numeric value alongside
a source span. Scope is intentionally limited, including exact affine relations
with a single canonical dimension. Unit quantities are rendered in canonical
base units (not the user's requested display unit). Explicit words and
conversions remain a proposed interpretation.

The certificate binds the original source bytes and the complete provenance
hypothesis, then verifies the compiled affine problem separately. Mutated
numeric substrings, forged payloads, incompatible dimensions and reuse of a
certificate for an alternative equal-valued source occurrence are rejected.
Two equally valued source occurrences can still produce different hypotheses
and both be arithmetically consistent. Reversing a legitimate unit ratio can
also give a different, valid calculation. Those are deliberately retained
negative controls for the planned independent semantic verifier, not claims
of end-to-end semantic correctness.

No reader default, deployed checkpoint, external solver or new dependency is
changed. The next gate is a learner that constructs proposals from text and a
separate verifier that validates the relations and requested target.

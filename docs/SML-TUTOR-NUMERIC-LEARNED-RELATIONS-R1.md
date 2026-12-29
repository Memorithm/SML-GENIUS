# Numerical reader — learned source relations (research R1)

## Scope and entry point

This is an isolated source-evidence research path, not a production reader or
semantic certificate. It changes no legacy/default answer admission, model
weights, training bank, persistent memory, or generation path.

The entry point is the native `sml-tutor` example
`learned_numeric_span_probe`:

- default: learn ordered evidence spans from TRAIN annotations and propose
  spans from independent source-only document parts;
- `--relations`: construct exact-rational affine relation hypotheses from the
  learned span proposals;
- `--joint`: additionally train a joint ordering model on a second set of
  TRAIN documents with exact relation-tuple annotations. Rank candidates on
  document parts supplied without labels.

The JSONL interface requires explicit document and question/passage
identities. It rejects duplicate parts, overlap between the three document
splits, unknown fields, invalid evidence, and incompatible annotation
fields. It has no answer-label field. This repository does not ship the
private experiment inputs or learned weights.

## Contract

1. **Source lattice:** UTF-8 byte intervals are exact and source-local.
   Maximum eight consecutive tokens per span; bounded document, total
   candidate, annotation and vocabulary sizes. No irreversible collapse of
   different ordered roles into an XOR signature.
2. **Span preferences:** four separately learned fields (left role, right
   role, factor, offset), deterministic pairwise updates over Boolean
   lexical/context indicators. Fit receives explicit source annotations.
   Inference receives only raw text. Source occurrences are not independently
   verified entity identities. Unrepresentable fit anchors are counted.
3. **Relation hypotheses:** preserve ordered roles and exact rational
   coefficient evidence. Bounded same-sentence combinations, no assumption
   that a shared numeric value proves identity. A truncated sign, comparative
   suffix or ambiguous multiplier does not certify a scalar. Explicit
   budget-exhausted and unresolved-cue counters.
4. **Joint ordering:** actual generated tuples are the training candidates;
   annotations provide partial exact-match supervision. Other candidates are
   unqualified, not proven false. Keep the same scored candidate pool and
   compare a deterministic prior with a learned ordering. Both lists are
   capped per source part, and all results are non-admissible.

The path is a proposal source for a future Compose-to-Witness interface.
Witness must verify semantic roles and provenance independently, including
reference resolution, units, scope, time, ambiguity and dependency closure.
A rational relation plus a high learned score is not sufficient. Neither
this parser nor the ordering model may validate its own output.

## Observed qualification (private TRAIN-derived diagnostic)

The prototype was ported to Rust rather than silently replacing the method.
The span learner was fitted on 48 manually annotated TRAIN documents,
then the native source-only path reproduced all 6,720 ordered proposals and
scores on 70 further internal TRAIN documents. A single fit anchor was
outside the lattice. This is native parity, not a new held-out score.

The initial native relation composer matched all 20,164 prior diagnostic
tuples. Source-local ambiguity guards then retained 19,783, including all
64 previously retrievable exact annotated tuples across 126 nonambiguous
relations. Four source parts exhausted the composition budget; exhaustion
remained explicit.

The joint model fits on the first 46 of those source-only documents using
partial relation annotations; the last 24 document identities are held
apart. In the guarded candidate pool, 6,775 hypotheses are scored. The
native ordering reproduces 592/592 retained prior/reference records, including
scores. Among 50 nonambiguous annotation targets, the deterministic prior
recovers 7 with the top four per source part, and the learned ranker 16
(+11/-2 paired, 100 retained hypotheses each). The previously unguarded
learned ranker recovered 13; the guarded version retains those 13 and adds
3 on this same diagnostic cohort. This is a retrospective safety
comparison, not a fresh independent test and not a semantic proof.

The proposal ranking is **not promoted**: it loses some prior targets, still
ranks unqualified interpretations, and has no independent proof of language
understanding. No historical benchmark examples or expected numerical
answers were supplied to the learner. The 1,422 historical questions are
sealed from training and tuning. The 359 acquired individual historical
successes remain protected; no new historical success is claimed here.

## Reproducibility and next gate

Run Rust formatting, tests of the source lattice, budget and split refusals,
exact rational candidate construction, and actual native CLI replay on
authorized caller-supplied annotations. Qualification of the reader itself
requires a separately implemented Witness, a matched-budget full TRAIN
diagnostic, then a frozen historical evaluation only under the existing
admission contract. Default behavior must remain unchanged, and any
promotion must preserve all individually acquired successes and avoid new
incorrect admissions.

FR : apprendre à repérer et ordonner des hypothèses ne prouve pas qu'on a
compris l'énoncé. Les scores ci-dessus concernent uniquement des relations
annotées, et ne justifient aucune admission ni progression du score global.

## Independent local Witness (diagnostic mode)

The additional `--witness` mode rereads the source part using a separate
closed grammar. It has no access to the learned scores or proposal scalar
parser. It binds ordered named referents, an explicit shared item or age
dimension, exact coefficient spans, and the difference between a local
assertion and a conditional premise. Unparsed clauses remain unknown. A
conflicting ordered tuple is a binding mismatch, not a proof of logical
negation. A local certificate cannot admit an answer, and does not resolve
references or closure in the rest of the document.

On the same final 24-document internal diagnostic cohort, the independent
reader found five local relations in four source parts, leaving 75
sentences unread. Each candidate list recovered all five exact annotated
local certificates; 0 additional answer admissions. The 48 ranked source-part
outputs remained exactly the prior outputs when the Witness fields were
removed. The low coverage is explicit and motivates extending faithful
source reading, not relaxing verification.

## Compositional subset and scoped local relations (R88–R89)

The independent local witness now distinguishes proportional subset counts
from portions of a measure. The exact rational cue, denominator and
predicate have separate source locations. Explicit coordination is parsed
only if every conjunct independently closes; mismatched or incomplete
conjuncts are not silently discarded. A retained introductory frame or
unresolved event attachment receives a separate source span and requires
contextual resolution. Demonstratives must not be interpreted as bound
entities. Local certificates are still diagnostic, never admission.

A matched source-only diagnostic used 3,990 TRAIN documents (7,980 source
parts), excluding 94 fit documents and 10 safety exclusions. This is
internal TRAIN evidence, not an independent TEST or a reader answer score.
The historical 1,422 questions were not used for learning or tuning.

| Measurement | R88 | R89 after manual audit |
| --- | ---: | ---: |
| Local relation records | 135 | 183 |
| Locally eligible records | 124 | 152 |
| Context still required | 11 | 31 |
| Exact earlier certificate identities retained | — | 135/135 |
| Exact earlier eligible tuple identities retained | — | 124/124 |
| Learned top-12 local matches | 97 | 102 |
| Unread clauses | 13,994 | 13,963 |

All earlier top-1, top-4 and top-12 relation-match identities were retained
in both rankers. At equal candidate and scoring budgets (515,937 scored
hypotheses; 26,866,076 terms per ranker; 26,897 retained candidates each),
R89's top-12 prior recovers 100 of the local eligible relations; the
learned ordering recovers 102 (+5/-3). The different ordering is not
promoted. Manual inspection of the 48 new local records identified an
unresolved demonstrative and an attachment boundary error; the final
counts above follow their repair, not the initial optimistic count.
There is no full-document comprehension certificate, no numerical answer
admission and no demonstrated benchmark score increase. The next gate is
source-linked entity/dependency closure and independently checked affine
program construction.

FR : les 28 nouveaux tuples localement éligibles ne sont pas 28 problèmes
résolus. L'amélioration mesurée porte sur la conservation des relations
et la compréhension locale ; les ambiguïtés et les dépendances restent
à fermer avant toute réponse.

## Goal closure and source-parametric programs (R90–R95)

The optional `local_affine_closure_probe` processes the whole question and
passage, including independently parsed explicit conditional premises. It
constructs exact affine constraints for a bounded, named same-item/action
fragment; a multi-owner total or directed difference becomes a separate
source-bound goal row. Unread clauses, unresolved references, mixed frames
and unsupported goals are explicit refusals, not negative facts.

On the same 3,990 source-only internal TRAIN documents, R90 produced two
complete conditional-on-binding mathematical proofs. R92's explicit
conditional premise support retained both exact problem/certificate records
and added five. These seven documents were read end to end and the
equation certificates were replayed with independent exact rational
arithmetic. The principal bottleneck persists: 3,917 goals are unsupported,
64 passages are unread, and two further documents require context or
have incompatible frames. Seven local-fragment proofs are not seven new
benchmark successes.

R95 emits a bounded source-parametric arithmetic DAG for all seven
systems. The numeric coefficients are reconstructed from exact word,
number, ratio or percentage cue occurrences; no source-dependent
coefficient is installed as a literal. The generated elimination
program uses 34–87 nodes in this panel. The mathematical verifier checks
the complete equation system, feasibility, source-row formula identities,
every arithmetic node, and the prescribed elimination trace including
the target root. An equal-value leaf or a different equal-valued source
occurrence cannot replace the proved program. Changed inputs require a
new source binding and proof. A separate exact rational implementation
replayed all seven source programs including provenance and dependency
trace. All remain non-admissible and are not an evaluated production
reader path.

Constructed counterfactual controls deliberately distinguish two different
goals with identical answers on the original passage: perturbing one source
quantity separates the requested stock from the lead between two stocks.
A changed passage, opposite goal or missing question cannot reuse the
original certificate. These are synthetic falsification controls, not
additional real-document gains.

### Learning to locate the goal

On a prospective source-only 48-fit/24-held internal TRAIN cohort, four
explicit goal roles were annotated: interrogative operator, item or unit,
referent mention, and predicate. The span learner was fitted separately
from relation learning. The 24 held questions contain 88 annotated spans.
At the same candidate cap (1,152 retained proposals per ranker), the
generic cue-distance prior retrieves 32 spans in the top 12 per role,
and the learned ordering 84 (+52/0 paired); the learned top-1 retrieves 59
and all annotated spans are present in the top 12 on 20/24 questions.
These are retrieval results, not resolved reference identities or proofs.

A separate prospectively selected 24-question cohort (84 explicit spans,
same 48 fit questions) tested additional goal-position binary features.
The generic learned ordering retrieves 60/71/78 at caps 1/4/12; the
goal-profile ordering retrieves 54/75/81, respectively, with paired losses
11/4/1 relative to the generic learner. The profile is **not promoted**:
higher candidate coverage does not compensate for degraded first choices.
The generic learner retains its existing exact replay. Neither learner
certifies absent roles, chooses a final mathematical interpretation, or
enters the default reader.

FR : les sept programmes affines sont des diagnostics sur des documents
d'apprentissage et non des réponses historiques nouvellement réussies.
Les ancrages appris restent des propositions ; la compréhension doit
encore satisfaire une vérification sémantique indépendante. Le seuil
historique de non-régression reste individuel et le jeu de 1 422 énoncés
reste scellé hors apprentissage et réglage.

## Typed goals, independent frames and assembly diagnostics (R96–R103)

R96 trains 19 bounded sparse Boolean ANF experts on 96 internal TRAIN
question-type annotations: ten requested-dimension classes and nine
operation classes. The exact same representation and a lexical prior
are compared on 36 new source-only questions. Joint correct/wrong/unknown
counts are 20/14/2 for the prior and 19/7/10 for the learned experts.
The learned model trades coverage for fewer errors and is **not promoted**.
The feature mask has four unavoidable fit conflicts (three dimension,
one operation). R97's matched 32-bit target-scope replacement profile
separates all four on these fit questions, but on a different 36-question
panel joint results are 25/6/5 for the original learned model versus
24/6/6 for the scoped one. Separating a fit collision does not establish
generalization. The scoped profile is also not promoted.

R98 preserves completely read independent source frames using exact
owner, item and action/tense keys rather than silently dropping
distractors. The seven R95 source-program records remain exactly the
same on 3,990 internal TRAIN documents; no additional complete solution.
One incompatible-frame refusal becomes an explicitly underdetermined
system. R99 builds exact subset count chains with explicit denominators
and present-tense membership, including a source-dependent fraction
program. Constructed positive and adversarial controls pass. On real
source-only TRAIN, 41 goals reach this fragment, but every passage still
has an unread clause, so there is no real-document proof from this path.
R100 retains the exact first-failure clause: 40 unread and one
context-required. Nothing is discarded to obtain a complete proof.

R101 separates source fact-span learning from goal-span learning. It
fits on 48 manually annotated TRAIN clauses, including the 41 failed
clauses above, and evaluates on 24 new source clauses. At equal caps,
generic prior versus learned retrieval is 10→69, 43→109 and 69→124 of
133 annotated fact anchors at caps 1/4/12; at cap 12, 17/24 clauses have
all annotated anchors somewhere in the retained proposals (8/24 prior).
This is retrieval, not role binding, context resolution or admission.

R102 uses the previously frozen R93 ranker to lazily join source goal
slots under a fixed 512-expansion budget per question. On the original
24-question internal diagnostic cohort, 20/24 have all annotated
anchors in the top-12 role lists. The simple rank-sum join retrieves
9/24 exact annotated frames in the top 12; the typed join retrieves
11/24 (+3/-1), with the same expansions and up to 12 retained frames.
All expansion budgets are exhausted, and the typed join does not recover
all reference frames. This is a retrospective candidate-assembly check,
not a new independent test. R103 adds an independent closed-goal review:
zero of those 24 open questions are in its closed fragment. On the
seven separately verified R95 source questions, all seven reviewed
anchor sets are present; the rank-sum join retrieves five reviewed
frames and the typed join six at the top-12 cap. A reviewed goal alone
does not certify a full passage or authorize an answer.

FR : les experts ANF, les rôles appris et la composition des cadres
restent des proposants expérimentaux. La preuve locale et les programmes
de source sont conservés sans relâcher les règles d'admission. Ni ces
résultats de TRAIN ni les contrôles construits ne constituent une
nouvelle réussite historique sur les 1 422 énoncés scellés.

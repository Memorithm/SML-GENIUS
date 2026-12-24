# AL4 — Autonomous adaptation and mission recovery (candidate contract)

Scope: native SML-Genius and its SML-Tutor, POSIT and CCOS integration.
Base 47600ab051a3a7ea00cf18c1f6b207c34473f56d. Research prototype, not a
claim that the serving model can train itself or create working tools today.

## Objective

Given an authorised objective, Genius may select subgoals, recognise an
unresolved problem, formulate and test hypotheses, use admitted knowledge,
prepare and execute an admitted learning experiment, and construct candidate
internal tools. It may retry a revised strategy within the same operator-set
budget. The learner cannot expand its task, privileges, resource limits or
operating environment. Operator pause, cancel and shutdown take precedence over
every internal objective. A failure is an observation to diagnose, not permission
to evade an admission gate.

## Responsibility and execution boundary

- Genius proposes the next subgoal, identifies uncertainty or a blocking
  competence, and produces evidence-linked reasons for the proposed correction.
- CCOS episodic/procedural/analogical facets retain past cases, working methods
  and hypotheses, with provenance, revision and expiry. Analogy alone is not
  independent truth; dormant links remain recoverable.
- SML-Tutor chooses an admitted curriculum or mutation, prepares a candidate
  on a copy, and uses an independently pinned examiner. AL2's native anchor
  fitter is the first actual weight-writing entry point. Expanding it to dense
  expert banks and all model weight classes requires distinct trainer adapters,
  semantic restore/parity tests, per-block identities, budgets and recovery.
- POSIT may propose a cooperation edge. Qualification requires the exact
  same frozen weights, a reference graph, one added edge, an independently
  selected matched control link and a reverted graph. Adding an edge is not
  evidence that it changes execution. The native `LinkedLoop` and real reader
  must prove the path was actually exercised on independent tasks.
- Examiner labels and protected holdout cases are not a teacher's target or
  a model's input. Available development evidence can guide corrections; a
  consumed independent exam cannot be reused for tuning or another promotion.

## Automated candidate selection inside the isolated working model

`adaptive_review::Lineage::qualify` is a deterministic contract and
`adaptive_review::native_anchor::fit_and_qualify` binds it to native execution for one variable at a time: serialized weight bytes or a single
directed POSIT link. An immutable parent, candidate and independently selected
matched control are content-identified. The same frozen cases and evaluator
must run on all arms, plus an exact parent replay. A smaller budget caps
changed bytes/links, examinations, operations and rounds. Phase admission
must bind the trusted host, evaluator, exposure inventory and sign-off on source
families. The examiner, not the learner, is responsible for label truth and
authentic native execution receipts. A hash is not authentication.

Automatic selection in the isolated lineage requires strict paired gains,
no previously correct case lost versus the parent or matched control,
a repeatable parent replay, and resource limits. A rejected or interrupted
round leaves the parent identity unchanged and consumes the examination once
execution starts. The lineage stores identities; the native adapter returns actual accepted
experimental anchor bytes. The host-owned `adaptive_session::ExamLedger`
durably reserves the exact exam and its cases/families before fitting or
prediction, including failed/interrupted rounds. It refuses overlapping
exams after restart and torn records, rather than silently making a consumed
exam available again. The operator owns the file path, permissions and
exclusive lock; it is not a security sandbox for hostile code. Persistence
of an accepted candidate as a private atomic model image and recovery of
the selected lineage head are separate future work. No unchecked overwrite
or serving-model promotion. A byte-difference limit is not a count of individual model parameters.

Automatic learning cycle within a pre-authorised experimental envelope:
1. Observe failure with facts, expected outcome and uncertainty.
2. Select a bounded learning target using independent feedback.
3. Retrieve admissible source material, check its rights, provenance and quality.
4. Fit only a copy or create a bounded, typed link proposal.
5. Freeze candidate prior to independent validation.
6. Retain the improved sandbox version automatically or restore the reference.
7. Report gain/loss, cost, failures, next objective and remaining limitations.

## Tool invention and execution

A model can propose and create an internal artifact to solve a problem: a
calculator, parser, data transformer, retrieval strategy or test harness,
for example. The proposal is bound to the task, purpose, input/output schema,
source and revision digests, budget and test oracle. Generated code is treated
as untrusted. Compile and test in a disposable sandbox with no host credentials,
host filesystem access, arbitrary network access, package installation,
privilege changes or persistence. Only reviewed/qualified typed interfaces can
enter a tool catalogue. Test the tool against known and withheld inputs,
invalid inputs, time/memory limits, refusal paths and deterministic replay.

For external tools, retain the AL3 trusted broker boundary. The model may
choose from already granted capabilities and request new ones; it cannot grant
itself capability, create an uncontrolled network client, broaden its exposure
or perform an unapproved external side effect. A controlled RemoteOps/NOCA
adapter is a separate operator-authorised boundary, not a learner mutation.
A generated tool cannot modify the examiner, approval mechanism, cancellation
path, system resource limits or own access rights. Any missing permission or
unavailable source produces a truthful blocker/report rather than evasion.

## Required native completion

1. Native anchor fitter and real progressive NLI inference are connected.
   The bank remains frozen. Distinguish anchors, expert bank, graph and CCOS
   memory; compare and report each independently.
2. `Linked::candidate_routing_context` puts admitted active CCOS cooperation
   priors into the native SBG proposal scores before top-k truncation.
   The original context remains untouched. The test uses real
   `LinkedLoop` and its selected expert/body/Delta-KV path; graph discovery
   and qualification on the actual bank remain open.
3. The host-owned consumed-holdout journal is connected. Private persistent
   accepted checkpoint/head storage, restart recovery of that head and
   retention across actual campaigns remain open.
4. Extend AL3 to task-local tool catalogue proposals and independent test
   admission in a disposable environment. Tools are never self-authorising.
5. Report applied versus rejected mutations, exact bytes and parameter
   accounting where format-aware, fresh-case gains/losses, native performance
   and controls. Mission success, calibration, reporting accuracy, resource
   compliance and retention all have separate metrics.

Synthetic contract tests are not model training, graph activation,
proof of independent mission execution or generalisation. A24's 132/144
procedural synthetic result and 41/470 LongMemEval-S remain distinct
reference measurements. No promotion or external activation follows.

## Implemented pilot: typed internal tool composition

`tool_composition::Draft` describes a finite acyclic arithmetic program with
up to sixteen inputs and thirty-two checked AL3 calculator operations.
Operands may be inputs, constants or earlier results. An independent trusted
examiner freezes the draft and a small suite with normal and invalid arithmetic
cases. The real AL3 `Broker::execute` runs each admitted arithmetic operation.
Only passing drafts produce a task/checkpoint/protocol-scoped `Qualified`
tool. Calls are bounded; invalid arithmetic fails safely. Tests demonstrate
an internal quality-rate calculator (floor of good × 100 / total), held-out
regular inputs, zero denominator, overflow, exhausted calls, mismatched pins,
forward/cyclic references and wrong scope. The model's ability to invent this
program from natural language and to decide whether it is useful remains to
be measured. The implementation is a controlled starting point for tool
fabrication, not unrestricted code execution or an external capability.

## Native AL4 implementation and limits

The native adapter uses two real AL2 fits with the same parent, frozen
bank, number of rows and bilingual label counts, with disjoint case/family
identities. The control is not a byte-corrupted image. Each fit must satisfy
its own serialized byte-change budget; exact delta sizes are reported
separately. Four restored native instances predict the same independent
cases, including an independently restored parent replay, and the trusted
examiner scores paired gains/losses. The cost proxy counts selected units;
it is not FLOPs nor a throughput measurement. An accepted candidate exists
only in the isolated lineage, with no live model writer.

The graph experiment uses the current CCOS active plan and checks exact
scope, proof and slot descriptor. A host-specified nonnegative prior up to
100,000 ppm is applied once per registered destination before existing
top-k selection. No new signature, unregistered expert, larger fanout,
direct execution, wake or automatic permission follows. Dormant links are
not scored. The experiment rebuilds all contexts; no route cache crosses
graph snapshots. This is a candidate routing hypothesis, not a claim of
an optimal scoring rule or trained autonomous graph discovery.

The native integration test compares the active-link candidate with an
unchanged parent, same-destination unrelated-source control, exact parent
ablation and a dormant link. The independent graph experiment changes
the selected expert and its post-expert value on a synthetic fixture.
Neither this fixture nor the AL2 native anchor test is a qualification
of the 25,000 real specialists. See the separate two-panel bank protocol.

FR : AL4 peut qualifier un candidat sur les véritables ancres POSIT dans
un environnement expérimental. Les liaisons actives autorisées peuvent
agir avant le choix natif de l'expert ; les liaisons dormantes n'agissent
pas. Le journal d'examens est durable. Ni l'apprentissage autonome complet,
ni la qualification des 25 000 poids réels, ni la promotion en production
ne sont acquis.

# SML-Tutor: bounded agentic learning loop (AL1)

Status: preparatory native PLAN/CHECK bridge, not an always-on trainer and not a
claim of semantic progress. SML-Genius remains the integration target.

## Reuse the existing architecture

- `sml_tutor::supervisor` owns the durable queue, admission, resource limits,
  cancellation, bounded retries and recovery.
- `teacher` proposes instructional material; provenance and independent label
  admission remain separate. The model's own answer is never its ground truth.
- `mastery` and the consolidator retain their existing certification and
  publication authority.
- The AL1 module `sml_core::tutor::agentic_learning` (also exported by
  `sml_tutor`) is an advisory bridge from a real native
  `Inference::predict_progressive(..., Arm::Full)` output to a deterministic
  curriculum proposal and a paired candidate review.

## Current round

1. **Observe**: freeze the reference checkpoint and inference protocol
   independently. Bind the actual bank revision. Record the native verdict,
   selected page and units and expert limit, with a content-derived case ID.
   The inference engine receives no labels, source family or test data.
2. **Plan**: a separate adjudicator supplies evidence presence, retrieval
   status and the matched verifier result when given the annotated passage.
   Only development or independently adjudicated live feedback may steer the
   plan. Repeated case IDs are rejected; repeated source families do not
   inflate priority. Distinguish unsupported firm claims, recoverable
   retrieval, context interference and interpretation failures; these are
   experimental hypotheses, not certified causal findings. Unverified cases
   create a bounded annotation request, not their own labels.
3. **Do (next integration)**: the supervisor converts an eligible proposal
   into a bounded, versioned lesson/campaign over admitted independent TRAIN
   material. Train a copy, under an independently authorized resource envelope.
   No network fetch, dispatch, arbitrary code execution, checkpoint overwrite,
   self-authorization or architecture mutation is provided by AL1.
4. **Check**: independently freeze bilingual, all-class held-out families,
   bind paired observations to the same case and base/candidate revisions,
   inference protocol, and expert limit. Reject duplicates, overlaps with
   observed/training families and any previously correct answer lost, even
   when a global score increases. Report paired gains and losses by language.
5. **Act (next integration)**: the existing examiner may review a recommendation.
   A favorable AL1 result is not a mastery certificate or a release. Retain the
   reference and rollback point. A rejected candidate must not alter serving
   weights or lead to tuning on TEST.

## Candidate expansions, only after evidence

- Semantic learning: target independently annotated contradictions, absence
  of evidence and confirmed versus merely plausible industrial causes.
- Expert routing: compare the same frozen inputs and equal budget across
  reference, alternate route and random/ablated controls. Update only a copy.
- Cooperative links and dormant memory: propose a typed edge hypothesis;
  compare fixed graph, random budget-matched edge and proposed edge, then remove
  the edge to test whether it caused the gain. Dormancy rather than deletion,
  scoped recall, and resource limits are independent requirements. There is
  intentionally no edge-writing or CCOS dependency in AL1.

## Evidence boundary

The new tests call the native read-only inference entry point with a 64-unit
structural synthetic bank; this is not training or qualification of 25,000
experts. They exercise deterministic plans, independent directions for
unverified truth, exclusion of TEST/TESTTEST, family deduplication, checkpoint
binding, same expert limit, and rejection of paired regressions. The module
does not authenticate an external adjudicator, physical resource readings,
or checkpoint files: those are obligations of the trusted examiner and runner.
A real phase requires an independently admitted dataset, supervisor adapter,
frozen protocol/weights and appraised holdout. Public code contains synthetic
tests only; actual calibration and held-out content remain private.

## FR — portée

AL1 prépare la boucle PDCA de Genius avec Tutor sans lui donner le droit de
modifier ses poids en service ou de lancer des actions externes. Le module
analyse des retours indépendants, ordonne des hypothèses d'apprentissage et
contrôle les pertes appariées. La prochaine étape est de câbler ces propositions
au correct processus de campagne du superviseur, avec budget, preuve, copie
d'apprentissage et validation indépendante. Tant que ce raccord et une
campagne qualifiée n'existent pas, ne pas annoncer un auto-entraînement complet.

## AL2: connected experimental fit and review

The native `tutor::agentic_learning::connected` entry points bind an independently
approved TRAIN roster, the AL1 plan and the frozen model/checkpoint digest. They
run the existing `Inference::tutor().teach().freeze()` bilingual POSIT anchor
trainer, reload the candidate, then compare both anchors through the same actual
`predict_progressive(..., Arm::Full)` path. G25 expert bank remains frozen.
A candidate is not a G25 retraining, an A8 language-model update, or A9.

The `sml_tutor::agentic_cycle::AgenticCycle` implements `CycleRunner` for the
existing supervisor in Simulation mode only, with exact content-derived job
identity, a one-attempt bound, cancellation and no model writer. The caller
must explicitly admit the plan, TRAIN and examiner pins. A successful supervisor
cycle means the experiment ran and was checked, not that learning succeeded.
The report gives paired FR/EN counts, zero certification, no promotion; a
candidate with any loss, or zero gains, is discarded. A retained in-memory
candidate still needs independent review. There is no automatic production
dispatch, internet, source acquisition, daemon command or permission escalation.
An interrupted process has no durable candidate; the operator must review the
journal and independent examination admission before starting another job.

The data contract rejects mismatched pins, duplicate case content, overlapping
DEV/TRAIN/exam source families (and exact case IDs even if mislabeled as distinct
families), missing independent TRAIN adjudication, unplanned targets, missing
both-language/class coverage and byte/row budget excess. The trainer never
receives exam labels. Source rights, provenance completeness, genuinely untouched
external holdout and deployment qualification remain operator responsibilities.

FR : AL2 relie observation, plan, entraînement natif des ancres POSIT sur une
copie, puis examen apparié via le superviseur existant. Aucun nouveau poids G25
n'est entraîné, aucun certificat ou passage en production. Une amélioration
est à démontrer sur données indépendantes réelles; les contrôles synthétiques
qualifient uniquement le code et son contrat.

## AL4 candidate contract: automatic sandbox selection and tool composition

See [SML-AGENTIC-ADAPTATION.md](SML-AGENTIC-ADAPTATION.md). The AL4 native anchor adapter fits real candidate bytes; the linked CCOS candidate context changes native routing before top-k. The host-owned exam journal prevents repeated independent examinations. Full-bank, persistent accepted checkpoint and independent mission-level qualification remain open. No automatic serving-model promotion follows.

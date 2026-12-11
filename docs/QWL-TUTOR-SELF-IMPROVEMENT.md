# QWL-TUTOR-01 — Qwen4 continual capability acquisition

Objective: transfer SML-GENIUS/SML-TUTOR's bounded learning,
independent verification, retention, versioned consolidation and
revision model to Qwen4. The learned dense Boolean memory is only
the first plastic substrate. A wider ANF page bank, SBG addressing
and MOR selection must grow through evidence rather than arbitrary
capacity increases. Base weights initially remain immutable; typed
candidate patches can later include targeted learned tensor deltas.

## First implemented boundary

sml_tutor::qwl_exam evaluates a frozen parent/candidate pair using
typed byte arithmetic and composition tasks. It builds its own
independent reference answers, hashes content rather than trusting
caller IDs, rejects duplicate cases across TRAIN/DEV/TEST/TESTTEST
and retention, binds parent/candidate and corpus identities, checks
the observed runtime identity on load, and re-examines all cohorts
on reload. It uses native mastery::certify and requires at least one
parent failure on TEST/TESTTEST, no prior retention failure, and
100% candidate accuracy on every declared cohort, with abstentions
counted as failures. This is eligibility on a finite declared panel.
No certificate is exposed or stored, and no publication is performed.

The ExaminerRuntime trait is a trusted integration boundary; a
self-report from Qwen4 is not runtime attestation. The tests use mock
runtimes. They prove rejection behavior, not Qwen4 acquisition.
A physical adapter must independently verify model and candidate
bytes, strict answer parsing, isolated reload and held-out custody.
Novelty is a measured capability gain, not a proof of out-of-family
generalization. The parent must retain earlier certified skills.

## Next integrations

Use the existing SML-TUTOR gap planner to nominate lessons, trusted
teacher/oracle to supply TRAIN-only observations, and a learner to
produce frozen ANF/SBG/MOR pages or bounded tensor deltas. Only after
independent examination and verified reload may the existing
transactional store consolidate a candidate; keep the prior version
and rollback on regressions. Use RemoteOps for isolated physical
qualification, not direct production self-writes. Continuous memory
distillation losses are not exact skill certificates. Open-ended
language improvements require separate statistical evaluation.

No physical model run, teacher call, autonomous background execution,
or model modification is authorized by this software-only PR.

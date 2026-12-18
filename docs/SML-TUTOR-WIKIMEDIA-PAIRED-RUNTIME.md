# Wikimedia prospective paired continuation

Research only, layered on the Wikimedia input preflight. Use the same
verified historical S2 checkpoint and prospective dataset in both arms.
The one-epoch arm without Tutor follows the manifest's TRAIN prefix; the
Tutor arm executes the independently pinned permutation exported from
the authenticated store. There is no implicit corpus or model lookup.

The old receipt and its predecessor are verified before opening any
atlas. The receipt pins the snapshot; the snapshot pins the F32 master
and touch bitmap. Open the source files read-only, verify their bytes,
then exclusively create two copies. Learn only in those copies. Both
arms get the same verified in-memory documents, hyperparameters,
training and F32 DEV opportunity counts. DEV must leave all learning
counters unchanged and the trained snapshot must reopen. The historical
source is revalidated after comparison. An incomplete pair has no
`COMPLETE_WIKIMEDIA_PAIR`, and this marker is not a legacy `COMPLETE` or
a publication receipt. Never use final TEST, Q4 qualification, or model
promotion on this path.

The experimental entry point is
`sml-sparse-gradient-stream-fit --run-prospective-wikimedia-pair-v1 ROOT MANIFEST MANIFEST_SHA SOURCE_REV PARENT_METRICS_SHA PLAN PLAN_SHA PARENT_MODEL BASE_METRICS NEW_OUTPUT`.
Its operator must independently pin the inputs and enforce a private
output workspace and an external resource envelope. The command does
not mount a runner or export anything. The summary contains pooled DEV
losses, not a significance or independence claim; inspect language and
provenance balance separately before interpreting a gain.

## Français

Deux reprises expérimentales d’un passage depuis la même archive
scellée. Les deux copies apprennent sur les mêmes données ; seul l’ordre
change. L’archive reste en lecture seule. Pas de TEST, déploiement,
publication de poids ni preuve de gain. Le banc synthétique vérifie
l’identité des copies, les compteurs, la divergence des poids quand
l’ordre change et le rejet d’un parent altéré.

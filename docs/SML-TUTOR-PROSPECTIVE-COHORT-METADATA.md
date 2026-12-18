# Independent cohort metadata preflight

The research CLI checks metadata only. It accepts a frozen policy digest and
four independently pinned TSVs, in order TRAIN, DEV, TEST, SEEN. Nothing
in the receipts is interpreted as a path or loaded as model input. A successful
check is neither approval to open TEST nor permission to train.

```text
sml-tutor-check-cohort-metadata POLICY_SHA TRAIN.tsv TRAIN_SHA DEV.tsv DEV_SHA TEST.tsv TEST_SHA SEEN.tsv SEEN_SHA
```

Each file begins with the tab-separated version, role, and shared policy digest
(`SML_COHORT_METADATA_V1`, role, SHA-256). Next comes this header:

```text
document	source_family	author_group	content_sha256	normalized_sha256	near_duplicate_group	rights_review	bytes
```

Rows are unique and sorted by the byte spelling of their opaque document ID,
LF-terminated, with a nonzero byte count. Roles cannot be reassigned by
changing the CLI argument order. The independently obtained pins bind the
actual reader buffers to the precommitted contents and role.

Prospective splits may share neither an exact doc nor any of the six
grouping keys (stable document ID plus five provenance or content keys). TEST additionally must not touch the previous-exposure roster.
Overlap between historical exposure and TRAIN/DEV is not itself a failure.
Keep TEST payloads physically separate with evaluator-only access; give the
trainer only the already admitted TRAIN/DEV roster. Historical coverage,
license decisions, exact content identity, normalized checksums and
near-duplicate groups must be computed and independently reviewed upstream.
A label in this file is not proof of legal rights or complete exposure
history. Pass only regular, immutable metadata under operator control.
The checker never opens corpus or weights or starts any run.

## Français

Ce précontrôle compare uniquement quatre manifestes de métadonnées scellés
(TRAIN, DEV, TEST et historique d’exposition). Il rejette les recoupements
entre les trois jeux récents et entre TEST et l’historique, selon les familles
de sources, d’auteurs, de contenu exact ou normalisé et de quasi-doublons.
Une validation n’ouvre ni TEST ni les poids et n’autorise pas un entraînement.
Les droits, la qualité des regroupements et l’exhaustivité de l’historique
restent à attester indépendamment.

## Optional binding to the native TRAIN/DEV manifest

Prepend `--bind-native NATIVE_TSV EXPECTED_SHA256` to the metadata-only invocation. Supply the native manifest seal independently, not a seal computed from an untrusted replacement at execution time. The preflight requires exact equality by content hash, TRAIN/DEV role, byte length, and approved rights label. The native TSV may put TRAIN files in any order before DEV; the companion metadata stays in canonical document-ID order. No source path is opened by this preflight. Use the same immutable and checked manifest for the subsequent trainer; this optional command does not enforce that deployment choice or approve the corpus, TEST, or a run.

**Français.** Avec `--bind-native NATIVE_TSV EXPECTED_SHA256`, donner séparément l’empreinte approuvée du manifeste natif. Le contrôle compare chaque empreinte, rôle TRAIN/DEV, taille et libellé de droits ; il n’ouvre aucun fichier du corpus ni aucun poids. Le formateur devra recevoir le même manifeste immuable. Ce contrôle n’autorise ni le lancement ni l’ouverture du TEST.

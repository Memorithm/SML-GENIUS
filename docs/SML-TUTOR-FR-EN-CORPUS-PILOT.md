# Prospective French–English corpus pilot

Status: **intake in progress, not admitted**. This document contains no text payload,
private corpus pin, or prospective TEST identity. It authorizes no training.

## Reproducible intake

1. Record the canonical document URL, publication date, publisher, verified
   author identity when applicable, translation work ID, language, and the
   document-specific licence or rights attestation. Capture an immutable hash
   of the original and of the exact UTF-8 bytes the trainer would consume.
   Keep the attribution, exclusions, and extraction description alongside
   the corpus, not in the model input. Exclude rights exceptions, third-party
   material, images, personal records, and unknown authorship.
2. Keep the two languages of each work together. Use publisher and verified
   author groups, exact and normalized content hashes, and near-duplicate
   links. Compute connected components of those relations, not a composite key:
   if A shares an author with B and B shares content with C, all three must
   stay in one split. A translation, excerpt, reprint or preliminary version
   is not a new independent work.
3. For this seed, use eligible editorial Commission material as TRAIN
   candidates, and the separately published OECD material as DEV candidates.
   Check the [Commission's reuse notice](https://commission.europa.eu/legal-notice_en)
   and the [OECD's open-access policy](https://www.oecd.org/en/about/oecd-open-by-default-policy.html)
   against every actual document. Split counts must describe extracted text bytes,
   not HTML or PDF download bytes. Report French and English separately.
4. Keep prospective TEST out of the training checkout and away from anyone
   calibrating the pilot. Only the independent evaluator may prepare its private
   metadata. Compare it with the sealed historical exposure inventory as well
   as the two prospective splits. A publication date later than checkpoint creation
   excludes that publication version from the older snapshot, but does not
   rule out excerpts or source text published before it. Do not fabricate an
   empty exposure inventory or count an unread TEST as validated.
5. Freeze the reviewed partitions, group rule and native TRAIN/DEV manifest
   independently. Run the existing
   [cohort preflight](SML-TUTOR-PROSPECTIVE-COHORT-METADATA.md) with
   `--bind-native`. A successful preflight binds metadata; it never
   authorizes training or opens a partition.
6. Only a separate, bounded pilot may compare canonical order versus Tutor
   order from the same immutable checkpoint with the same files, byte budget,
   and number of passages. Report predictions and bits per byte by language,
   weighted by byte and by source group; report both so that one long document
   cannot hide a regression elsewhere. No TEST scoring before fixing the
   comparison criteria on DEV. Do not use the historic eight-pass continuation
   as if it were the prospective one-pass route.

## Gate to report

A candidate lot is not a qualified corpus. Report actual document/byte counts,
duplicates/rejections, and exactly which of rights, historical exposure and
independent TEST remain unverified. If a necessary input is missing, keep the
run closed. Do not move DEV into TEST to fill a missing split.

## Français

**Collecte en cours, aucun corpus admis.** Chaque texte conserve sa source
canonique, ses droits, sa date et deux empreintes : original et octets UTF-8
extraits. Les versions française et anglaise, reprises et quasi-doublons d’un
même travail ne traversent jamais les partitions. Les textes de la Commission
européenne sont candidats TRAIN ; ceux de l’OCDE, candidats DEV. Le TEST reste
isolé et non ouvert par le formateur. Une publication postérieure au checkpoint
ne suffit pas si elle reprend des passages déjà vus. Avant le pilote, vérifier
l’historique d’exposition, puis lier les manifestes exacts au formateur.
Comparer le même checkpoint, les mêmes documents et le même budget, seul
l’ordre des leçons change. Aucun poids ni document TEST n’est publié ici.

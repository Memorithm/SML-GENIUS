# SMD-1 — Inventaire des données déjà vues par SML-Genius et indépendance du TEST (v1.2 → v1.3)

Statut : 2026-12-24. **Le TEST reste scellé et n'est pas déclaré indépendant** (section 4). Ce
document reconstitue, à partir des manifestes, workflows, journaux d'exécution et reçus publiés
dans SML-GENIUS et RemoteOps, ce que les modèles SML ont déjà vu, puis retire de SMD-1 les
documents DEV/TEST qui le recoupent. Iris et Astra n'ont pas pu être interrogées directement :
leurs travaux ont été lus dans les dépôts (comptes rendus D23–D27 d'Astra dans
`ops/sml/tutor_d2*/`, chronologie `ops/sml/docs/SML-GENIUS-CHRONOLOGY.md` ; livraisons d'Iris
CCOS #322 et ARITY-01). Toute donnée qu'elles auraient utilisée sans trace dans ces dépôts manque
à cet inventaire.

## 1. Inventaire

| Lignée / usage | Données (révision épinglée) | Preuve | Recoupement avec SMD-1 |
|---|---|---|---|
| S1b (frais, Dell) | `PleIAs/common_corpus` `common_corpus_1/subset_100_1.parquet` (LFS `4ee719a1…`), extrait hf500 : licences PD/CC0/CC-BY, 128 o–8 Mio, dédoublonnage SHA, arrêt à 500 Mio ; TRAIN = CC0/CC-BY avec créateur (3 506 docs, 81 314 949 o), manifeste `739457d0…` | run RemoteOps 39494964971 ; `ops/sml/hf500/` | **contrôlé** (source `cc-s1b`) |
| S2a (8 époques sur S1b) | mêmes données | run 39504420134, archive `sml50m-hf500-cc-s2a-b13217ca…` | idem S1b |
| Rust CUDA passes 1 et 2 (Thor, depuis S2a) | `hongliu9903/stack_edu_rust` @ `6b5a5345`, 4 fragments train (1 135 379 fichiers) ; lot admis 78 958 docs / 1 054 895 196 o | runs 50540784330 et 50556685584 ; `ops/sml/rust_corpus/`, `ops/sml/thor_resident_cuda/` | **contrôlé** (source `rust-thor`, borne haute : les 4 fragments entiers) |
| S4e (frais) | S1b + mélange cyber relu : witfoo, dpevzner-cr, vulnerability-intelligence-diagrammatic-reasoning, financial-ctf-defense, ctf-solver ; manifeste `3659368f…` | `docs/SML_50M_S4E…`, `ops/sml/hf500/reviews/` | non vérifiable ici (données sur le Dell) ; domaines absents de SMD-1 |
| S5h (frais) | S1b + S4e + 1 Gio peS2o fragment 0001 (@ `29774751`) ; manifeste `966eb65f…` | RemoteOps #735 | **contrôlé** (identifiants peS2o) |
| S6 (frais) | S1b + S4e + 4 Gio peS2o fragments 0001/0008/0009 ; manifeste `10480345…` | RemoteOps #1238, run 41989375168 | **contrôlé** |
| DEC-1…16, G1 | peS2o fragment 0007 (`453b3115…`, vérifié) | `ops/sml/dec*_*/`, `g1-pes2o7-v1` | **contrôlé** |
| EVAL2–5, BAF-H4 | peS2o fragments 0002–0006 (évaluation) | `docs/SML_50M_S6…` | fragments disjoints de 0000, seul fragment lu par SMD-1 |
| BASE-1 (témoins non SML) | `train.bin` de S5h | `docs/RESULTS-BASE-1-TEMOINS-EXTERNES.md` | idem S5h |
| Tutor D23–D27 (Astra) | MCTest, 100 000 dépêches, 5 625 questions externes | `ops/sml/tutor_d2*/README.md` | non vérifiable ici ; pas de MCTest ni de dépêches d'agence dans SMD-1 |
| Lecteur épisodique | XNLI, FQuAD, NewsQuadFr | `docs/SML-TUTOR-EPISODIC.md` | pas de Wikipédia (BY-SA exclu) ni de ces jeux dans SMD-1 |
| A6-E5 | Flaubert, Gutenberg `pg14155` | `scripts/fetch-flaubert-e5-corpus.sh` | 0 document Flaubert dans SMD-1 (métadonnées) |
| RTLR-V2, essais 50M | `PleIAs-SEC-10GiB-b09d02e` | `sml-rtlr-v2-generations-50m-dell.yml` | non vérifiable ici ; pas de dépôts SEC dans SMD-1 |
| Hors entraînement | `fr_corpus` (préadmission), recensement BMX-GRU (pilote non SML), `SML-TUTOR-DATASETS.tsv` (112 lignes : 94 inventaire, 12 à auditer, 5 réserve TEST, 1 entraînement partiel `facebook/xnli`) | `ops/sml/fr_corpus/`, `docs/SML-TUTOR-DATASETS.tsv` | aucun usage d'entraînement retrouvé |

## 2. Contrôle

`scripts/corpus/rights/seen_overlap.py` compare chaque document SMD-1 v1.2 aux unités vues, sur les
clés de cohorte du générateur (`smd_v1_build.py`) :

- **document** : même fichier (dépôt + chemin pour le code, identifiant Common Corpus, identifiant
  peS2o) ou même contenu normalisé ;
- **famille** : même dépôt de code (espace `code` commun à Rust, Python et C), même famille Common
  Corpus (`describe_cc`) ;
- **auteur** : même propriétaire de dépôt, même créateur Common Corpus.

`seen_neardup.py` cherche ensuite les quasi-doublons que ces clés ne voient pas (fork sous un autre
propriétaire, numéro de presse ré-OCRisé) : part des lignes longues d'un document retrouvées dans un
seul fichier vu. Le TEST n'est lu que pour être haché.

## 3. Bilan chiffré

Unités vues lues : 1 135 379 fichiers Rust, 28 294 notices Common Corpus (524 332 346 o, cible
hf500 atteinte), 262 419 identifiants peS2o (fragments 0001, 0007, 0008, 0009).

| | Documents recoupés | Détail |
|---|---:|---|
| TRAIN (gardés, ré-exposition) | 7 800 (129,3 Mio, 6,1 % du TRAIN) | code-rust 5 619, Common Corpus 1 750, code-python 226, code-c 205 |
| DEV (retirés) | 211 | code-rust 147, Common Corpus 45, code-c 13, code-python 6 |
| TEST (retirés, sans lecture) | 195 | code-rust 157, Common Corpus 27, code-c 7, code-python 4 |
| peS2o | 0 sur 6 997 | aucun article SMD-1 dans les fragments vus |

Nature des recoupements DEV+TEST : document + famille + auteur 256, famille + auteur 82, auteur
seul 46, famille seule 22. Quasi-doublons sur les 556 documents DEV/TEST restants de code et de
Common Corpus : aucun au-dessus de 50 %. 21 documents de code partagent quelques lignes avec un
fichier vu (10 entre 20 et 50 %, surtout en-têtes et appels de bibliothèque), et 1 document Common
Corpus moins de 20 %.

**SMD-1 v1.3** : TRAIN inchangé (64 661 docs, 2 132 363 699 o), DEV 1 041 docs (37 687 728 o),
TEST 979 docs (39 097 803 o). Manifeste `21f180c2…f944`, politique `d590a0fa…822b`, préfixes 64 Mio
`74be0ce8…`, 512 Mio `e48a3a59…`, 1 Gio `cd813961…`.

`docs/corpus/smd1/SEEN-v1.3.tsv.gz` (14 461 unités vues qui touchaient DEV ou TEST, format
`SML_COHORT_METADATA_V1`, SHA-256 décompressé `ff7a8cc2…8b57`) passé au contrôleur
`sml-tutor-check-cohort-metadata --bind-native` :

- v1.2 + SEEN : `SML_COHORT_METADATA_REFUSED` (recouvrement TEST/SEEN, attendu) ;
- v1.3 + SEEN : `SML_COHORT_METADATA_CONSISTENT` et `SML_COHORT_NATIVE_MANIFEST_MATCH`.

**Contre-épreuve textuelle (après revue du script résiduel).** `seen_residual.py`, qui compare le
texte et non plus les clés, a été passé localement sur les corpus vus dont on dispose. Il lit chaque
ligne, chaque valeur JSON et chaque cellule Parquet, et écarte du calcul de recouvrement les lignes
de passe-partout (licences Apache ou MIT, présentes dans au moins 32 enregistrements de la source
ou dans au moins 8 documents SMD-1) :

| Source vue | v1.2 | v1.3 |
|---|---:|---:|
| Rust Thor (`stack_edu_rust`, 4 fragments, 5,67 Go de texte) | `FOUND`, 154 documents | `CLEAN` |
| Common Corpus, 28 294 notices rejouées par S1b | (non mesuré) | `CLEAN` |
| Common Corpus, fichier `subset_100_1` entier (69 907 notices) | `FOUND`, 40 | `FOUND`, 9 |

Les 9 documents Common Corpus (6 DEV, 3 TEST) ont un texte identique à des notices du fichier que
S1b n'a pas rejouées (au-delà de sa cible de 500 Mio) : ils n'ont pas été vus à l'entraînement et
restent dans la v1.3. Avant d'écarter les en-têtes de licence, 3 fichiers de code (2 DEV, 1 TEST)
sortaient à tort, par leur seul en-tête Apache ou MIT.

**Régressions** : la v1.3 n'a plus aucun document code-rust en DEV ni en TEST (tous venaient de
dépôts vus par Thor) ; caselaw et news n'avaient déjà ni DEV ni TEST. Le code Rust ne peut donc plus
être mesuré sur SMD-1.

## 4. Pourquoi le TEST n'est pas déclaré indépendant

Les trois lignées de texte (Common Corpus, Rust Thor, peS2o) sont contrôlées sur toutes les clés et
en quasi-doublons. Restent non contrôlés, faute d'accès aux données depuis cette session :

1. le mélange cyber S4e, les données Tutor (MCTest, dépêches, questions externes) et le corpus SEC,
   présents sur le Dell ;
2. les données éventuellement utilisées par Iris ou Astra sans trace dans les dépôts.

Le TEST v1.3 reste donc scellé. La campagne
`docs/SML-50M-SMD1-SCALE-CAMPAIGN-PREREGISTRATION.md` exécute sur le Dell, avant tout
entraînement, `scripts/corpus/rights/seen_residual.py` contre ces corpus (empreintes et lignes, aucun
texte publié). Un verdict `CLEAN`, plus la confirmation par Astra et Iris qu'aucune autre donnée n'a
servi, permettra de proposer au propriétaire de déclarer le TEST indépendant ; l'ouverture du TEST
reste une décision séparée.

## 5. Plan d'action

1. Exécuter le contrôle résiduel sur le Dell (étape 1 de la campagne) ; tout recoupement fait une
   v1.4 par le même script d'application.
2. Demander à Astra et Iris la liste des jeux de données qu'elles ont utilisés hors dépôts.
3. Reconstituer un DEV et un TEST Rust à partir de dépôts absents de `stack_edu_rust` (dépôt et
   propriétaire), et forcer un DEV/TEST caselaw et news, au prochain générateur.
4. Tenir désormais un registre d'exposition : chaque workflow d'entraînement publie la liste
   hachée de ses documents (document, contenu, famille, auteur), pour remplacer cette
   reconstitution par une jointure exacte.

## Reproduction

```sh
python3 -I scripts/corpus/rights/seen_overlap.py SMD_V1_2 RUST_SHARDS CC_SUBSET_100_1.parquet PES2O_IDS OUT SMD_V1_3
python3 -I scripts/corpus/rights/seen_neardup.py SMD_V1_3 RUST_SHARDS CC_SUBSET_100_1.parquet OUT
python3 -I scripts/corpus/rights/smd_v1_2_apply.py SMD_V1_2 SMD_V1_3 docs/corpus/smd1/seen-remove-v1.3.tsv.gz EMPTY_RELABEL.tsv v1.3
```

Listes : `docs/corpus/smd1/seen-overlap-v1.2.tsv.gz` (tous les documents recoupés, rôles et clés),
`seen-remove-v1.3.tsv.gz` (DEV/TEST retirés), `neardup-v1.3.tsv.gz`, `seen-summary-v1.3.json`,
`neardup-summary-v1.3.json`, `stats-v1.3.json`.

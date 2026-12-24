# SMD-1 — Audit des licences et de la provenance (v1.1 → v1.2)

Statut : audit automatisé et échantillon relu, 2026-12-24. Ce document ne remplace pas un avis
juridique ; il dit quelles données sortent du corpus, pourquoi, et ce qui reste à vérifier.
Corpus audité : SMD-1 v1.1 (80 440 documents, manifeste natif `2b19da96…b75b`,
`docs/SML-CORPUS-SMD-1-MULTIDISCIPLINE.md`). Résultat : SMD-1 v1.2 (manifeste `db141e6a…4ec5`).
L'étape suivante (retrait des données déjà vues par SML) est décrite dans
`docs/SML-CORPUS-SMD-1-SEEN-INVENTORY.md` et donne la v1.3.

## 1. Méthode

Trois contrôles indépendants des libellés amont, appliqués aux 80 440 documents :

1. **Métadonnées tierces épinglées.**
   - arXiv : `librarian-bots/arxiv-metadata-snapshot` @ `c428226b` (3 224 635 notices) ; licence
     de la notice comparée à celle du document.
   - Project Gutenberg : `LeData/media-metadata-gutenberg-books` @ `61b2a229` (78 738 livres) ;
     dates de décès des auteurs et traducteurs (règle française : 70 ans post mortem, décès ≤ 1955).
     Chaque auteur et chaque traducteur doit être éligible (décès ≤ 1955, ou naissance ≤ 1850 quand
     le décès est inconnu) ; un seul contributeur mort en 1956 ou après suffit à écarter le livre.
     Cette règle, resserrée après revue, laisse la quarantaine v1.2 identique (même empreinte).
   - Common Corpus : colonnes `collection`, `creator`, `date`, `license` lues par plages HTTP
     (21 977 identifiants) ; règles de domaine public par date de publication et décès de l'auteur.
2. **Marqueurs dans le texte.** Recherche, dans chaque document, de licences propres (NC, ND, SA,
   « All rights reserved », licences de code GPL/LGPL/AGPL/MPL/EPL/CDDL, propriétaires, SPDX
   différent du libellé), de mentions d'éditeurs commerciaux, de pièces de tiers (réglementation)
   et de dépêches d'agence (presse).
3. **Échantillon stratifié relu.** 310 documents TRAIN+DEV, 10 par strate sur 31 strates
   (source × langue × libellé), graine 20261224 ; les trois premiers de chaque strate (93) lus à la
   main avec leur preuve indépendante. Liste : `docs/corpus/smd1/echantillon-stratifie-v1.2.tsv.gz`
   (version avec extraits dans les fichiers du projet).

TEST n'est traité que par règles et compteurs : aucun texte ni extrait TEST n'est affiché ni écrit.

Niveaux : **ROUGE** = droits non utilisables commercialement (NC, ND, copyleft, propriétaire, non
domaine public en France) ; **ORANGE** = droits non établis (date ou auteur inconnu, notice
divergente, pièce de tiers) ; **JAUNE** = conservé avec un risque résiduel nommé. ROUGE et ORANGE
sortent de toutes les partitions.

## 2. Bilan chiffré

### 2.1 Ce qui sort

| | Documents | Mio | Part des octets |
|---|---:|---:|---:|
| ROUGE | 345 | 21,2 | 0,7 % |
| ORANGE | 13 008 | 714,6 | 25,1 % |
| **Total retiré** | **13 353** | **735,8** | **25,8 %** |
| dont TRAIN / DEV / TEST | 12 790 / 279 / 284 | 709,2 / 13,6 / 13,0 | |

Par source (ROUGE / ORANGE, part des octets de la source) : commoncorpus-fr 223 / 11 370 (58,3 %),
pressbooks 0 / 367 (30,9 %), oercommons 0 / 322 (26,9 %), gutenberg 48 / 246 (26,2 %),
libretexts 0 / 324 (25,2 %), doab 2 / 204 (22,3 %), code-c 39 / 82, code-python 21 / 32,
code-rust 4 / 15, arxiv 5 / 6, regulations 0 / 40, pes2o 3 / 0. Aucun retrait : pubmed, news, bhl,
caselaw, usgpo.

Par motif (documents / Mio) :

| Motif | Docs | Mio |
|---|---:|---:|
| Common Corpus sans date ni auteur | 8 343 | 381,4 |
| Common Corpus 1887–1955, auteur inconnu | 3 021 | 127,3 |
| Manuels ouverts avec contenu NC/SA/ND | 1 013 | 109,6 |
| DOAB, ouvrage restreint dans son ensemble | 204 | 48,8 |
| Gutenberg, dates inconnues | 246 | 44,5 |
| Common Corpus publié après 1955 | 204 | 9,0 |
| Gutenberg, pas dans le domaine public en France | 48 | 8,0 |
| Code sous CC NC/SA | 9 | 2,0 |
| arXiv, notice différente | 6 | 1,2 |
| Code « droits réservés » sans licence | 118 | 1,1 |
| Code, autre licence (BSD…) | 15 | 0,9 |
| Common Corpus, auteur mort après 1955 | 19 | 0,8 |
| Article scientifique sous licence propre | 8 | 0,6 |
| Réglementation, pièce de tiers | 40 | 0,4 |
| DOAB, article NC | 2 | 0,4 |
| Code copyleft | 41 | 0,4 |
| Code propriétaire | 15 | 0,3 |
| Code, SPDX différent du libellé | 12 | 0,2 |
| Youtube-Commons | 6 | 0,1 |

Liste complète, une ligne par document avec motif et preuve :
`docs/corpus/smd1/quarantine-v1.2.tsv.gz` (pas de texte TEST).

### 2.2 Ce qui change de libellé

Un article peS2o étiqueté PD se déclare CC BY dans son texte : libellé durci en CC BY
(`docs/corpus/smd1/relabel-v1.2.tsv`).

### 2.3 Corpus v1.2

| | v1.1 | v1.2 |
|---|---:|---:|
| TRAIN | 77 451 docs, 2 742,8 Mio | 64 661 docs, 2 033,6 Mio |
| DEV | 1 531 docs, 52,4 Mio | 1 252 docs, 38,8 Mio |
| TEST (scellé) | 1 458 docs | 1 174 docs |
| Français | 889,8 Mio | 371,2 Mio |
| Anglais | 1 858,5 Mio | 1 645,0 Mio |
| Code | 99,4 Mio | 95,6 Mio |

Les 32 disciplines restent non vides. Les plus touchées : presse patrimoniale −92 %, livres
patrimoniaux −31 %, manuels ouverts −30 %, éducation −29 %, littérature −26 %. Préfixes emboîtés :
64 Mio `4dc365b5…`, 512 Mio `dbd1b784…`, 1 Gio `35be0b86…`. Contrôleur de cohorte :
`SML_COHORT_METADATA_CONSISTENT` et `SML_COHORT_NATIVE_MANIFEST_MATCH`.

### 2.4 Gains et régressions mesurés

Courbe de comptage (`scripts/corpus/smd_v1_context_curve.py`), même DEV v1.2 pour les deux
versions, bits par octet (plus bas = mieux) :

| TRAIN | Ordre 2 | Ordre 4 | Ordre 6 |
|---|---:|---:|---:|
| v1.1 64 Mio | 3,2987 | 2,5786 | 2,7536 |
| v1.2 64 Mio | 3,2854 | 2,5656 | 2,7445 |
| v1.1 1 Gio | 3,2655 | 2,4367 | 2,6314 |
| v1.2 1 Gio | 3,2559 | 2,4298 | 2,6261 |
| v1.1 complet (2,68 Gio) | 3,2616 | 2,4164 | 2,6364 |
| v1.2 complet (2,03 Gio) | 3,2533 | 2,4150 | 2,6279 |

- **Gain** : à volume égal, v1.2 prédit mieux le DEV (−0,013 bpb à 64 Mio, −0,007 à 1 Gio à
  l'ordre 4) ; le corpus complet v1.2 fait aussi bien que v1.1 avec 26 % d'octets en moins
  (−0,0014). Le bruit retiré (OCR de presse sans date, gabarits) pesait plus que son volume.
- **Régression** : le français passe de 33 % à 18 % du TRAIN, et la presse patrimoniale disparaît
  presque. Un modèle entraîné sur v1.2 verra moins de français ancien et d'OCR.
- Ce sont des mesures de comptage, pas du modèle SML : la mesure modèle est la campagne de
  `docs/SML-50M-SMD1-SCALE-CAMPAIGN-PREREGISTRATION.md`.

### 2.5 Risques résiduels conservés (JAUNE)

- Gallica (BnF), 880 docs / 35,9 Mio : conditions de réutilisation commerciale de la BnF à
  confirmer pour les numérisations (le texte est du domaine public).
- En-têtes Google Books, 473 docs / 23,1 Mio : sans valeur et sous conditions Google ; à retirer
  au prochain générateur.
- Crédits de figures DOAB, 26 docs / 6,3 Mio.
- Données personnelles dans BODACC, ASSOCIATIONS, BALO (21,3 Mio, publications légales).
- Version de la Licence ouverte non revérifiée en ligne pour chaque producteur DILA.
- Attribution incomplète : peS2o sans auteur ni titre ni URL ; Licence ouverte sans auteur ni URL ;
  CC BY de Common Corpus avec auteur pour 2 % et URL pour 27 % ; DOAB auteur 17 %.

Liste : `docs/corpus/smd1/jaune-v1.2.tsv.gz`.

## 3. Plan d'action

1. **Attribution CC BY** (bloquant pour un usage commercial publié) : compléter auteur, titre et URL
   des documents CC BY peS2o, Common Corpus et DOAB depuis leurs notices (Semantic Scholar,
   identifiants Common Corpus, DOAB), puis refuser au générateur tout CC BY sans attribution.
2. **Gallica** : obtenir ou vérifier les conditions de réutilisation commerciale BnF ; sans réponse
   claire, sortir les 880 documents (35,9 Mio) en v1.4.
3. **Nettoyage** : retirer les en-têtes Google Books et les crédits de figures au générateur.
4. **Données personnelles** : pseudonymiser ou retirer BODACC/ASSOCIATIONS/BALO selon l'usage visé.
5. **Rééquilibrage du français** : remplacer les 518 Mio retirés par du français aux droits
   établis (Licence ouverte DILA récente, CC BY avec attribution, œuvres d'auteurs morts avant 1956
   identifiés), pour revenir vers 30 % du TRAIN.
6. **Relecture humaine** : faire relire par le propriétaire les 93 documents lus et les 217
   restants de l'échantillon ; toute erreur de règle se corrige dans `scripts/corpus/rights/` et
   se rejoue.

## 4. Reproduction

```sh
sh scripts/corpus/rights/run_audit.sh SMD_V1_1_DIR WORK_DIR      # listes v1.2 (réseau)
python3 -I scripts/corpus/rights/smd_v1_2_apply.py SMD_V1_1_DIR SMD_V1_2_DIR \
  docs/corpus/smd1/quarantine-v1.2.tsv.gz docs/corpus/smd1/relabel-v1.2.tsv
sh scripts/corpus/smd_rebuild_v1_3.sh OUT_ROOT                   # v1.1 → v1.2 → v1.3, empreintes vérifiées
```

Rejouer `pg_refine`, `classify`, `relabel` et `sample` depuis ces scripts redonne les mêmes
SHA-256 de listes. Mesures : `docs/corpus/smd1/context-curve-v1.1-v1.2.json`,
`docs/corpus/smd1/stats-v1.2.json`, `docs/corpus/smd1/strates-v1.2.json`.

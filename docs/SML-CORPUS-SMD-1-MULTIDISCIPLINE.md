# SMD-1 • Corpus multidisciplinaire FR + EN + code au format natif

Memorithm, 24 décembre 2026. Statut : **corpus candidat, non admis**. Ce
document ne contient aucun texte du corpus. Il n'autorise ni entraînement
au-delà de 64 Mio, ni ouverture du TEST, ni promotion.

> **Version à utiliser : v1.3** (manifeste `21f180c2…f944`). La v1.2 retire les documents dont
> les droits sont incertains ou non commerciaux (`docs/SML-CORPUS-SMD-1-RIGHTS-AUDIT.md`) ; la v1.3
> retire en plus des DEV/TEST tout ce que SML a déjà vu (`docs/SML-CORPUS-SMD-1-SEEN-INVENTORY.md`).
> Reconstruction vérifiée : `sh scripts/corpus/smd_rebuild_v1_3.sh OUT_ROOT`. Campagne au-delà de
> 64 Mio : `docs/SML-50M-SMD1-SCALE-CAMPAIGN-PREREGISTRATION.md`. Les chiffres ci-dessous décrivent
> la v1.1.

## Ce que c'est

Un corpus de **80 440 documents** (2,68 Gio TRAIN, 52 Mio DEV, 52 Mio TEST
scellé) produit par [`scripts/corpus/smd_v1_build.py`](../scripts/corpus/smd_v1_build.py)
à partir de révisions Hugging Face épinglées. Il est écrit directement au
format consommé par le modèle :

- `native-manifest.tsv` : `role\tpath\tbytes\tsha256\trights_review`, TRAIN
  puis DEV, lu tel quel par `FrozenManifest::load`
  ([next_byte_eval.rs](../crates/sml-core/src/next_byte_eval.rs)) et par
  `sml-sparse-gradient-stream-fit` ;
- trois préfixes emboîtés de TRAIN avec le même DEV pour une courbe
  d'échelle : `native-manifest-064mib.tsv`, `-512mib`, `-1gib` (gabarit
  SCALE-1 : 512 Mio minimum, 1 Gio) ;
- `cohort/{TRAIN,DEV,TEST}.tsv` au schéma `SML_COHORT_METADATA_V1` et
  `cohort/POLICY.txt` (empreinte de politique) ;
- `provenance.jsonl.gz` : pour chaque document, dépôt et révision source,
  URL, titre, auteur, licence d'origine, discipline, langue, rang de morceau.
  C'est le registre d'attribution CC BY / MIT / Apache ; il n'est pas une
  entrée du modèle.

Chaque document fait de 2 048 à 262 144 octets UTF-8 (NFC, fins de ligne LF,
caractères de contrôle retirés) : bornes compatibles à la fois avec la
liste A5 et avec `stream-fit` (128 o à 2 Mio). Les longs textes sont coupés
aux frontières de paragraphe ; les sections consécutives d'un même livre
(DOAB, LibreTexts, Pressbooks) **sous le même libellé de droits** sont
regroupées dans l'ordre jusqu'à 256 Kio, et `provenance.jsonl.gz` garde
l'URL, l'auteur, le titre et la licence de chaque section (`sections`).

## Sources et licences

Seules les licences acceptées par le chargeur natif sont gardées, document
par document, d'après la métadonnée de licence amont : domaine public, CC0,
CC BY (toute version, sans SA/NC/ND), Licence ouverte Etalab, MIT, Apache-2.0.
Tout le reste est rejeté (CC BY-SA, NC, ND, « various open data/science »,
BSD, Unlicense, licence absente).

| Source (révision épinglée dans le script) | Langue | Disciplines | Docs | Mio |
|---|---|---|---:|---:|
| PleIAs/common_corpus (30 fragments parquet) | fr | presse et livres patrimoniaux (DP), administration (Licence ouverte), droit UE (CC BY), débats parlementaires (CC0) | 22 000 | 889,8 |
| common-pile/arxiv_papers_filtered | en | sciences exactes | 7 345 | 360,0 |
| common-pile/pubmed_filtered | en | biomédecine | 9 619 | 260,0 |
| common-pile/doab_filtered | en | livres académiques | 1 239 | 220,2 |
| common-pile/libretexts_filtered | en | manuels : maths, physique, chimie, biologie, médecine, sciences sociales… | 1 790 | 220,1 |
| common-pile/project_gutenberg_filtered | en | littérature | 1 082 | 200,1 |
| common-pile/peS2o_filtered | en | articles par champ S2 (médecine, biologie, physique, informatique…) | 7 000 | 199,3 |
| common-pile/pressbooks_filtered | en | manuels ouverts, éducation | 1 494 | 140,1 |
| common-pile/caselaw_access_project_filtered | en | droit | 5 698 | 90,1 |
| common-pile/usgpo_filtered + regulations_filtered | en | administration | 2 024 | 100,3 |
| common-pile/stackv2_edu_filtered (Rust, Python, C ; MIT ou Apache seuls) | code | informatique | 11 500 | 99,3 |
| common-pile/oercommons_filtered | en | éducation | 2 608 | 40,0 |
| common-pile/news_filtered | en | actualité | 4 000 | 19,8 |
| common-pile/biodiversity_heritage_library_filtered | en | biodiversité | 3 000 | 8,4 |

32 disciplines au total. Par licence : CC BY 1 332 Mio, domaine public
1 328 Mio, MIT 67 Mio, CC0 46 Mio, Licence ouverte 43 Mio, Apache 32 Mio.
Par langue : anglais 1 949 Mio, français 933 Mio, code 104 Mio.

## Contrôles appliqués

1. Accord de langue (mots outils FR/EN) et filtre léger d'OCR et de
   gabarits : ≥ 200 mots, ≥ 70 % de lettres, ≤ 20 % de mots d'une lettre,
   longueur moyenne des mots 3–9. Code : ≥ 20 lignes, aucune ligne > 1 000.
2. Doublons exacts (SHA-256) et normalisés (NFKC, casse, espaces) retirés
   avant écriture.
3. Quasi-doublons : MinHash 32 permutations sur 5-grammes de mots,
   LSH 8 bandes × 4 lignes.
4. Composantes connexes sur les six clés de cohorte (document, famille de
   source, groupe d'auteur, contenu exact, contenu normalisé, quasi-doublon).
   Une composante va entière dans une seule partition. Les composantes de
   plus de 2 Mio (une revue, une bibliothèque, un dépôt) restent en TRAIN.
   DEV et TEST sont tirés par hachage, au prorata des disciplines.
5. TEST est écrit hors de la racine de données et n'apparaît dans aucun
   manifeste natif.

## Validation effectuée dans cette session

- `sml-tutor-check-cohort-metadata --bind-native` : **MATCH** sur le corpus
  complet, avec un SEEN synthétique d'une ligne marqué « format seulement ».
  Le vrai historique d'exposition (A4, Flaubert, Candide, EVAL4-7, BASE-1…)
  doit être fourni par le propriétaire avant toute utilisation du TEST.
- Le contrôleur refusait toute cohorte au-delà d'environ 29 000 documents
  (plafond de 8 Mio par reçu, alors que le budget de lignes est de 262 144
  et que `stream-fit` admet 100 000 fichiers). Plafond porté à 64 Mio, avec
  un test de 50 000 lignes.
- `sml-sparse-gradient-stream-fit --stream-50m-msb` sur
  `native-manifest-064mib.tsv` (64 Mio TRAIN, 52 Mio DEV) : voir
  [la section résultats](#entrainement-de-validation-64-mio).

## Reproduire

```bash
pip install numpy pyarrow            # Python >= 3.11, curl, accès huggingface.co
python3 -I scripts/corpus/smd_v1_build.py OUT        # ~20 min, ~4 Go de disque temporaire
B=target/release/sml-tutor-check-cohort-metadata
s() { sha256sum "$1" | cut -d' ' -f1; }
P=$(s OUT/cohort/POLICY.txt)
$B --bind-native OUT/native-manifest.tsv "$(s OUT/native-manifest.tsv)" "$P" \
   OUT/cohort/TRAIN.tsv "$(s OUT/cohort/TRAIN.tsv)" OUT/cohort/DEV.tsv "$(s OUT/cohort/DEV.tsv)" \
   OUT/cohort/TEST.tsv "$(s OUT/cohort/TEST.tsv)" SEEN.tsv "$(s SEEN.tsv)"
target/release/sml-sparse-gradient-stream-fit --stream-50m-msb OUT/data OUT/native-manifest-064mib.tsv NEW_DIR
python3 -I scripts/corpus/smd_v1_context_curve.py OUT  # courbe données × contexte, ~6 min, ~9 Go RAM
```

Les empreintes ne valent que pour les révisions épinglées : un fragment
parquet indisponible (limite de débit) est sauté et change le résultat.
Empreintes de l'exécution du 24 décembre 2026 (version 1.1, après la revue
de #1336) : manifeste natif
`2b19da964706633235eb3dcfd7323cba38792109b1e1917008c216f9359ab75b`,
politique `e717f1b881d800bc293c0e1815a2b07ce24f748695b51adf15f6e3e3914c7d47`,
préfixe 64 Mio `52c395bc1a41c774cb1c5404822c929d2620149efe2cb61f68f8c255079a171c`,
512 Mio `44e580ce15450bc336952eb753027f9676ef2d71658b6a03d50dca2200eaf0e9`,
1 Gio `80b1b82fb43b9cccb7fdb549133edf7d915706b1bf40e11306e2b499122a838f`.
L'entraînement de validation et la courbe ci-dessous ont été mesurés sur la
version 1.0 (manifeste `786d7d04…`, 80 399 documents). La version 1.1
redécoupe LibreTexts (1 790 → 1 831 documents), unifie l'identité de
12 dépôts de code, et déplace donc quelques documents entre DEV, TEST et TRAIN
(DEV 1 536 → 1 531, TEST 1 464 → 1 458).

## Limites connues

- Les libellés `*_REVIEWED` sont une **correspondance automatique** des
  métadonnées amont, pas une revue juridique. Le chargeur exige ces libellés ;
  la revue humaine reste à faire, au moins par échantillon et par source.
  Common Pile signale lui-même des erreurs possibles de licence.
- « Licence ouverte » est libellée V2 sans que la version figure dans la
  métadonnée amont.
- Le français est dominé par des textes patrimoniaux numérisés (OCR imparfait,
  orthographe ancienne). Les sciences en français (HAL, thèses) sont exclues
  car leur licence amont est « various open science ».
- Les mathématiques identifiées comme telles sont faibles (29 Mio LibreTexts) ;
  arXiv n'a pas de catégorie dans la métadonnée et compte en « sciences exactes ».
- Groupe d'auteur : premier auteur normalisé, sinon identifiant de l'œuvre.
  Pour le code, dépôt et propriétaire ont une seule identité pour Rust,
  Python et C.
  Les éditeurs institutionnels ne servent pas de groupe d'auteur.
- Pas de dé-césure des textes OCR, pas de classifieur de qualité appris.

## Entraînement de validation 64 Mio

Commande : `sml-sparse-gradient-stream-fit --stream-50m-msb data native-manifest-064mib.tsv NEW_DIR`
(Rust 1.89 release, 4 cœurs partagés, aucune autre charge lourde pendant
l'entraînement). Reçu `SML50M_STREAM_V1`, `COMPLETE`, TEST `UNOPENED`,
`NOT_PROMOTED` :

| Mesure | Valeur |
|---|---:|
| TRAIN | 1 818 fichiers, 67 109 199 octets, 67 105 563 événements |
| DEV | 1 536 fichiers, 54 957 478 octets |
| Paramètres touchés / capacité | 9 633 044 / 50 000 896 |
| TRAIN bits/octet | 2,983 |
| DEV f32 bits/octet | **3,686** |
| DEV Q4 bits/octet | 3,843 (+0,158) |
| Débit d'entraînement | 115 361 octets/s (581,7 s) |
| Durée totale (entraînement + 2 passes DEV + contrôles) | 15 min 55 s, dont 7 min 08 s système |

Ce chiffre n'est comparable à aucun résultat EVAL4/EVAL5 : DEV est neuf,
multilingue et contient du code. C'est une preuve de raccord du corpus au
chemin d'entraînement du modèle, pas une mesure de qualité.

## Audit des optimisations

Mesures prises sur ce corpus. Aucune n'a modifié le modèle.

### 1. Le contexte de deux octets plafonne avant le volume de données

[`smd_v1_context_curve.py`](../scripts/corpus/smd_v1_context_curve.py)
entraîne des modèles de comptage (ordre k, interpolation Witten-Bell, ordres
≥ 3 hachés sur 2^20 contextes) sur les préfixes emboîtés et les évalue sur
le même DEV, document par document :

| TRAIN | ordre 1 | ordre 2 | ordre 3 | ordre 4 | ordre 6 (haché) |
|---|---:|---:|---:|---:|---:|
| 64 Mio | 3,954 | 3,312 | 2,848 | 2,611 | 2,778 |
| 512 Mio | 3,947 | 3,286 | 2,781 | 2,500 | 2,670 |
| 1 Gio | 3,947 | 3,282 | 2,770 | 2,481 | 2,665 |
| 2,68 Gio | 3,946 | 3,278 | 2,759 | 2,462 | 2,671 |

De 64 Mio à 2,68 Gio, l'ordre 2 ne gagne que 0,033 bit/octet (1 %), dont
0,004 après 512 Mio. L'ordre 4 gagne 0,149 (5,7 %) et progresse encore.
L'ordre 6 est plus mauvais que l'ordre 4 et stagne : la table de 2^20
contextes est saturée. `stream-fit` route sur un hachage fixe des deux
octets précédents, et A5 limite chaque profondeur à 2^19 cellules : **sans
contexte plus long et capacité qui croît avec les données, un corpus plus
gros n'apporte presque rien**. Le corpus sert surtout aux apprenants à
contexte long (ENG/trie, profondeurs A5, état récurrent) et à SCALE-1.

À 64 Mio, le modèle 50M (DEV 3,686) est aussi en dessous d'un simple
modèle de comptage d'ordre 2 (3,312) sur les mêmes octets. Les deux
estimateurs diffèrent (une passe de SGD à taux figé 0,15 sur 17 traits
contre une table exacte lissée), mais l'écart de 0,37 bit/octet montre une
marge d'apprentissage à contexte égal.

### 2. Le cache de 32 pages coûte près de la moitié du temps

`SparseGradientAtlas` garde au plus 32 pages de 4 Kio en mémoire sur
48 829, alors que le maître complet ne pèse que 200 Mo. Mesures sur les
premiers 4 Mio de TRAIN, mêmes documents, même ordre :

| Pages résidentes | Évictions | Octets/s | `master.f32` |
|---:|---:|---:|---|
| 32 | 6 521 951 | 104 290 | `49e5007d…` |
| 256 (plafond de `SparseConfig`) | 6 521 723 | 94 415 | identique bit à bit |

Une fenêtre de 4 096 octets touche des milliers de pages : 1,55 éviction
par octet appris, chacune = 8 appels système (2 `read`, 2 `write`,
4 `lseek`). Sur 2 Mio, 9,6 s des 21,7 s sont du temps noyau ; sur
l'entraînement de 64 Mio, 7 min 08 sur 15 min 55. Monter à 256 pages ne
réduit pas les évictions et ralentit la recherche linéaire. Les poids ne
dépendent pas du cache. **Recommandation** : un mode résident (maître et
bitmap entiers en RAM, écrits au point de contrôle) ; gain attendu au moins
×2, non mesuré. Le protocole S0 fige « 32 pages résidentes » : il faut une
nouvelle préinscription, avec contrôle d'égalité bit à bit des poids.

### 3. Plafonds qui bornent la taille du corpus

- `stream-fit` : 100 000 fichiers et une seule époque fraîche. Avec des
  documents ≤ 256 Kio, le plafond de 16 Gio n'est atteignable qu'à
  ≥ 168 Kio de moyenne. Ce corpus fait 80 399 fichiers pour 2,68 Gio.
- À 115 Ko/s, une époque du corpus complet prend environ 6 h 50 sur un
  cœur ; le protocole S0 exige une admission RemoteOps au-delà de 64 Mio.
- Contrôleur de cohorte : plafond de reçu corrigé ici (8 → 64 Mio).

### Suite proposée, par ordre d'impact

1. Préinscrire le mode résident de l'atlas 50M (gain de débit, poids identiques).
2. Lancer la courbe 64 Mio / 512 Mio / 1 Gio / complet sur le Dell via
   RemoteOps avec les préfixes fournis, en mesurant aussi un apprenant à
   contexte ≥ 4 octets.
3. Faire revoir les libellés de droits par échantillon et fournir le SEEN
   réel avant tout usage du TEST.

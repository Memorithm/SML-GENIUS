# SML-50M SMD-1 — Campagne d'échelle au-delà de 64 Mio (préenregistrement)

Statut : **proposé, non gelé.** Le gel se fait par l'accord explicite du propriétaire sur le
lancement ; aucun entraînement au-delà de 64 Mio n'a été lancé. Entrée SML-GENIUS :
`sml-sparse-gradient-stream-fit --stream-50m-msb` (entraînement), `sml-next-byte-eval --mode
synthetic --arms q4` (mesure en lecture seule), `sml-tutor-check-cohort-metadata --bind-native`
(cohorte). Révision de base : `32e051a5`. Exécution : RemoteOps, Dell T430, workflow
`sml50m-smd1-scale-ladder-dell.yml` déclenché à la main.

## 1. Question

Entraîner le modèle natif 50M (arbre MSB, 48 829 pages, 32 en cache, LR 0,15) sur davantage de
SMD-1 v1.3 améliore-t-il le DEV, jusqu'à quel volume, et le résultat dépasse-t-il les points de
contrôle SML existants mesurés sur le même DEV ?

## 2. Point de départ exact

Le binaire lie un parent à son propre corpus : `open_verified_parent`
(`crates/sml-core/src/bin/sml-sparse-gradient-stream-fit.rs`) refuse un parent dont
`metrics.tsv` ne porte pas le SHA-256 du manifeste courant, et la seule reprise admise est la
continuation de 8 époques sur le même corpus. **Aucun point de contrôle existant (S2a, S5h, S6,
passes Rust Thor, essai SMD 64 Mio) ne peut donc être prolongé sur SMD-1 sans un nouveau mode
d'entraînement.**

La campagne est donc :

- **Paliers frais** (`--stream-50m-msb`, 1 époque), code épinglé à la fusion de cette PR ; chaque
  palier écrit `~/sml-artifacts/sml50m-smd1-v13-<palier>-<sha contrôleur>` (`metrics.tsv`,
  `weights.q4`, `snapshot.tsv`, `model-sha256sums.txt`), qui en devient le point de contrôle exact.
- **Références épinglées, en lecture seule** (Q4 évalué sur le même DEV) :

| Réf. | Répertoire Dell (`~/sml-artifacts/`) | `weights.q4` SHA-256 | DEV propre (F32 / Q4) |
|---|---|---|---|
| S1b | `sml50m-hf500-cc-s1b-a65e77c608866791735ec9bd22aeba331d8c7af3` | `d347391bfc3ca99a051e465fff46eb3f88125bbaced23058b01267a20ab3a027` | — |
| S2a | `sml50m-hf500-cc-s2a-b13217cadac12443b5aef00ec22bc72dd57759b1` | `3b2a0ea0f665d14afd6867e3cdec8c01fef10a426435d74f33ad0810a7cd427c` | 3,865978 / 4,007063 |
| S5h | `sml50m-s5h-pes2o-mix-c542d63d74693c0968031dc8bdec53df565d75cb` | `a8acac30ef7064a27c14cd2b22cd6d6643d7433c3dccf4ccd65c68a021ee1f18` | 3,655162 / 3,785252 |
| S6 | `sml50m-s6-pes2o-scale-ddfc407af0f921b2592d2827eadedc06cf76742d` | `23ca82ddbfb8aa6ea4949facd0b285ab619e70f9833bdb8e465d0e92fa0d65be` | 3,661290 / 3,772933 |

Prolonger S6 ou S2a sur SMD-1 demande un mode « continuation sur nouveau corpus » (reçu de lignée
portant l'ancien et le nouveau manifeste) : PR et amendement séparés, hors de cette campagne.

## 3. Volume utilisable

SMD-1 v1.3 (`docs/SML-CORPUS-SMD-1-RIGHTS-AUDIT.md`, `docs/SML-CORPUS-SMD-1-SEEN-INVENTORY.md`),
droits triés, déjà-vu retiré des DEV/TEST, TEST scellé hors manifeste.

| Palier | Manifeste (SHA-256) | Fichiers TRAIN | Octets TRAIN |
|---|---|---:|---:|
| R0 64 Mio | `74be0ce8b40489cb58a199944bf0cfcc1a873ecff8db08b01cf3b6d886fc79a7` | 2 068 | 67 170 105 |
| R1 512 Mio | `e48a3a59367bd5cf879049be1938c35cb16f6e20ff939f32540e2c59dc8f0c49` | 16 560 | 536 898 407 |
| R2 1 Gio | `cd813961307766d86863c4e07457c3413e391efcb62615c116ee82d7ec6715d0` | 32 624 | 1 073 798 009 |
| R3 complet | `21f180c202ebbb2164e330dd9535312be28efacbc2d93b5870c393b9bd9bf944` | 64 661 | 2 132 363 699 |

DEV identique à tous les paliers : 1 041 documents, 37 687 728 octets, 14 panneaux par source
(`scripts/corpus/smd_dev_panels.py`). Le corpus est reconstruit sur le Dell depuis les sources
publiques épinglées par `scripts/corpus/smd_rebuild_v1_3.sh`, qui s'arrête à la première empreinte
différente.

## 4. Matériel et ressources

- Dell T430 seul (étiquette `dell-t430`, groupe de concurrence `remoteops-dell-t430` : aucun
  autre entraînement en parallèle). Thor n'est pas utilisé (pas d'entraînement concurrent sur
  Thor ; le chemin CUDA est propre au lot Rust).
- Un cœur, `nice 15`, `ulimit -v 3 Gio` par processus ; RAM disponible ≥ 2 Gio ; disque libre
  ≥ 16 Gio (reconstruction 3,0 Gio, 4 points de contrôle × 232 Mio, journaux).
- Réseau : huggingface.co (révisions épinglées) pour la reconstruction seulement.
- Durée estimée au débit S6 (58 876 événements/s) : R0 19 min, R1 2 h 32, R2 5 h 04, R3 10 h 04,
  soit 18 h d'entraînement ; avec reconstruction (≤ 1 h), contrôle résiduel, préparation S1b
  (≤ 45 min) et mesures (≈ 1 h), **≈ 21 h**. Délai maximal du travail : 30 h ; un palier terminé
  et vérifié n'est pas recalculé si le travail est relancé.

## 5. Déroulé

1. Révision SML épinglée, tests des trois binaires, compilation.
2. Reconstruction v1.3 et toutes ses empreintes ; contrôleur de cohorte avec
   `docs/corpus/smd1/SEEN-v1.3.tsv.gz` : `SML_COHORT_NATIVE_MANIFEST_MATCH` exigé.
3. Contrôle résiduel du déjà-vu (`scripts/corpus/rights/seen_residual.py`) contre les sources du
   mélange cyber S4e et le corpus SEC du Dell : `CLEAN` exigé avant tout entraînement. Le script
   rend `REFUSED` (arrêt) si une source manque, est vide ou contient un binaire qu'il ne sait pas
   lire ; il décode les fragments Parquet cellule par cellule et compare aussi chaque ligne et
   chaque enregistrement JSON, pour qu'un document noyé dans un fichier agrégé soit trouvé ; les
   en-têtes de licence communs ne comptent pas dans le recouvrement. Contre-épreuve locale : v1.3
   `CLEAN` contre Rust Thor et les notices S1b, v1.2 `FOUND` (154 et 40 documents).
4. Préparation du DEV S1b (`sml-hf500-stream-prepare`, manifeste `739457d0…`) ; porte de
   reproduction : `sml-next-byte-eval --mode pinned` sur S2a doit redonner Q4 4,007063.
5. Mesure des références S2a, S5h, S6 sur les 14 panneaux SMD et sur le DEV S1b.
6. Paliers R0 → R3, chacun suivi des mêmes mesures.
7. Tableau final et verdicts dans le journal du travail ; poids et textes restent sur le Dell.

## 6. Critères de validation

Intégrité (tout échec arrête la campagne) : empreintes ; contrôleur de cohorte ; contrôle
résiduel `CLEAN` ; reçus `UNOPENED` et `NOT_PROMOTED` ; tailles `master.f32` 200 003 584,
`touched.bit` 6 250 112, `weights.q4` 25 000 448 ; octets TRAIN = palier, octets DEV = 37 687 728 ;
sommes SHA-256 ; écart Q4 − F32 ≤ 0,20 bpc ; porte de reproduction S2a.

Ressources (signalé, n'arrête pas) : débit < 40 000 événements/s = `RESOURCE_CONTENTION`.

Mesure principale : DEV F32 en bits par octet (reçu du binaire) sur le DEV SMD v1.3 ; Q4 global =
somme exacte des bits des panneaux sur leurs octets.

- **H1 — les données aident** : R3 ≤ R0 − 0,05.
- **H2 — plateau** : premier palier k tel que R(k) − R(k+1) < 0,01 ; k devient le volume
  recommandé pour ce modèle.
- **H3 — mieux que les références** : meilleur palier en Q4 ≤ min(S2a, S5h, S6) − 0,05 sur le
  DEV SMD.
- **Régressions** (rapportées panneau par panneau) : Q4 d'un palier > meilleure référence + 0,05
  sur un panneau ; hors domaine, Q4 sur le DEV S1b > S2a + 0,05.

| Verdict | Condition | Suite |
|---|---|---|
| `SMD1_SCALE_GO` | H1 et H3, intégrité verte | le meilleur palier devient candidat de référence SMD (non promu, promotion décidée à part) |
| `SMD1_SCALE_DATA_ONLY` | H1 sans H3 | le volume aide mais pas assez pour remplacer les références ; mode « continuation sur nouveau corpus » à étudier |
| `SMD1_SCALE_FLAT` | pas H1 | arrêt de la montée en volume pour ce modèle ; priorité au contexte (ordre > 2), comme l'indiquent S5h → S6 (plat) et la courbe de comptage |

Le TEST n'est jamais ouvert pendant la campagne ; son ouverture est une décision séparée du
propriétaire, après la section 4 de l'inventaire.

## 7. Attendus déjà mesurés

- S5h (1,21 Go) → S6 (4,43 Go) : DEV F32 3,655 → 3,661, plat malgré 3,7 fois plus de données.
- Courbe de comptage SMD : l'ordre 2 sature dès 512 Mio, l'ordre 4 progresse encore (2,5656 à
  64 Mio, 2,4298 à 1 Gio, 2,4150 complet).
- Essai local du palier R0 v1.3 (conteneur, ≤ 64 Mio) : voir section 8.

## 8. Validation locale de la chaîne (R0 seulement)

Palier R0 entraîné dans le conteneur cloud (2 068 fichiers, 67 170 105 o, même binaire, même
configuration), puis mesuré par `ops/sml/smd1_scale/campaign.sh` (RemoteOps) avec le corpus en
réutilisation : reconstruction vérifiée, contrôleur de cohorte `SML_COHORT_NATIVE_MANIFEST_MATCH`,
reçu conforme, 14 panneaux mesurés, rapport produit.

| Mesure | Valeur |
|---|---:|
| DEV F32 / Q4 (reçu du binaire) | 3,560768 / 3,714380 bpc |
| Q4 recomposé depuis les 14 panneaux | 3,714380 bpc (identique au reçu) |
| Écart Q4 − F32 | 0,1536 |
| Débit (conteneur, plus rapide que le Dell) | 131 100 événements/s, 512 s |
| Q4 anglais / français / code | 3,6006 / 4,2109 / 4,3826 |
| Panneaux les plus faibles | code-c 4,9146, commoncorpus-fr 4,2109, code-python 4,1619, arxiv 3,8266 |
| Panneaux les plus forts | usgpo 3,3547, pubmed 3,4564, oercommons 3,4870, pes2o 3,4930 |

Le Q4 global est la somme exacte des panneaux : la mesure par source ne coûte qu'une lecture du
DEV. À titre indicatif seulement (DEV différents), l'essai v1.0 à 64 Mio donnait 3,686 en F32 sur
le DEV v1.0. Les étapes propres au Dell (contrôle résiduel, DEV S1b, porte S2a, références) n'ont
pas pu être exercées ici.

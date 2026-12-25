# SML-50M SMD-1 — Campagne d'échelle au-delà de 64 Mio (préenregistrement)

Statut : **gelé et exécuté.** Le propriétaire a choisi le lancement des 4 paliers le
2026-12-24 ; campagne exécutée par RemoteOps (exécution 51635339557, SML `b786ca51`), résultats en
section 9. Entrée SML-GENIUS :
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

## 9. Résultats de la campagne (Dell, exécution RemoteOps 51635339557)

Lancée le 2026-12-24 à 17:33 UTC, terminée le 2026-12-25 à 16:00 UTC (22 h 27), SML `b786ca51`,
workflow `sml50m-smd1-scale-ladder-dell.yml`, runner `dell-t430-remoteops-x64-01`.

**Intégrité, tout vert.** Empreintes v1.1 → v1.3, préfixes, politique et SEEN-v1.3 conformes ;
contrôleur de cohorte `SML_COHORT_NATIVE_MANIFEST_MATCH` ; contrôle résiduel `CLEAN` contre le
mélange cyber S4e (7 fichiers, 105 Mo décodés) et le corpus SEC (5 fichiers, 10,74 Go) : aucune
ligne longue partagée avec un document DEV ou TEST ; porte S2a `dev_q4 = 4,007063135` ; reçus,
tailles et écarts Q4 − F32 conformes. Le palier R0 du Dell redonne au bit près l'essai local de
la section 8 (3,560768011 / 3,714379668) : l'entraînement est déterministe d'une machine à l'autre.

### 9.1 Paliers

| Palier | Octets TRAIN | DEV F32 | DEV Q4 | Q4 − F32 | Débit (év./s) | Durée (entraînement + mesure) |
|---|---:|---:|---:|---:|---:|---:|
| R0 64 Mio | 67 170 105 | 3,560768 | 3,714380 | 0,1536 | 56 920 | 46 min |
| R1 512 Mio | 536 898 407 | 3,658547 | 3,781833 | 0,1233 | 56 740 | 3 h 04 |
| R2 1 Gio | 1 073 798 009 | 3,746751 | 3,881895 | 0,1351 | 56 336 | 5 h 43 |
| R3 complet | 2 132 363 699 | **3,501547** | **3,598295** | 0,0967 | 56 431 | 10 h 55 |

Débit partout au-dessus de 40 000 év./s (pas de contention). Références mesurées en lecture seule
(DEV SMD Q4) : S2a 4,061168, S5h 4,006502, S6 4,008757.

### 9.2 Verdict préenregistré

`SMD1_SCALE_GO` : H1 vrai (R3 − R0 = −0,059 en F32, seuil −0,05), H3 vrai (R3 Q4 3,5983 contre
4,0065 pour la meilleure référence, −0,408), intégrité verte. La règle H2 désigne R0 (64 Mio) comme
plateau, parce que R1 est **moins bon** que R0. Ce n'est pas un plateau mais une courbe non
monotone : R1 (+0,098) et R2 (+0,186) sont moins bons que R0, puis R3 est le meilleur. Le gain de H1
ne dépasse le seuil que de 0,009, sur une seule graine. La composition des préfixes ne l'explique
pas (parts par source stables à ±1 point de 64 Mio au corpus complet, sauf doab 4 → 8 % et usgpo
6 → 3 %).

### 9.3 Panneaux (Q4, bits par octet)

| Panneau | S2a | S5h | S6 | R0 | R1 | R2 | R3 | R3 − meilleure réf. | R3 − R0 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| DEV SMD | 4,0612 | 4,0065 | 4,0088 | 3,7144 | 3,7818 | 3,8819 | **3,5983** | −0,408 | −0,116 |
| anglais | 3,9311 | 3,8013 | 3,7915 | 3,6006 | 3,6407 | 3,7720 | **3,4926** | −0,299 | −0,108 |
| français | 4,5796 | 4,8861 | 4,9487 | 4,2109 | 4,3999 | 4,3481 | **4,0404** | −0,539 | −0,170 |
| code | 5,2628 | 5,3501 | 5,3541 | **4,3826** | 4,5906 | 4,6442 | 4,3887 | −0,874 | +0,006 |
| arxiv | 4,3554 | 4,4338 | 4,3926 | 3,8266 | 3,8786 | 3,7919 | **3,7349** | −0,621 | −0,092 |
| bhl | 3,8637 | 3,6720 | 3,7052 | 3,6488 | 3,6592 | 3,9330 | **3,5736** | −0,098 | −0,075 |
| code-c | 5,8334 | 5,9124 | 5,9470 | 4,9146 | 4,9794 | 5,0007 | **4,8724** | −0,961 | −0,042 |
| code-python | 5,0261 | 5,1168 | 5,1082 | **4,1619** | 4,4293 | 4,4964 | 4,1880 | −0,838 | +0,026 |
| doab | 3,7828 | 3,5977 | 3,5785 | 3,5765 | 3,5823 | 3,8116 | **3,4672** | −0,111 | −0,109 |
| gutenberg | 4,0560 | 3,9026 | 3,8914 | 3,6083 | 3,7006 | 3,8962 | **3,5915** | −0,300 | −0,017 |
| libretexts | 4,0595 | 3,8784 | 3,8806 | 3,6924 | 3,7577 | 3,8792 | **3,5233** | −0,355 | −0,169 |
| oercommons | 3,7080 | 3,5297 | 3,5408 | 3,4870 | 3,5587 | 3,7514 | **3,3850** | −0,145 | −0,102 |
| pes2o | 3,6514 | 3,3611 | **3,3608** | 3,4930 | 3,5072 | 3,7347 | 3,3747 | +0,014 | −0,118 |
| pressbooks | 3,9438 | 3,8127 | 3,8097 | 3,6470 | 3,7078 | 3,8833 | **3,5269** | −0,283 | −0,120 |
| pubmed | 3,8278 | 3,6724 | 3,6920 | 3,4564 | 3,4908 | 3,6559 | **3,3086** | −0,364 | −0,148 |
| regulations | 3,7041 | 3,5559 | 3,5454 | 3,4991 | 3,5335 | 3,6877 | **3,3772** | −0,168 | −0,122 |
| usgpo | 3,6667 | 3,6913 | 3,7123 | 3,3547 | 3,4799 | 3,5882 | **3,2837** | −0,383 | −0,071 |
| DEV S1b (hors domaine) | **4,0071** | 4,1713 | 4,1586 | 4,2452 | 4,1659 | 4,3075 | 4,0246 | +0,018 | −0,221 |

Le panneau commoncorpus-fr est identique au panneau français (seule source française en DEV).

### 9.4 Gains et régressions

- **Gains (R3).** Meilleur que les trois références sur 16 des 17 panneaux SMD (tous sauf peS2o),
  avec 0,10 à 0,96 bit d'avance ; seul R0 fait un peu mieux sur le code (−0,006) et code-python
  (−0,026). Le français gagne le plus avec le volume (−0,170 depuis R0), le DEV S1b
  aussi (−0,221). R3 rejoint S2a sur son propre DEV S1b (+0,018, sous le seuil de 0,05) et
  dépasse S5h et S6 de 0,13 à 0,15. Sur peS2o, R3 approche S5h et S6 (+0,014), qui ont vu 1,2 à
  4,4 Go de peS2o.
- **Régressions préenregistrées.** R3 n'en a aucune. Les 11 signalées viennent des paliers
  intermédiaires : R0 et R1 sur peS2o (+0,13, +0,15) et sur le DEV S1b (+0,24, +0,16), R2 sur bhl,
  doab, oercommons, peS2o, pressbooks, regulations et S1b (+0,07 à +0,37).
- **Lacunes.** Le code ne progresse pas avec 32 fois plus de données (4,3826 → 4,3887) ; code-c
  reste le panneau le plus faible (4,87). Le français reste 0,55 bit derrière l'anglais. La courbe
  non monotone, sur une graine, ne permet pas de dire quel volume suffit.

### 9.5 Plan d'action

1. **Expliquer la courbe non monotone avant toute nouvelle montée en volume.** Rejouer R1 et R2
   avec deux autres ordres de fichiers (environ 17 h sur le Dell) et publier les courbes
   d'apprentissage `metrics-*.tsv` dans le journal du workflow (aujourd'hui seulement dans
   l'artefact). Si l'écart tient, chercher la cause côté optimiseur (pas d'apprentissage fixe sur un
   seul passage, collisions de pages) plutôt que côté données.
2. **Code** : 4,5 % du TRAIN (92 Mio au complet) ne suffit pas. Préparer une v1.4 avec davantage
   de C et de Python sous licence permissive, déjà-vu contrôlé comme en v1.3, et un palier dédié.
3. **Français** : 17,5 % du TRAIN après la quarantaine. Récupérer des sources françaises aux droits
   établis (domaine public daté, Licence ouverte) pour remonter vers 30 %.
4. **R3 devient candidat de référence SMD**, non promu : poids privés restés sur le Dell
   (`~/sml-artifacts/sml50m-smd1-v13-full-b786ca510d44`) ; la promotion est une décision séparée
   du propriétaire.
5. **TEST** : toujours scellé. Le contrôle résiduel est maintenant `CLEAN` ; il manque la
   confirmation d'Astra et d'Iris qu'aucune autre donnée n'a servi avant de proposer de déclarer
   le TEST indépendant. Son ouverture reste une décision séparée.
6. **Prolonger S2a ou S6** demande toujours un mode « continuation sur nouveau corpus »
   (`open_verified_parent` lie un parent à son manifeste).


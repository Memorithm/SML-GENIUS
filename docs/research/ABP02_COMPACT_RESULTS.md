# ABP-02-P4 — résultats : table compacte et mises à jour par masques

Date : 15 décembre 2026, Europe/Paris. Base de développement et contrôle P3 :
`62f77fc02b622528da8ecc7ac86c0964219190d7` (PR #1271).

## 1. Résultat et décision

La variante **compacte conditionnelle** est exacte et plus rapide que P3 dans
les **162 comparaisons de médianes** de cette campagne. Son rapport de durée
à P3 va de **0,5094 à 0,9637**, soit une réduction descriptive de **3,63 % à
49,06 %** selon le groupe. La table passe de **8 184 à 4 096 octets** sur l'ABI
capturée, une réduction de 49,9511 %.

La variante **compacte à masques** conserve les mêmes résultats, mais son
intérêt varie : elle améliore la variante conditionnelle dans **93 groupes**
et la ralentit dans **69 groupes**. Elle est favorable dans les 54 groupes R16
et dans les 54 groupes de largeur 4096 ; ces sous-ensembles se recouvrent.

**Aucune des deux variantes ne rattrape le contrôle dense : leurs 162 rapports
de médianes au dense restent tous supérieurs à 1.** Les rapports vont de
2,4331 à 20,2021 pour le compact conditionnel, de 3,8116 à 13,3771 pour les
masques. Le contrôle dense n'est pas déclaré optimal parmi tous les noyaux.

**Décision : conserver les deux variantes exactes et leurs preuves dans la
recherche.** La variante conditionnelle fournit une référence compacte utile ;
les masques restent une option dont les conditions d'intérêt doivent être
confirmées. Aucun sélecteur adaptatif n'est ajouté d'après ces mêmes données,
aucune promotion vers le modèle ni affirmation d'accélération 25B n'est faite.

Sources : [analyse intégrale](evidence/abp02-p4/summary.json),
[recalcul indépendant](evidence/abp02-p4/independent-recalculation.json) et
[coûts vérifiés](evidence/abp02-p4/logical-costs.json).

## 2. Code ajouté et contrat exact

Le [moteur compact](../../crates/sml-core/tests/support/abp02_compact.rs) est
privé à la cible de recherche `abp02_posit`. Il reçoit les mêmes huit plans
booléens Posit8/2022, es=2 : L=0..4096, N=1..256, K=1..N. Les scores sont des
entiers i128 exacts de facteur 2^-48. NaR et le padding invalide sont rejetés
à l'ingestion ; les égalités sont départagées par l'indice croissant.

La table P3 utilise Option<i64>. La nouvelle table contient 511 i64 et un rayon,
avec `i64::MIN` pour une arête vide. Le marqueur reste distinct du delta zéro
valide de 0x81. Son constructeur vérifie directement les intervalles P1,
leur inclusion et leur extrémité commune, puis détruit cette table temporaire.
Tout delta fini a un module au plus 2^49 ; il ne peut égaler le marqueur.

Les deux variantes compactes partagent un sélecteur avec paramètre const.
Toutes deux conservent le décodage de requête de P3, les visites de plans,
les seuils et le rejet strict. L'intervalle initial est [-B,B], avec
B=(somme_i |q_i|)<<48. Les coordonnées q_i=0 sont sautées en priorité, puis
les deltas nuls. Préfixes et consultations restent effectués avant ces sauts.

Le produit est calculé après élargissement des deux opérandes en i128.
La variante conditionnelle ajoute le produit positif à la borne basse et le
négatif à la borne haute. La variante à masques utilise :

```rust
let mask = adjustment >> 127;
row.low += adjustment & !mask;
row.high += adjustment & mask;
```

Le masque est 0 ou -1 et partage l'ajustement entre les deux extrémités, avec
une contribution nulle. L'ajustement peut dépasser i64 : son module extrême
est 2^96+2^48. Le calcul du masque doit donc conserver les 128 bits. Les bornes
restent dans le domaine i128 admis, jusqu'à +/-2^108 pour L=4096.

Cette écriture n'établit pas l'absence de branche dans le code machine. La
variante conditionnelle et la variante à masques gardent aussi les sauts de
zéros. La comparaison au P3 historique inclut le changement de table, la
vérification supplémentaire du constructeur, l'organisation de l'auxiliaire
et une structure de compteurs plus grande. Elle n'isole pas causalement le
seul effet du cache ou d'une instruction.

La [preuve de conservation](evidence/abp02-p4/source-preservation.json) vérifie
six fichiers historiques identiques et trois préfixes P3 intacts. Seules les
déclarations de modules enfants sont ajoutées aux trois fichiers P3. Les
manifestes P2/P3 sont complétés pour couvrir les descendants désormais compilés.
Le [rapport P3](ABP02_DELTA_RESULTS.md#7-preuves-recalcul-et-rejeu) précise son
commit de rejeu historique ; ses preuves ne sont pas remplacées.

## 3. Protocole, corpus et déroulement

Le [protocole](ABP02_COMPACT_PROTOCOL.md) a été
[enregistré à 23:55:46 UTC le 14 décembre](https://github.com/Memorithm/SML-GENIUS/issues/1244#issuecomment-7718015445),
soit le 15 décembre à 00:55:46 Europe/Paris. Son SHA256 est
`417868ce61effcc5dbd0994b7e73d435e8cf5e077cb2f3e9dafba997837ceb92`.
L'analyse externe et son auto-contrôle synthétique avaient également été
préparés avant capture. Les quatre contrôles négatifs ont précédé l'essai.

La campagne unique s'est déroulée de **23:56:32 à 23:57:20 UTC** le 14 décembre,
soit **00:56:32 à 00:57:20 Europe/Paris** le 15 décembre. Trois processus frais,
aucune substitution, aucun calibrage adaptatif, aucune capture supplémentaire
et aucun filtrage d'échantillon après observation. Les quatorze fichiers de la
fermeture de sources sont identiques avant/après capture.

Les [métadonnées](evidence/abp02-p4/metadata.txt) indiquent Linux 6.18.64 x86_64,
CPU exposé AMD EPYC 9V74 80-Core Processor, Rust 1.89.0 et LLVM 20.1.7. Affinité
sur le CPU 0, premier autorisé ; un thread, 256 Mio de mémoire virtuelle,
60 s puis 5 s avant arrêt forcé par processus. L'exclusivité physique de l'hôte
n'est pas vérifiée. Aucune autre compilation de cette tâche pendant la capture.
Compilation portable, opt-level=3, débordements vérifiés, sans target-cpu=native.

Le corpus P2 reste inchangé : deux graines figées, N=12, L=64/129/4096,
K=1/3/12, soit 18 cellules. Les neuf largeurs historiques sont générées avant
filtrage pour préserver le flux aléatoire. R16 conserve q0 et quinze requêtes
supplémentaires du générateur déclaré. Corpus et oracle sont hors chronomètre.

| Bras | Implémentation mesurée |
|---|---|
| A | P3 différentiel original (`delta`) |
| B | Table compacte, mise à jour conditionnelle (`compact_branch`) |
| C | Table compacte, mise à jour par masques (`compact_mask`) |
| D | Contrôle dense exact P2 (`dense`) |

| Scénario | Travail inclus dans la durée |
|---|---|
| `prepared_r1` | Une sélection, décodage de requête, allocations internes et classement ; plans et tables préparés auparavant |
| `lifecycle_r1` | Table propre au bras, admission/packing, sélection et destruction des entrées |
| `lifecycle_r16` | Une table et une banque, seize requêtes admises/sélectionnées et destruction des entrées |

Les quatre bras utilisent le même Vec<Captured4>, préalloué hors chronomètre.
Toutes les sorties et leurs compteurs restent vivants jusqu'après mesure.
Vérification et destruction des sorties sont hors chronomètre. R16 est une
durée de session complète, pas seize observations de latence indépendantes.

Les ordres ABDC, BCAD, CDBA, DACB sont parcourus selon le calendrier figé :
deux quadruplets de chauffe puis huit mesurés. Chaque bras occupe chaque
position deux fois en mesure ; chaque paire est équilibrée dans son ordre
relatif, ainsi que chaque adjacence dirigée interne. Les transitions entre
quadruplets et les 24 permutations possibles ne sont pas toutes équilibrées.

| Périmètre | Mesures | Chauffes | Observations | Classements complets vérifiés |
|---|---:|---:|---:|---:|
| Un processus | 1 728 | 432 | 2 160 | 12 960 |
| Trois processus | 5 184 | 1 296 | 6 480 | 38 880 |

Les trois codes de sortie valent 0. Le harnais compare chaque indice et chaque
score à l'oracle indépendant avant d'émettre l'observation. Les journaux
contiennent ensuite une trace FNV64 non cryptographique, pas les listes
complètes id+score observées. L'analyse externe reconstruit 96 classements
attendus, soit 1 152 scores exacts, et contrôle les 6 480 traces répétées.
Elle ne remplace pas la comparaison intégrale effectuée dans Rust.

## 4. Durées : comparaison simultanée des quatre bras

Chaque rapport divise deux médianes de huit durées du même processus, de la
même cellule et du même scénario. Les 162 groupes ne sont pas fusionnés en un
débit global. **Un rapport supérieur à 1 signifie que le numérateur est plus
lent.** Les bornes ci-dessous sont les minimums et maximums des rapports
observés, sans interprétation en intervalle de confiance.

| Rapport des médianes | Numérateur plus rapide | Égal | Plus lent | Min–max |
|---|---:|---:|---:|---:|
| B / A — compact conditionnel / P3 | 162 | 0 | 0 | 0,5094–0,9637 |
| C / B — masques / compact conditionnel | 93 | 0 | 69 | 0,5750–1,7566 |
| C / A — masques / P3 | 107 | 0 | 55 | 0,3447–1,2341 |
| C / D — masques / dense | 0 | 0 | 162 | 3,8116–13,3771 |
| B / D — compact conditionnel / dense | 0 | 0 | 162 | 2,4331–20,2021 |
| A / D — P3 / dense | 0 | 0 | 162 | 3,5719–24,6479 |

### Où les masques sont favorables

Les sous-ensembles suivants étaient définis par le corpus et les scénarios.
Ils décrivent la capture ; ils ne servent pas à choisir puis mesurer à nouveau
une politique adaptative sur les mêmes données.

| Sous-ensemble | Comparaisons C/B | C plus rapide | C plus lent | Rapports min–max |
|---|---:|---:|---:|---:|
| prepared_r1 | 54 | 21 | 33 | 0,6491–1,7566 |
| lifecycle_r1 | 54 | 18 | 36 | 0,6506–1,6628 |
| lifecycle_r16 | 54 | 54 | 0 | 0,5750–0,7473 |
| L=64 | 54 | 18 | 36 | 0,6490–1,7425 |
| L=129 | 54 | 21 | 33 | 0,5750–1,7566 |
| L=4096 | 54 | 54 | 0 | 0,6420–0,9001 |

Les gains dans R16 et à L=4096 sont un motif d'étude supplémentaire. Ces temps
ne fournissent aucun compteur matériel permettant d'attribuer le résultat à
la prédiction de branche, aux caches ou à l'ordonnancement des instructions.

### Dispersion des mesures conservée

Les huit mesures de chaque groupe donnent 1 296 quadruplets, donc 1 296 paires
pour chacune des six comparaisons. Les rapports de durées appariées diffèrent
des rapports de médianes et sont conservés séparément :

| Rapport apparié | Numérateur plus rapide | Égal | Plus lent | Min–max |
|---|---:|---:|---:|---:|
| B / A — compact conditionnel / P3 | 1194 | 0 | 102 | 0,1156–10,2469 |
| C / B — masques / compact conditionnel | 774 | 0 | 522 | 0,0992–27,1068 |
| C / A — masques / P3 | 888 | 2 | 406 | 0,0815–14,0751 |
| C / D — masques / dense | 3 | 0 | 1293 | 0,0731–290,4473 |
| B / D — compact conditionnel / dense | 7 | 0 | 1289 | 0,1116–98,2532 |
| A / D — P3 / dense | 4 | 0 | 1292 | 0,1292–75,0652 |

Les deux égalités C/A sont conservées. Les inversions ponctuelles face au dense
et les rapports extrêmes ne sont pas présentés comme des accélérations
reproductibles. La campagne utilise un hôte partagé et des panneaux synthétiques
connus ; aucun test de supériorité statistique n'est ajouté après observation.

Le [recalcul indépendant](evidence/abp02-p4/independent-recalculation.json),
écrit séparément à partir des journaux, retrouve exactement les 648 lignes de
durée par bras, les 972 comparaisons de médianes et les 7 776 rapports appariés
produits par l'analyse externe.

## 5. Coûts logiques et mémoire

Les [comptes qualifiés](evidence/abp02-p4/logical-costs.json) ci-dessous concernent
les 54 configurations q0 des deux panneaux, avec les neuf largeurs historiques,
pour chaque mode/variante. Ils ne décrivent pas les quinze autres requêtes R16.

| Mode | Variante | Produits | Additions de bornes | Décalages de masque | AND | NOT |
|---|---|---:|---:|---:|---:|---:|
| Full | Conditionnelle | 2 680 764 | 2 680 764 | 0 | 0 | 0 |
| Full | Masques | 2 680 764 | 5 361 528 | 2 680 764 | 5 361 528 | 2 680 764 |
| Pruned | Conditionnelle | 2 501 872 | 2 501 872 | 0 | 0 | 0 |
| Pruned | Masques | 2 501 872 | 5 003 744 | 2 501 872 | 5 003 744 | 2 501 872 |

Les produits, visites, consultations et sauts de zéros égalent P3 ligne par
ligne. Avec Q coordonnées non nulles, V visites et Z arêtes terminales nulles
visitées avec q non nul : produits=QV-Z ; sauts de requête=(L-Q)V ; sauts de
delta=Z. La somme de ces trois comptes vaut LV mises à jour de préfixe.

Les deux variantes compactes ont toujours 2 501 872 produits en Pruned, contre
336 456 pour le dense sur ces panneaux, soit 7,4360 fois plus. P4 n'a pas réduit
ce compteur par rapport à P3 ; il a modifié la représentation et les opérations
de mise à jour. Ajouter des opérations logiques ne prédit pas directement le
temps, comme le montrent les résultats variables de la variante à masques.

| Objet | Charge utile sur l'ABI capturée |
|---|---:|
| DeltaTable P3 | 8 184 octets |
| CompactTable P4 | 4 096 octets |
| DecodeTable dense | 2 048 octets |
| DeltaCost | 200 octets |
| CompactCost | 224 octets |
| DenseCost | 96 octets |
| Un emplacement Captured4 | 256 octets |

La réduction de table vaut `(1 - 4096/8184)*100 = 49,9511 %`. Elle ne mesure
pas la réduction totale de mémoire du processus. Les seize emplacements de
résultat R16 représentent nominalement 4 096 octets, hors vecteurs de scores
alloués séparément. Préfixes, valeurs décodées, candidats, entrées, pile et
allocateur restent distincts. Aucune mesure de RSS, trafic DRAM ou énergie.

## 6. Qualification et contrôles négatifs

Le [journal préalable du binaire mesuré](evidence/abp02-p4/qualification.txt)
rapporte **36 tests réussis, aucun échec et trois captures ignorées**. P4 ajoute
neuf groupes de qualification et deux tests du harnais sans chronomètre.

L'auxiliaire de mise à jour utilisé par les sélecteurs est contrôlé sur les
255 requêtes finies x 509 deltas finis : **129 795 couples par variante**.
Parmi ces couples, 763 ajustements sont nuls et 10 864 dépassent l'intervalle
i64. Les témoins comprennent +/-2^96 et +/-(2^96+2^48).

La qualification contrôle les 511 préfixes, les 509 arêtes finies et la
séparation NaR/zéro ; chaque frontière avant/après rejet, seuil, survivant et
classement est comparé aux complétions indépendantes et aux références P1/P3/
dense. Les 765 configurations scalaires par mode/variante utilisent une banque
fixe contenant chaque code fini une fois, pas toutes les banques possibles.
Les panneaux, queues de mots, signes, annulations, zéros, égalités, permutations,
deux admissions, erreurs et domaine N=256/L=4096 sont couverts.

| Mutation prévue | Compilation | Groupes en échec sur 9 | Sortie |
|---|---|---:|---:|
| Signe calculé après troncature i64 | Réussie | 7 | 101 |
| Destinations des deux masques inversées | Réussie | 7 | 101 |
| Delta fini nul de 0x81 remplacé par 1 | Réussie | 7 | 101 |
| Arête NaR stockée à zéro | Réussie | 1 | 101 |

La dernière mutation est détectée par le test exhaustif de table. Les sélecteurs
admis n'atteignent pas NaR, puisque l'ingestion le rejette auparavant. Les
[mutations exactes, commandes et empreintes](evidence/abp02-p4/mutations.json)
et chaque diagnostic sont conservés. Les sources de travail sont restées intactes.

Le premier hook complet a réussi sur la base de capture (3 346 tests, aucun
échec). La branche principale ayant ensuite intégré SML-TUTOR R8k, P4 a été
reporté sans conflit sur `865d1c98f142eb472268ab2e2cd04831b935604a`. Les quatorze
empreintes de la capture sont restées identiques ; aucun essai de performance
n'a été répété. Le [premier reçu](evidence/abp02-p4/validation-before-main-update.json)
et son [journal](evidence/abp02-p4/validation-before-main-update.log.gz) sont conservés.

Le hook versionné `.githooks/pre-push` a alors été exécuté de nouveau sur le
workspace complet avant publication : formatage, Clippy et tests réussis,
sortie 0. Début `2026-12-15T00:05:20Z`, fin `2026-12-15T00:16:26Z`.
Les 370 cibles Cargo rapportent **3 351 tests réussis, aucun échec
et 19 tests ignorés**. Les 4 rejeux internes supplémentaires sont recensés
séparément, sans double comptage. Le [reçu détaillé](evidence/abp02-p4/validation.json)
et le [journal complet compressé](evidence/abp02-p4/validation.log.gz) conservent
les commandes, environnement, sources et comptes. Ce reçu porte sur les contrôles
locaux ; la CI du commit publié reste une condition distincte de fusion.

## 7. Preuves et rejeu

- [Processus 0](evidence/abp02-p4/process-0.txt),
  [processus 1](evidence/abp02-p4/process-1.txt),
  [processus 2](evidence/abp02-p4/process-2.txt).
- [Empreintes des sources](evidence/abp02-p4/source-SHA256SUMS) et
  [empreintes de toutes les preuves](evidence/abp02-p4/SHA256SUMS).
- [Observations](evidence/abp02-p4/observations.csv),
  [durées par groupe](evidence/abp02-p4/duration-groups.csv),
  [comparaisons de médianes](evidence/abp02-p4/comparison-groups.csv),
  [rapports appariés](evidence/abp02-p4/paired-ratios.csv).
- [Oracle régénéré](evidence/abp02-p4/oracle.json),
  [enregistrement prospectif](evidence/abp02-p4/protocol-registration.json).

SHA256 du binaire exécuté :
`2ab5759f4e7cf27ff075ce6e06c0434478555b1262117e5c50961bab2b160324`.
Cette identité décrit le binaire mesuré ; elle ne promet pas une reconstruction
binaire identique sur un autre système. Les scripts temporaires d'analyse ne
sont pas des dépendances du moteur Rust. Toutes les valeurs nécessaires au
recalcul des statistiques sont conservées dans les journaux et tableaux.

Pour rejouer la surface historique P4, utiliser un checkout détaché du commit
`a686e6ce146da49822cf64a6ceb87c131754f31e` avec Rust 1.89.0. Ce commit conserve
la fermeture originale de quatorze fichiers. Les versions ultérieures des
scripts incluent les nouveaux descendants compilés et ne remplacent pas cette
identité historique. Depuis un clone du dépôt :

```bash
ABP4_REPLAY_ROOT=$(mktemp -d /tmp/sml-abp02-p4-replay.XXXXXX)
git worktree add --detach "$ABP4_REPLAY_ROOT/repo" \
  a686e6ce146da49822cf64a6ceb87c131754f31e
cd "$ABP4_REPLAY_ROOT/repo"
sha256sum --check docs/research/evidence/abp02-p4/source-SHA256SUMS
bash scripts/research/abp02-compact-capture.sh --local-diagnostic \
  "$(rustup which --toolchain 1.89.0 rustc)" \
  "/tmp/abp02-p4-$(date +%Y%m%d-%H%M%S)-$$"
```

Le script exige un dossier nouveau hors dépôt. Ce nouveau diagnostic ne
remplace aucune preuve de la campagne présente. Toute exécution distante sur
une machine Memorithm doit passer par RemoteOps.

## 8. Réemploi et prochaine question

Le corpus, l'oracle signé, le contrôle dense et la qualification des frontières
P3 sont réemployés effectivement. Les manifestes des captures historiques ont
été étendus pour garder une fermeture de sources complète après ajout de P4.
Les tests de masques sur produits dépassant i64 protègent aussi un éventuel
réemploi de l'auxiliaire dans un noyau compatible.

Le contrat i128 exact reste différent des noyaux historiques qui arrondissent
leurs opérations Posit. Un raccord à SciRust, FLAT-ATTENTION ou NNIS exige sa
propre qualification du même contrat ; aucun raccord externe n'est annoncé ici.

La prochaine question est la réduction du travail par coordonnée ou son
regroupement, puisque même les variantes plus rapides gardent davantage de
produits que le dense sur les panneaux étudiés. Cette direction est une
hypothèse de développement, pas une accélération déjà mesurée. Les fichiers
P3 et P4 et leurs résultats restent des références figées pour la comparaison.

## Sources primaires

- Memorithm/SML-GENIUS, 15 décembre 2026 (Europe/Paris) :
  [protocole P4](ABP02_COMPACT_PROTOCOL.md),
  [source du moteur](../../crates/sml-core/tests/support/abp02_compact.rs),
  [qualification](../../crates/sml-core/tests/support/abp02_compact_qualification.rs),
  [harnais](../../crates/sml-core/tests/support/abp02_compact_timing.rs) et preuves
  liées ci-dessus ; [résultats P3](ABP02_DELTA_RESULTS.md).
- Posit Working Group, 2 mars 2022,
  [Standard for Posit Arithmetic](https://posithub.org/docs/posit_standard-2.pdf).
- Rust Reference, [opérateurs entiers](https://doc.rust-lang.org/reference/expressions/operator-expr.html),
  Rust std [black_box](https://doc.rust-lang.org/std/hint/fn.black_box.html) et
  [Instant](https://doc.rust-lang.org/std/time/struct.Instant.html), consultés
  le 15 décembre 2026 ; compilateur de l'essai figé en version 1.89.0.

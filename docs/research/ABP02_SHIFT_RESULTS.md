# ABP-02-P5 — décalages signés exacts : qualification et résultat négatif de vitesse

Date : 15 décembre 2026, Europe/Paris. Base de capture :
`a686e6ce146da49822cf64a6ceb87c131754f31e` (P4, PR #1272).

**Décision : conserver P5 comme variante de recherche qualifiée.** Sur les
162 groupes de cette capture, sa médiane est supérieure à celle du contrôle
P4 conditionnel et à celle du contrôle dense exact. Aucun aiguillage du modèle
ni remplacement de moteur par défaut n'est introduit.

P5 reconstruit exactement chaque ajustement de borne par des décalages signés,
avec zéro multiplication générale dans cet auxiliaire. Sa table occupe
2 056 octets sur l'ABI observée, contre 4 096 pour P4. Les coûts de décodage
des descripteurs et d'accumulation sont explicitement comptés. La diminution
de la table et des produits ne démontre pas une accélération ou une économie
d'énergie.

## 1. Provenance et surfaces livrées

Le [protocole complet](ABP02_SHIFT_PROTOCOL.md) et les empreintes des dix-sept
fichiers ont été [enregistrés dans #1244](https://github.com/Memorithm/SML-GENIUS/issues/1244#issuecomment-7728441133)
le **15 décembre 2026 à 08:22:33 UTC**, soit 09:22:33 à Paris, avant la capture.

- Protocole SHA256 : `957268e6d1cb7d0ac6c2c6011f626e84033c662cb286e9498a08c5949695d1b3`.
- Binaire mesuré SHA256 : `74ebc7a68b7a6c549ebb215df20cf3f4d8864bf2e84d757f33124198691bb65d`.
- Script complet : **08:22:53–08:24:09 UTC**, soit **09:22:53–09:24:09 à Paris**.
  Cet intervalle comprend compilation, qualification et trois processus.
- Les trois processus se terminent avec le code **0**, à leur premier essai.
- Les sources gelées sont identiques avant et après la capture.

Le nouveau moteur est dans
[`abp02_shift.rs`](../../crates/sml-core/tests/support/abp02_shift.rs), sa
qualification dans
[`abp02_shift_qualification.rs`](../../crates/sml-core/tests/support/abp02_shift_qualification.rs),
et le harnais dans
[`abp02_shift_timing.rs`](../../crates/sml-core/tests/support/abp02_shift_timing.rs).
Le [script de capture](../../scripts/research/abp02-shift-capture.sh) conserve
les sources, les commandes, les dates, les diagnostics et les codes de sortie.

Ces modules restent privés à la cible de recherche `abp02_posit`. Les douze
corps Rust historiques P1/P2/P3/P4 sont préservés octet pour octet ; trois
fichiers P4 reçoivent seulement des appendices de **60, 67 et 114 octets**.
Les listes de sources des scripts P2/P3/P4 incluent leurs nouveaux descendants.
Le rejeu historique P4 est épinglé à son ancien commit, avec son manifeste
original. Les preuves antérieures ne sont pas remplacées.

## 2. Contrat exact et représentation

Le contrat demeure Posit8/2022, `es=2`, largeur L=0..4096, banque N=1..256,
K=1..N. Les données restent huit plans booléens par vecteur. L'ingestion
rejette NaR et les bits de padding non nuls. Les scores sont des entiers i128
de facteur `2^-48`, classés par score décroissant puis indice croissant.
Cette étude de sélection exacte ne constitue pas un modèle d'attention complet.

Pour chaque arête de préfixe, P5 remplace `q * delta` par

\[
\delta=\sum_{j=1}^{t}s_j2^{e_j},\qquad
q\delta=\sum_{j=1}^{t}s_j(q\ll e_j),\qquad
s_j\in\{-1,+1\},\ t\leq4,\ e_j\leq48.
\]

Le `u32` privé contient quatre champs de sept bits, chacun avec six bits
d'exposant et un signe. Trois autres bits donnent le nombre de termes ; le
bit 31 distingue l'arête vide. Le zéro fini est le descripteur nul. Les termes
NAF sont ordonnés par exposant croissant et non adjacents. La table est
construite directement depuis les intervalles P1 ; le temps de construction
est inclus dans les scénarios lifecycle.

L'analyse préparatoire a été
[archivée avant P5](https://github.com/Memorithm/SML-GENIUS/issues/1244#issuecomment-7718904068).
Sa source Rust et sa sortie ont été récupérées et reproduites octet pour octet
dans cette session. La qualification du moteur constate :

| Nombre minimal de termes | Arêtes finies |
|---:|---:|
| 0 | 1 |
| 1 | 401 |
| 2 | 87 |
| 3 | 15 |
| 4 | 5 |
| **Total** | **509** |

Il existe **166 deltas distincts**. Cinq arêtes exigent quatre termes ; par
exemple `-316669952 = 2^21 + 2^24 - 2^26 - 2^28`. La qualification utilise une
construction indépendante par masques de `3*n` et `n`, puis une récurrence
optimale sur 939 états. Une autre analyse utilise un décodage par normalisation
des octets, les complétions directes et une énumération des représentations
d'au plus trois puissances signées. Elle confirme ces cinq contre-exemples.

Le noyau élargit q en i128 avant les décalages et forme la somme complète avant
de choisir l'extrémité de l'intervalle à modifier. Avec `|q|<=2^48`, chaque
terme a un module au plus `2^96` ; quatre termes donnent la borne conservatrice
`2^98` pour toute somme partielle. La racine du score est bornée par `2^108`.
L'ensemble tient dans i128. La qualification vérifie en outre les maxima
effectifs `2^96` pour un terme et `2^96+2^48` pour une somme partielle ou un
ajustement final. `checked_shl` seul ne prouve pas l'absence de bits de valeur
perdus ; la preuve de capacité et les comparaisons exactes sont nécessaires.

## 3. Qualification observée

La cible autonome complète, compilée avec Rust 1.89.0, `-D warnings`,
`opt-level=3` et `overflow-checks=yes`, passe sous 256 Mio et 60 secondes :

**47 tests réussis, 0 échec, 4 captures ignorées ; 10,50 secondes observées.**

P5 apporte neuf groupes de qualification et deux tests du harnais sans
lecture de l'horloge. Les tests incluent :

- les **129 795 couples** des 255 requêtes finies avec les 509 arêtes, en
  exécutant l'auxiliaire réel ; 763 résultats nuls et 10 864 hors i64 ;
- tous les descripteurs, leur poids minimal, les bits inutilisés, l'arête nulle
  `0x81`, NaR `0x80` et les erreurs de profondeur/préfixe ;
- chaque borne avant/après rejet, seuil, ensemble retenu et classement final,
  confrontés aux complétions indépendantes, à P4, P3, P1 et au dense ;
- 765 configurations de banque scalaire fixe par mode Full/Pruned et 54
  configurations de panneaux figés par mode ; signes, annulations, égalités
  tardives, permutations, dernières coordonnées et mots incomplets ;
- les deux voies d'ingestion, les erreurs, les largeurs nulles et le domaine
  maximal N=256/L=4096, jusqu'aux scores `+/-2^108` ;
- les trois bras du harnais, les scénarios, les seize requêtes R16, les sorties
  incomplètes ou corrompues, les coûts, les sommes contre les maxima et l'ordre
  fixe de passage.

Cette couverture finie n'est pas une énumération de toutes les banques possibles.

### Contrôles négatifs prescrits

Les quatre copies mutées compilent avec succès. Les tests P5 détectent chacune
d'elles et se terminent avec le code 101 ; les sources réelles restent intactes.

| Mutation | Tests P5 en échec / 9 |
|---|---:|
| Terme négatif ajouté au lieu d'être soustrait | 7 |
| Quatrième terme omis dans l'auxiliaire | 7 |
| Delta fini nul `0x81` remplacé par 1 | 8 |
| Arête NaR vide remplacée par zéro | 1 |

Le dernier contrôle est détecté par le test de table ; l'ingestion empêche
normalement NaR d'atteindre les sélecteurs. Les substitutions, sources mutées,
empreintes et journaux sont conservés dans le dossier des preuves.

## 4. Capture et recomputation

Environnement exposé : Linux 6.18.64, x86_64, AMD EPYC 9V74 80-Core Processor,
Rust 1.89.0, LLVM 20.1.7. Un thread, affinité sur le premier CPU autorisé (0),
256 Mio de mémoire virtuelle et 60 secondes par processus, puis 5 secondes
avant arrêt forcé. Aucun `target-cpu=native`, changement de service ou de
gouverneur. Aucun autre build de cette tâche pendant la capture. L'exclusivité
physique de l'hôte partagé n'est pas vérifiée. Aucune opération sur une machine
Memorithm distante n'a été exécutée ; ce contrôle relève de RemoteOps.

Trois bras contemporains : A=P4 conditionnel, B=P5 décalages, C=dense exact.
Les deux graines P2, N=12, L=64/129/4096 et K=1/3/12 donnent 18 cellules.
Chaque cellule utilise `prepared_r1`, `lifecycle_r1`, `lifecycle_r16`. Les
scénarios lifecycle incluent la table propre au bras, l'ingestion/packing et
la destruction des entrées. Les résultats restent vivants jusqu'après l'arrêt
de l'horloge ; leurs allocations internes demeurent chronométrées.

Les six permutations fixées sont parcourues deux fois pour douze mesures,
après deux triplets de chauffe, dans chacun des trois processus. Chaque bras
occupe chaque position quatre fois ; précédences et adjacences dirigées sont
équilibrées à l'intérieur des triplets. Les transitions entre triplets ne
bénéficient pas de cette garantie.

| Quantité | Observée |
|---|---:|
| Observations, chauffes comprises | 6 804 |
| Mesures conservées | 5 832 |
| Chauffes conservées et exclues des statistiques de durée | 972 |
| Classements complets comparés dans Rust | 40 824 |
| Groupes processus/cellule/scénario | 162 |
| Mesures par bras dans chaque groupe | 12 |
| Paires par comparaison | 1 944 |
| Enregistrements de coûts | 486 |

Les deux analyseurs préparés avant capture concordent exactement : 486 lignes
de durées, 486 rapports de médianes et 5 832 rapports appariés. Ils régénèrent
96 requêtes, 1 152 scores et les 6 804 traces FNV. Le second recalcule aussi
288 sélections depuis les intervalles des complétions, puis vérifie les coûts
des 486 enregistrements, y compris toutes les requêtes R16.

Les journaux contiennent FNV64, **pas les listes observées complètes** d'indices
et de scores. L'égalité intégrale est vérifiée dans le harnais Rust avant chaque
ligne de résultat. La reconstruction externe ne transforme pas cette trace
non cryptographique en preuve sans collision. Les sommes, médianes et rapports
sont calculés en entiers ou fractions exactes avant affichage décimal.

## 5. Résultat de durée

Un ratio est la durée du numérateur divisée par celle du dénominateur ; **un
ratio supérieur à 1 indique un ralentissement**. Chaque médiane porte sur les
douze mesures d'un bras, dans un même processus, une même cellule et un même
scénario.

| Comparaison | Médianes plus rapides | Égales | Plus lentes | Min–max des ratios |
|---|---:|---:|---:|---:|
| P5 / P4 conditionnel | 0 | 0 | 162 | 1,375109–3,021248 |
| P5 / dense | 0 | 0 | 162 | 6,445549–50,742849 |
| P4 conditionnel / dense | 0 | 0 | 162 | 2,907368–27,422347 |

P5 présente donc une médiane **37,51 % à 202,12 % plus élevée** que P4 dans ces
groupes. Les trois scénarios sont tous défavorables :

| Scénario | Groupes | Rapports P5/P4, min–max |
|---|---:|---:|
| Préparé, une requête | 54 | 1,375109–2,723059 |
| Cycle complet, une requête | 54 | 1,628580–3,021248 |
| Cycle complet, seize requêtes | 54 | 1,630085–2,007783 |

Chaque largeur présente aussi 54 groupes défavorables. Les partitions par
largeur, scénario, K et processus se recouvrent ; elles ne s'additionnent pas.
Les rapports de médianes de cellules hétérogènes restent descriptifs et ne
sont pas un débit global.

Les valeurs appariées individuelles, y compris leur dispersion, restent
intégralement conservées :

| Comparaison | Paires plus rapides | Égales | Plus lentes | Min–max |
|---|---:|---:|---:|---:|
| P5 / P4 | 23 | 0 | 1 921 | 0,390593–11,404728 |
| P5 / dense | 2 | 0 | 1 942 | 0,882613–154,378479 |
| P4 / dense | 4 | 0 | 1 940 | 0,522791–67,056731 |

Aucun échantillon lent n'est filtré et aucun processus n'est remplacé. Les
captures P2/P3/P4 historiques ne sont pas utilisées comme témoins actuels.
La campagne est descriptive sur un corpus synthétique connu et un hôte
partagé. Elle ne constitue pas un test de supériorité statistique universelle.

## 6. Opérations et mémoire

Les nombres suivants portent sur **une invocation de chacune des 18 cellules**
par scénario, avec les compteurs du processus 0, identiques dans les trois
processus. R16 utilise ses seize vraies requêtes ; il ne multiplie pas q0 par
seize. `prepared_r1` et `lifecycle_r1` ont les mêmes opérations de sélection,
avec des coûts de construction/ingestion différents dans leur durée.

| Opération | R1, P4 | R1, P5 | R16, P4 | R16, P5 |
|---|---:|---:|---:|---:|
| Produits généraux de borne | 2 314 880 | 0 | 36 750 782 | 0 |
| Additions de borne | 2 314 880 | 2 314 880 | 36 750 782 | 36 750 782 |
| Décalages arithmétiques de termes | 0 | 4 274 155 | 0 | 68 066 052 |
| Additions de termes | 0 | 1 962 432 | 0 | 31 238 443 |
| Soustractions de termes | 0 | 2 311 723 | 0 | 36 827 609 |
| Décalages de descripteur | 0 | 6 589 035 | 0 | 104 816 834 |
| AND de descripteur | 0 | 10 863 190 | 0 | 172 882 886 |

P5 exécute en moyenne **1,84638 terme par ajustement en R1** et **1,85210 en
R16** sur ces visites. Il conserve les consultations d'intervalle, les mots
visités et les décisions d'élagage de P4. Le dense effectue respectivement
308 808 et 4 940 928 produits de score ; il ne parcourt pas les huit frontières
des préfixes.

Les panneaux de qualification q0, qui couvrent neuf largeurs, sont distincts
de ces cellules chronométrées. Leur agrégat Pruned compte 2 501 872 ajustements,
4 631 280 termes et zéro produit de borne P5. Les agrégats Full et Pruned sont
conservés séparément dans `qualification-logical-costs.json`.

| Taille ABI observée | P4 conditionnel | P5 | Dense |
|---|---:|---:|---:|
| Table | 4 096 octets | 2 056 octets | 2 048 octets |
| Structure de coûts | 224 octets | 248 octets | 96 octets |

La table P5 économise **2 040 octets, soit 49,8046875 %** de la taille de P4
sur cet environnement. Ses 511 mots u32 occupent 2 044 octets ; rayon et
alignement expliquent la taille de structure constatée. Le conteneur commun
mesuré `Captured5` occupe **272 octets par case**, soit 4 352 octets pour
seize cases nominales, hors allocations des vecteurs de scores. Ces tailles
et maxima de payload ne sont pas des mesures de RSS ou de trafic DRAM.

Ces comparaisons ne permettent pas d'attribuer causalement les durées à un
cache, à une instruction ou à une prédiction de branche. Constructeur,
représentation, parcours des termes et structure instrumentée changent ensemble.
L'énergie et le coût matériel des opérations ne sont pas mesurés.

## 7. Intégration et réemploi

Le véritable hook versionné `.githooks/pre-push` est terminé avec le code 0 :
formatage et Clippy strict réussis ; **3 362 tests du workspace réussis,
0 échec, 20 ignorés**, répartis sur 370 cibles Cargo principales.
Les 4 sous-exécutions de rejeu sont comptées séparément. Le reçu
[`validation.json`](evidence/abp02-p5/validation.json) et le journal complet
compressé conservent commandes, environnement, dates et comptes par cible.
Les vérifications de CI portent ensuite sur le head exact proposé pour fusion.
Les résultats de recherche ne donnent aucune autorité de promotion du modèle.

Le réemploi effectif dans SML concerne les oracles, le corpus P2, les contrôles
historiques et l'audit de chaque frontière. Une inspection des contrats voisins
a également été réalisée :

- [SciRust, PackedBitPlane](https://github.com/Memorithm/scirust/blob/dca85566757b298f5dc6ddfa1dcc39e516ae70c6/scirust-modalg/src/bitplane.rs)
  fournit stockage et opérations booléennes ;
- [NNIS, adaptateur PVP](https://github.com/Memorithm/NNIS/blob/1c1e5b54a782fabed6f0f92b2d34c252236d1ce2/crates/nnis-core/src/pvp.rs),
  blob observé `5a546193c1c1f75f00715d2b90abb72685c0e0d3`, transporte des dispositions
  de mots ;
- [FLAT-ATTENTION, ISING-Q4](https://github.com/Memorithm/FLAT-ATTENTION/blob/b6fe4e3c87339ae40c9030f3b42c19d751c9aa75/docs/research/ISING_Q4_BOOLEAN.md)
  possède un autre contrat de couplages et de transitions.

Aucun consommateur directement compatible avec le score de préfixes Posit8
de P5 n'a été identifié dans ces surfaces inspectées. Une copie du moteur
dans ces modules n'est donc pas justifiée. Le corpus exact des descripteurs,
les contre-exemples à trois termes et les contrôles de capacité sont conservés
pour une qualification ultérieure de destination. Cette inspection ciblée
ne prétend pas inventorier tous les usages Posit de ces dépôts.

Après l'avancée de `main` par la [PR #1273](https://github.com/Memorithm/SML-GENIUS/pull/1273),
les changements TUTOR du commit `0aba6418d35f757925584f625ada419c6380e40f` ont été intégrés au parent
P5 `3221853f9c2933e335743dcc8c1ff63e22444a66`. Le même hook complet a validé cet ensemble :
**3 371 tests réussis, 0 échec, 20 ignorés** sur
370 cibles Cargo principales, avec 4 rejeux enfants comptés séparément.
Le reçu [intégration](evidence/abp02-p5/integration-validation.json) et son
[journal compressé](evidence/abp02-p5/integration-validation.log.gz) identifient les
deux parents, l'arbre de sources validé et les 17 empreintes gelées. La validation
initiale et les preuves historiques restent conservées ; aucune nouvelle capture
de performances n'a été effectuée.

## 8. Preuves et rejeu

Le [dossier `abp02-p5`](evidence/abp02-p5) conserve les journaux bruts, les codes
de sortie, les empreintes, les tableaux exacts et les reçus indépendants.
`SHA256SUMS` couvre tous les fichiers de ce dossier sauf lui-même.
Les scripts temporaires d'analyse ne sont pas des dépendances du moteur Rust.
Les statistiques publiées sont intégralement recalculables depuis les logs.

Pour la qualification fonctionnelle, depuis un checkout de la révision P5
publiée avec Rust 1.89.0 :

```bash
(
  set -euo pipefail
  sha256sum --check docs/research/evidence/abp02-p5/source-SHA256SUMS
  ABP5_RUSTC=$(rustup which --toolchain 1.89.0 rustc)
  ABP5_BIN_DIR=$(mktemp -d /tmp/abp02-p5.XXXXXX)
  "$ABP5_RUSTC" --edition 2021 -D warnings --test \
    -C opt-level=3 -C overflow-checks=yes \
    crates/sml-core/tests/abp02_posit.rs -o "$ABP5_BIN_DIR/tests"
  ulimit -v 262144
  timeout --kill-after=5s 60s "$ABP5_BIN_DIR/tests" --test-threads=1
)
```

Les quatre captures restent ignorées par ce rejeu. Une nouvelle mesure serait
une nouvelle campagne, avec son contexte et ses preuves ; elle ne remplacerait
pas celle-ci. Une opération distante doit utiliser RemoteOps.

Sources primaires : le [contrat Posit P1](ABP02_POSIT8_PREFIXES.md),
le [protocole prospectif P5](ABP02_SHIFT_PROTOCOL.md), les sources Rust et les
preuves liées ; Posit Working Group, *Standard for Posit Arithmetic*,
2 mars 2022, sections 3.2, 3.3 et 5.2 ; Rust Reference,
[opérateurs entiers](https://doc.rust-lang.org/reference/expressions/operator-expr.html),
et Rust std, [checked_shl](https://doc.rust-lang.org/std/primitive.i128.html#method.checked_shl)
et [black_box](https://doc.rust-lang.org/std/hint/fn.black_box.html), consultés
le 15 décembre 2026. L'exécution reste épinglée à Rust 1.89.0.

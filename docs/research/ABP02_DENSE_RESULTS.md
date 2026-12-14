# ABP-02-P2 — contrôle dense exact et comparaison locale

**14 décembre 2026 — issue [#1244](https://github.com/Memorithm/SML-GENIUS/issues/1244).**

Le contrôle dense exact et le harnais de comparaison sont implémentés en Rust.
Sur la capture locale fixée avant mesure, le sélecteur P1 par préfixes est plus
lent dans les **162 comparaisons de médianes**, avec des rapports de temps
**Pruned / dense de 2,704 à 12,119**. Les sorties restent toutes exactes.
Les économies de consultations observées dans P1 ne donnent donc pas un gain
de temps face à ce contrôle dans ce corpus et cet environnement.

Cette conclusion concerne deux implémentations instrumentées, avec contrôles
de débordement, sur un hôte partagé. Elle ne constitue pas un résultat de débit
du modèle SML, une mesure sur Dell/Thor ou une supériorité générale de toute
méthode dense sur toute méthode par préfixes.

## 1. Protocole, identité et périmètre

Le [protocole complet](ABP02_DENSE_PROTOCOL.md) a été publié dans le
[commentaire 7711479688](https://github.com/Memorithm/SML-GENIUS/issues/1244#issuecomment-7711479688),
avant les captures. La [correction éditoriale 7711509331](https://github.com/Memorithm/SML-GENIUS/issues/1244#issuecomment-7711509331)
précise L produits par candidat, soit NL par banque.
L'[addendum 7711711728](https://github.com/Memorithm/SML-GENIUS/issues/1244#issuecomment-7711711728)
enregistre, également avant mesure, le partage d'une seule inclusion de l'oracle
et la distinction entre capacité nominale et capacité observée d'un Vec.

La base de travail est le commit intégré P1
`56504766f7a54b58bb7bf6a55b9328e83bd8e5b3`, issu de la
[PR #1264](https://github.com/Memorithm/SML-GENIUS/pull/1264).
Le code était dans un arbre de travail avant publication ; les
[SHA256 de toutes ses sources de capture](evidence/abp02-p2/source-SHA256SUMS)
identifient les octets compilés. Ils ont été contrôlés après la capture.
Il ne faut pas attribuer les mesures à un commit GitHub qui n'existait pas
encore au moment de leur exécution.

Les 12 769 octets du fichier moteur P1 historique restent un préfixe exact du
fichier actuel, SHA256
`5218a132a2d37120807bf8046e0cd004dbb939bfb70e7086ed6a1a295dbeb19c`.
Seul l'enregistrement du module P2 est ajouté à sa fin. Dans le support P1,
`mod signed_oracle;` devient `pub(super) mod signed_oracle;` : cette visibilité
limitée au parent permet à P2 de réutiliser l'oracle. Le contenu de l'oracle,
les tests P1 et le corps du moteur ne changent pas. Les preuves P1 et les
références ABP-01 restent inchangées.

Le format est Posit8 du standard 2022, es=2 ; les codes sont déjà quantifiés.
Les valeurs sont représentées exactement par `X = x * 2^24`, dans i64. Le
score rendu est le numérateur i128 de `sum(Q_i X_i)`, de facteur commun 2^-48.
Pour L <= 4096, sa magnitude est au plus 2^108. Le classement est décroissant
en score, puis croissant en indice. Le domaine reste L=0..4096, N=1..256 et
K=1..N ; NaR est refusé à l'admission. Ni l'attention ni la mémoire du modèle
de production ne sont remplacées.

## 2. Ce que le nouveau code exécute

Le module `crates/sml-core/tests/support/abp02_dense.rs` fournit une sélection
dense sur les mêmes objets Planes validés que P1. Il prépare une table de
256 valeurs i64, soit 2 048 octets, puis :

1. Charge les huit mots de plans de chaque bloc de requête et reconstruit les
   codes ; les consultations de table donnent ses valeurs exactes.
2. Charge chaque bloc de candidat une seule fois, reconstruit les codes et
   accumule L produits en i128 pour ce candidat. Les deux opérandes sont
   convertis en i128 avant multiplication.
3. Trie les N scores et tronque le vecteur à K, avec départage des égalités par
   indice. La capacité de N scores reste allouée et figure dans les compteurs.

Ce contrôle ne passe ni par les bornes, ni par les tris intermédiaires de
seuils. Sa table contient une sentinelle pour NaR, inaccessible après
l'admission obligatoire. La qualification vérifie les 255 valeurs finies
contre la formule indépendante des champs signés bruts.

Le mode P1 `Full` reste conservé pour les anciens dénominateurs de travail
logique. Il n'est pas le bras dense de cette comparaison.

Le dense consulte une table pour décoder sa requête ; P1 conserve son parseur
historique. Les temps comparent donc ces deux implémentations complètes. Ils
n'isolent pas exclusivement le coût ou le bénéfice de la décision de rejet.

## 3. Capture exécutée

La capture a eu lieu le 14 décembre 2026, entre **20:47:15 et 20:47:30,
heure de Paris**. L'intervalle comprend compilation, qualification et captures ;
ce n'est pas la durée d'une sélection. Les
[métadonnées brutes](evidence/abp02-p2/metadata.txt) consignent les heures UTC,
Rust 1.89.0, LLVM 20.1.7, Linux x86_64 et le modèle CPU visible
AMD EPYC 9V74 80-Core Processor.

Un seul CPU logique, numéro 0, était autorisé pour chaque processus de capture ;
cette affinité ne démontre pas son exclusivité. Chaque processus avait une
limite de mémoire virtuelle de 256 Mio et un délai de 60 s. Aucun service ni
gouverneur n'a été changé. Aucun build de cette tâche n'était actif pendant
les captures.

Les deux bras appartiennent au même binaire : Rust 1.89.0,
`-C opt-level=3 -C overflow-checks=yes`, sans cible CPU native. Les compteurs
restent dans les résultats passés à `black_box`. Rust décrit cette protection
contre les optimisations indésirables comme best-effort ; ce n'est pas une
preuve de toutes les instructions émises.

### Corpus et répétitions

Les deux panneaux synthétiques sont ceux de P1. Toutes leurs largeurs sont
générées dans l'ordre d'origine avant de retenir L=64,129,4096. Avec N=12 et
K=1,3,12, cela donne 18 cellules. Les sessions de seize requêtes utilisent q0
de P1 puis quinze requêtes déterministes fixées par le protocole ; chaque K
et chaque bras voient la même suite.

Pour chaque cellule, trois scénarios sont exécutés :

| Scénario | Travail à l'intérieur du chronomètre |
|---|---|
| `prepared_r1` | Une sélection sur plans et table préexistants, décodage numérique de requête, allocations internes et classement compris |
| `lifecycle_r1` | Construction de table, packing/admission banque et requête, une sélection, destruction des entrées locales |
| `lifecycle_r16` | Une construction de table et de banque, puis seize packings/sélections successifs et destruction des entrées locales |

Les conteneurs de sorties sont préalloués identiquement hors chronomètre.
Chaque sortie complète reste vivante jusqu'à sa vérification après arrêt du
chronomètre ; sa destruction est également exclue. Les temps R16 sont des
temps de session entière, pas des latences indépendantes de requête. Aucun
coût de préparation n'est fabriqué en soustrayant des médianes.

Chaque cellule/scénario comporte deux paires de chauffe et six paires mesurées,
avec ordre AB/BA équilibré, dans chacun des trois processus frais.

| Vérification de complétion | Résultat |
|---|---:|
| Processus prévus / terminés avec code 0 | 3 / 3 |
| Observations mesurées | 1 944 |
| Observations de chauffe | 648 |
| Observations totales | 2 592 |
| Classements de requêtes entièrement vérifiés | 15 552 |
| Comparaisons de médianes | 162 |
| Paires individuelles mesurées | 972 |

Il n'y a eu ni quatrième processus de remplacement, ni changement du nombre
de répétitions, ni retrait d'observation lente. Chaque classement est comparé
entièrement à l'oracle après mesure, y compris les seize sorties d'une session
et les chauffes. Le FNV64 enregistré est une trace non cryptographique ; il
ne remplace pas cette comparaison.

## 4. Résultats chronométriques

Pour chaque processus, cellule, scénario et bras, la médiane est celle des six
durées mesurées : moyenne des deux valeurs centrales après tri. Le rapport est
la médiane Pruned divisée par la médiane dense. Les fractions exactes, les six
durées, minima, maxima et les 972 paires restent dans
[results.json](evidence/abp02-p2/results.json).

**Rapports de médianes Pruned / dense** ; chaque intervalle contient 18
comparaisons distinctes, couvrant les deux panneaux, les trois K et les trois
processus. Une valeur supérieure à 1 signifie que Pruned prend plus de temps.

| Scénario | L=64 | L=129 | L=4096 |
|---|---:|---:|---:|
| Plans et tables préparés, une requête | 6,414–11,771 | 4,718–10,108 | 6,819–12,119 |
| Cycle complet, une requête | 3,237–4,692 | 2,704–5,014 | 3,764–5,946 |
| Cycle complet, seize requêtes | 4,953–8,809 | 5,140–9,249 | 6,200–11,705 |

Les 162 rapports de médianes et les 972 rapports de paires individuelles sont
supérieurs à 1. Les rapports des paires brutes vont de 1,314 à 65,264 ; leur
dispersion ne doit pas être cachée par le seul tableau de médianes.
Le rapport le plus élevé est conservé : processus 1, cellule 4,
`lifecycle_r16`, paire 0, Pruned 14 826 191 ns, dense 227 171 ns.
La cause de cette variation n'a pas été mesurée.

Exemple chiffré sans agrégation de cellules : au processus 0, panneau 1,
L=4096, N=12, K=3 :

| Scénario | Médiane Pruned | Médiane dense | Rapport |
|---|---:|---:|---:|
| `prepared_r1` | 1 910 307 ns | 198 027 ns | 9,647 |
| `lifecycle_r1` | 2 170 572,5 ns | 426 380 ns | 5,091 |
| `lifecycle_r16` | 47 168 786 ns | 6 864 302,5 ns | 6,872 |

Les temps restent descriptifs : six échantillons par bras et cellule ne sont
pas utilisés pour une conclusion de significativité. L'environnement partagé,
les données synthétiques, N=12 pour les mesures et la différence des décodeurs
de requête limitent la portée de la comparaison.

## 5. Coûts logiques et mémoire

Les deux panneaux complets de qualification comprennent les neuf largeurs de
P1, y compris L=0, et les trois K. Pour chaque panneau, les 27 sélections denses
totalisent 21 888 mots candidats consultés et 168 228 produits/additions.
Les consultations de table sont 14 019 pour les requêtes et 168 228 pour les
candidats. Ces totaux décrivent des appels réutilisant les entrées préparées,
pas autant de nouvelles ingestions.

| Panneau / méthode | Mots candidats | Produits de score ou de bornes |
|---|---:|---:|
| 1 — dense | 21 888 | 168 228 |
| 1 — P1 Pruned | 20 281 | 2 514 708 |
| 1 — P1 Full | 21 888 | 2 691 648 |
| 2 — dense | 21 888 | 168 228 |
| 2 — P1 Pruned | 20 250 | 2 508 510 |
| 2 — P1 Full | 21 888 | 2 691 648 |

Le dense effectue NL produits. Le contrôle de bornes Full en effectue 16NL,
puisqu'il recalcule deux extrémités sur chacun des huit plans. Pruned en
économise une partie, tout en conservant les opérations de préfixes, les
consultations d'intervalles, les réductions et les tris de seuils. Ce constat
explique le travail supplémentaire à examiner ; il ne décompose pas chaque
nanoseconde du temps observé et ne représente pas un compte d'instructions CPU.

### Limite algébrique du compteur dans P1

L'analyse du code permet une déduction supplémentaire, distincte des mesures.
Pour L>0, noter A_d le nombre de candidats actifs avant le plan d. On a A_1=N.
À chaque seuil, au moins K candidats ont une borne basse supérieure ou égale à
la K-ième borne basse ; leur borne haute est au moins aussi grande, donc ils
survivent. Ainsi A_d >= K pour chacun des sept plans suivants. Le moteur
termine les huit plans et compte deux produits par coordonnée et candidat :

\[
P_{\rm Pruned}=2L\sum_{d=1}^{8}A_d\ge2L(N+7K),\qquad
\frac{P_{\rm Pruned}}{P_{\rm dense}}\ge2+\frac{14K}{N}.
\]

À N=12, le minimum du rapport de ces compteurs vaut 19/6, soit environ 3,167,
pour K=1 ; 5,5 pour K=3 ; et 16 pour K=12. La borne est atteignable dans le
code actuel : une requête `[0x40; L]`, K candidats positifs `[0x40; L]` et
N-K candidats négatifs `[0xc0; L]` donnent un seuil zéro après le plan du signe.
La borne haute des négatifs vaut `-L * 2^24`, donc seuls les K positifs restent
pendant les sept plans suivants. C'est une construction analytique, pas une
capture supplémentaire.

Un meilleur rejet seul ne ramène donc pas ce compteur au niveau NL du dense ;
cet objectif exige de modifier le calcul des bornes. La déduction ne donne
aucune borne de latence : une meilleure élimination peut encore réduire les
lectures et d'autres coûts. Pour L=0, les deux compteurs sont nuls et ce quotient
n'est pas défini.

### Composantes de mémoire

Pour L=4096 et N=12 sur l'ABI mesurée :

| Composante de données | Dense | P1 Pruned |
|---|---:|---:|
| Table préparée | 2 048 octets | 8 176 octets |
| Valeurs de requête par sélection | 32 768 octets | 32 768 octets |
| États de préfixes | 0 | 49 152 octets |
| Scores / candidats actifs initiaux | 384 octets | 576 octets |
| Maximum nominal du tableau de seuil | 0 | 192 octets |

Les scores denses avant troncature, la sortie après troncature et la capacité
retenue décrivent **le même Vec** : on ne les additionne pas comme trois
allocations. Le dense conserve la capacité de N scores pour une sortie de K
scores ; dans R16, les seize sorties restent vivantes. P1 crée une sortie
séparée de K couples. Les plans d'entrée, métadonnées des vecteurs, pile,
conteneurs de capture et surcoûts d'allocateur sont distincts. Ces composantes
ne mesurent ni la RSS ni le pic d'allocation physique.

## 6. Qualification et contrôles négatifs

Le [journal de qualification](evidence/abp02-p2/qualification.txt) du binaire
optimisé exécuté avant capture rapporte **15 tests réussis, aucun échec,
un test de capture ignoré** dans la sélection ordinaire. Les six tests P1 sont
conservés, sept tests qualifient le dense et deux le harnais sans chronomètre.

La couverture comprend les 255 valeurs finies de la table et le rejet de NaR,
soit les 256 codes, les 765 cas scalaires prévus,
les 54 cas des panneaux, les queues de mots et les deux voies d'admission,
NaR, zéro, signes mixtes, annulation, égalités tardives et permutations, les
formes/K invalides et le domaine maximum N=256/L=4096 avec scores +/-2^108.
Les 765 cas scalaires portent sur une banque fixe contenant chaque code fini
une fois ; ils ne couvrent pas toutes les banques possibles.

Les tests du harnais exercent les trois scénarios et détectent un mauvais
bras, une sortie manquante, un oracle manquant et la corruption du dernier
score de la dernière requête. Ils contrôlent aussi les indices de processus,
le schéma de sortie et le calendrier AB/BA sans lancer une capture.

Les quatre mutations temporaires prévues compilent et échouent aux tests :

| Mutation | Tests de qualification dense en échec |
|---|---:|
| Perte du signe d'un facteur du produit | 5 / 7 |
| Inversion du départage des indices | 5 / 7 |
| Omission du dernier élément de chaque bloc candidat | 5 / 7 |
| Entrée de table FF remplacée par +1 | 4 / 7 |

Leurs [définitions et empreintes](evidence/abp02-p2/mutations.json) et
[diagnostics complets](evidence/abp02-p2/mutations.txt) sont conservés.
Les mutations sont limitées aux copies temporaires, pas aux sources livrées.
Le premier passage Clippy a détecté une inclusion multiple du même oracle ;
elle a été corrigée par le partage de module enregistré avant mesure.
Les gates complets de publication sont consignés séparément dans
[validation.json](evidence/abp02-p2/validation.json).

Un recalcul indépendant en Python a reconstruit les codes, scores, classements
et FNV, vérifié toutes les clés et l'ordre des observations, puis recalculé les
162 médianes/rapports et les 972 paires. Un second calcul a vérifié l'égalité
des 162 médianes et rapports. Cette analyse de session n'est pas une dépendance
du code Rust ; les journaux bruts ci-dessous permettent de refaire les calculs.

## 7. Preuves et rejeu

Les trois journaux sont conservés octet pour octet, avec les chauffes, les
valeurs lentes et les marqueurs de complétion :

- [process-0.txt](evidence/abp02-p2/process-0.txt)
- [process-1.txt](evidence/abp02-p2/process-1.txt)
- [process-2.txt](evidence/abp02-p2/process-2.txt)

Les empreintes SHA256 sont dans [SHA256SUMS](evidence/abp02-p2/SHA256SUMS).
Le SHA256 du binaire mesuré est
`1e96a0d3eba3e82c94b69a474cf35cb5c77179ecc53ca603a8ae1f76174b7fc3`.
Le binaire peut être reconstruit depuis le code ; le hash identifie celui
observé, sans promesse de reproduction binaire sur un autre système.

Le code historique de cette capture est intégré au commit
`8bd37b2bce57ba688701bfff72aa4832908a9233` (PR #1267). Un rejeu visant les mêmes
sources doit partir de ce commit. Sur un main ultérieur contenant P3, la cible
compile aussi ses modules descendants : le manifeste du script a donc été
étendu à ces sources. Cette exécution reste un nouveau diagnostic, avec une
fermeture de compilation et un binaire différents ; elle ne remplace pas les
preuves P2 conservées ici.

Depuis le checkout choisi et avec Rust 1.89.0 installé, la commande suivante
crée un nouveau dossier de preuves et rejoue la qualification puis le protocole
fixé. Le script refuse un dossier de sortie déjà existant.

```bash
bash scripts/research/abp02-dense-capture.sh --local-diagnostic \
  "$(rustup which --toolchain 1.89.0 rustc)" \
  "/tmp/abp02-p2-$(date +%Y%m%d-%H%M%S)-$$"
```

Cette commande est un rejeu local sur la machine de l'opérateur. Une campagne
distante sur les machines Memorithm doit passer par RemoteOps. Les temps d'un
nouvel environnement restent un autre diagnostic ; les résultats ci-dessus
ne doivent pas être écrasés par ce rejeu.

## 8. Réemploi et décision de recherche

Le partage de l'oracle avec P1 évite trois inclusions du même décodeur dans le
binaire de qualification. Le nouvel oracle scalaire de scores et la vérification
complète des sorties peuvent servir aux prochains contrôles de sélection sous
le même contrat exact. Le dense constitue désormais un contrôle effectif pour
ces travaux.

Les noyaux historiques `posit8_bitplane64.rs` et `posit8_bitplane_generic.rs`
produisent des opérations Posit arrondies sur huit bits avec un contrat NaR
différent. Ils ne sont pas raccordés à ce Top-K exact. Aucun nouveau raccord
dans SciRust, FLAT-ATTENTION, NNIS ou le modèle de production n'est revendiqué.

La suite utile est d'examiner le coût des mises à jour de bornes, puis de figer
une nouvelle comparaison contre ce dense avant d'en tirer une décision
d'intégration. Ce rapport ne prétend pas avoir réalisé cette optimisation.

## Sources primaires

- Posit Working Group, **2 mars 2022**, [Standard for Posit Arithmetic](https://posithub.org/docs/posit_standard-2.pdf), sections 3.2, 3.3 et 5.2.
- Projet Rust, documentation de [`i128`](https://doc.rust-lang.org/std/primitive.i128.html), [`black_box`](https://doc.rust-lang.org/std/hint/fn.black_box.html) et [`Instant`](https://doc.rust-lang.org/std/time/struct.Instant.html), consultée le 14 décembre 2026 ; version réellement exécutée : Rust 1.89.0.
- Memorithm/SML-GENIUS, [contrat et preuves P1](ABP02_POSIT8_PREFIXES.md), puis protocole, sources et journaux P2 liés dans ce rapport.

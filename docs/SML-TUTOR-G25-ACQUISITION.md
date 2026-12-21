# Apprentissage vérifié de deux candidats G25 par SML-Tutor

Memorithm, 21 décembre 2026. Base acceptée
[SML-Genius #1295](https://github.com/Memorithm/SML-GENIUS/commit/7db8f46918d993f230a9712f0ee59c4bfff306ba).
Le [contrat POSIT P12](https://github.com/Memorithm/POSIT-BOOLEEN/blob/aaba9c4552aeb4b048e0c481b9e463b932eab1d8/docs/P12-G25-SML-TUTOR.md)
définit le format de la leçon quadratique. Le [protocole bilingue](SML-TUTOR-POSIT-NLI.md)
fixe les sources, les séparations, les empreintes des fichiers et la règle
de décision. [Reçu du pilote](SML-TUTOR-G25-ACQUISITION-receipt.txt).

## Question et limites

Peut-on enseigner les deux fonctions de vote de l'expérience bilingue par
lots de réponses vectorielles, puis retrouver exactement les mêmes poids
et décisions dans la boucle native de SML-Genius ?

La banque réelle reste à entraîner. Ce pilote utilise deux missions
expérimentales sur des annotations textuelles, avec 82 896 observations par
langue (deux versions des mêmes exemples sources). Le français
d'apprentissage provient d'une traduction automatique. Il reste 24 998
positions sans mission dans ce pilote. **Aucune unité de la banque réelle
n'est qualifiée**. Ni l'exactitude de la compilation ni des corps distincts
ne suffisent à établir une compétence ou à autoriser une publication.

## Chemin du modèle

1. `Inference::initial_training().with_g25()` ouvre une session avant toute
   leçon. L'autre entrée, `model.tutor().with_g25()`, conserve la référence
   du modèle actif. `train-g25` accepte exclusivement les empreintes TRAIN
   gelées. Toute permutation des langues ou modification des étiquettes
   interprétées est refusée.
2. [Tutor](../crates/sml-core/src/tutor/posit_nli/dense.rs) accumule d'un
   côté les histogrammes du professeur et de l'autre un recomptage par
   couples de bits. Ils utilisent deux calculs séparés, un **même encodage**,
   les mêmes annotations et la même définition des votes. L'accord détecte
   des erreurs de calcul, sans authentifier la vérité du corpus ni la
   pertinence des indicateurs. Le professeur reçoit une requête de 32 octets
   et répond par un vecteur. Il n'envoie aucun tableau de coefficients.
3. [Acquisition dans le cœur](../crates/sml-core/src/tutor/g25/acquisition.rs).
   `acquire` traite une unité à la fois. `verify_batch` lie chaque proposition
   à la leçon, à la révision, à l'unité, à l'index et à l'entrée. `DenseLearner`
   reçoit les seuls lots acceptés. Une erreur ou une demande d'arrêt
   interrompt la tentative. Après désérialisation, les 32 897 prédictions
   canoniques sont recalculées et vérifiées. C'est un contrôle de rappel
   sur la base de l'apprentissage. Le [réexamen indépendant](../crates/sml-core/src/tutor/g25/review.rs)
   sur données inédites et rétention reste distinct.
4. `CandidateSet::record` refuse une révision différente, les répétitions
   d'unité, de leçon ou d'objet, ainsi qu'un contenu altéré. Il ne retient
   que les identifiants. Les reçus ne sont ni des certificats ni des
   autorisations de chargement dans le magasin de connaissances.
5. Le même `Inference::predict` emploie la sortie d'un expert après le
   routage MOR et avant Delta-KV. Pour désactiver l'acquisition vérifiée,
   employer `train`. Pour désactiver les votes, conserver `base.bin` et
   `None`. Aucun changement de D27, d'activation par défaut ou de service.

## Résultat expérimental

Les deux apprentissages produisent les mêmes octets. L'identité des deux
poids est vérifiée séparément dans le reçu. Les coefficients sont denses
sur disque. Les nombres de lignes non nulles sont 569 en anglais et 580
en français sur 32 897 par expert. Le grand nombre de réponses canoniques
ne représente donc pas autant d'observations linguistiques indépendantes.

| Par mission | Mesure |
| --- | ---: |
| Propositions vérifiées | 32 897 |
| Lots (128 × 256 puis 129 réponses) | 129 |
| XOR vectoriels d'apprentissage | 98 176 |
| Prédictions vérifiées après recharge | 32 897 |
| Octets par corps de coefficients | 1 052 704 |

Les 40 fichiers de prédictions du nouvel apprentissage (huit partitions,
cinq modes) sont identiques octet par octet à ceux du premier essai. Les
routes, les comptes de termes et les matrices concordent également. Les
deux versions de langue ont été échangées dans un test négatif. Le mode
vérifié a refusé la commande sans écrire de poids.

Les prédictions avec les votes conservent les gains **et les régressions**
du [premier essai](SML-TUTOR-POSIT-NLI.md). Sur 100 000 paires réservées,
la référence obtient 45 888 bonnes réponses et les candidats en obtiennent
56 758, avec 19 536 corrections et 8 666 pertes. Le diagnostic HANS reste
à 50 %. L'apprentissage par le protocole G25 n'améliore pas le score à lui
seul. La conservation des acquis échoue. Aucune promotion.

### Coût d'apprentissage des deux candidats

Linux x86-64, CPU 1, Rust 1.89.0, profil dev opt-level 1 sans informations
de débogage. Quatre processus neufs par méthode, ordre alterné, mêmes entrées.
Le temps inclut la lecture et l'écriture des fichiers, le pic mémoire
correspond à `ru_maxrss` de chaque enfant. Les tests de l'espace de travail
étaient actifs sur le même hôte. Les quatre passages sont rapportés pour
chaque méthode. La différence de mémoire est trop faible pour conclure à un
gain. Aucune extrapolation à Thor.

| Méthode | Secondes par passage | Médiane en s | Pics RSS en Kio | Médiane en Kio |
| --- | --- | ---: | --- | ---: |
| Calcul direct | 4,064 / 4,272 / 4,197 / 4,239 | 4,218 | 35 076 / 35 036 / 35 048 / 35 056 | 35 052 |
| Acquisition G25 vérifiée | 8,505 / 8,268 / 8,805 / 9,211 | 8,655 | 34 944 / 34 964 / 34 960 / 34 936 | 34 952 |

Le rapport des médianes vaut 2,05. Les deux méthodes écrivent la référence
de 16 octets et le même fichier expérimental de 2 105 424 octets.
La [mesure d'inférence](SML-TUTOR-POSIT-NLI.md) compare séparément les
modes sans poids, observation et application.

## Reproduction

Préparer les vingt fichiers du [protocole](SML-TUTOR-POSIT-NLI.md) dans un
répertoire privé neuf, sans poids ni prédictions. Depuis la racine du dépôt,
`CORPUS` est le chemin absolu de ce répertoire. Aucun test de rétention sur
les bancs externes ne participe à l'acquisition.

~~~bash
set -euo pipefail
umask 077
cargo test --locked -p sml-core --lib tutor::
CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 cargo build --locked -p sml-tutor --bin sml-posit-nli
bin="$PWD/target/debug/sml-posit-nli"
protocol="$PWD/scripts/posit"
receipt="$PWD/docs/SML-TUTOR-G25-ACQUISITION-receipt.txt"
cd "$CORPUS"
taskset -c 1 bash "$protocol/acquire.sh" "$bin" | tee acquisition.log
cmp acquisition.log "$receipt"
taskset -c 1 python3 -I "$protocol/measure_fit.py" "$bin"
taskset -c 1 bash "$protocol/replay.sh" "$bin" snli hans-lexical_overlap hans-subsequence hans-constituent held-fr held-en xnli-fr xnli-en | tee results.log
~~~

## Passage éventuel à 25 000 unités

Le profil indépendant complet représente 25 000 × 32 897 = 822 425 000
réponses de 32 octets et 2 454 400 000 XOR vectoriels pour la seule induction.
Les corps sérialisés occupent 26 317 600 000 octets avant index et traces.
Aucune réservation matérielle ne découle de ce calcul.

Avant toute extension, figer les missions par compétence, leurs sources
utilisables, les réponses attendues, leurs prérequis, leur mode de routage
et les acquis à conserver. Il faut notamment distinguer le sujet et l'objet
dans des phrases inédites. Un changement de nom ou de numéro, un découpage
arbitraire du corpus ou une variation aléatoire du même poids ne définit pas
une compétence supplémentaire. Le responsable du curriculum garde la charge
de ces définitions. Tutor doit ensuite contrôler chaque unité et SML-Genius
mesurer l'effet collectif avant toute admission. Les contrôles techniques
emploient aussi des fixtures synthétiques, exclues des décomptes réels.

**Recherche validée, intégration en attente** pour la population réelle.

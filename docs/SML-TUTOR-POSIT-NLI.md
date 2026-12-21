# SML-Genius avec SML-Tutor et POSIT booléen dans le cœur

Memorithm, 21 décembre 2026. Base [c295a93, PR #1294](https://github.com/Memorithm/SML-GENIUS/commit/c295a93f38b184a4ceb930543d5b26f3b8a72a0f).
Voir le [protocole POSIT P12 G25](https://github.com/Memorithm/POSIT-BOOLEEN/blob/aaba9c4552aeb4b048e0c481b9e463b932eab1d8/docs/P12-G25-SML-TUTOR.md),
[la population SML](SML-TUTOR-G25-POPULATION.md) et
[la leçon quadratique Tutor](SML-TUTOR-G25-V1.md).

**Décision expérimentale** — Maintenir la référence. Le nouveau chemin est facultatif.
La tête de classification régresse sur des réponses acquises et échoue au contrôle
syntaxique. La compréhension sémantique générale reste à démontrer. Pour la
population réelle, **recherche validée, intégration en attente**. Aucun poids
issu de ces essais ne rejoint le magasin de connaissances.

## Capacité et point d'appel

L'essai porte sur une question délimitée. À partir de deux phrases, le modèle
peut-il reconnaître une implication, une relation neutre ou une contradiction
plus souvent si le résultat de l'expert choisi intervient dans la décision ?

- [SML-Tutor dans le cœur](../crates/sml-core/src/tutor/mod.rs) possède les
  leçons, l'enseignant, les vérifications, l'induction ANF, l'apprentissage
  dense G25 et l'examen de maîtrise. Le paquet `sml-tutor` réexporte ces
  implémentations et conserve l'ordonnancement, le stockage et la supervision.
  Aucun second modèle. Le journal de [D27](https://github.com/Memorithm/SML-GENIUS/pull/1292)
  reste en lecture seule et hors de cette expérience.
- [Apprentissage](../crates/sml-core/src/tutor/posit_nli.rs). `Inference::initial_training()`
  ouvre la première session. `model.tutor()` ouvre une nouvelle session de
  remplacement en figeant les 16 octets de référence. Elle ne modifie aucun
  poids actif. `teach` reçoit les annotations TRAIN, `freeze` retourne des
  octets candidats, `restore` exige leur empreinte. `Review::examine` compare
  les prédictions déjà figées aux annotations et `check_retention` refuse
  toute perte. Cet avis ne délivre aucun certificat. Le seul chemin de
  certification demeure `tutor::mastery::certify`.
- [Inférence](../crates/sml-core/src/posit/nli.rs). `Inference::predict`
  emploie la boucle native `CoupledSbgLoop` à 256 bits, un cycle par paire,
  un état frais et une seule page sélectionnée. L'encodage d'entrée fournit
  une signature heuristique de langue à MOR à partir des mots et caractères.
  La page PVP calcule la différence de polarité. [PositLoop](../crates/sml-core/src/posit/coupled.rs)
  lit la décision MOR déjà prise. La sortie complète de l'expert remplace la
  valeur avant Delta-KV en mode `Apply`. La même lecture finale additionne
  les voix de chaque classe. Le module refuse une réponse sur une page non
  sélectionnée ou des sorties concurrentes divergentes.
- `None` est la voie sans POSIT. Elle n'ouvre aucun poids d'expert.
  `Observe` calcule les mêmes termes que `Apply` puis conserve la valeur
  de référence. Recharger la référence seule et passer `None` désactive
  l'expérience. Aucun changement de comportement par défaut du service
  ou du modèle conversationnel.

La référence de cette **tête expérimentale** apprend la classe majoritaire
dans 16 intervalles de recouvrement lexical. Elle est volontairement simple.
Les deux experts apprennent des distributions de classes sur cinq paires
d'indicateurs discrets de recouvrement, polarité, longueur, préfixes et
bigrammes, et quantification. Les coefficients d'ordre deux codent ces
voix entières dans des champs disjoints. Les bits absents du plan de voix
demeurent nuls. La règle de langue est heuristique. L'ablation mesure le
changement de décision dû à l'application de ces votes dans ce circuit.
Elle ne mesure ni la conversation, ni D27, ni un gain sur un modèle complet
déjà entraîné. Le changement de lieu du code Tutor seul ne constitue pas un
gain d'exactitude.

## Méthode et provenance

Les scripts de conversion contrôlent les SHA-256 des fichiers d'origine.
Les [empreintes des entrées et annotations](../scripts/posit/corpora.sha256)
permettent de vérifier chaque partition. Les textes, les réponses individuelles
et les poids restent hors du dépôt. Respecter les conditions de chaque source.

- Adina Williams, Nikita Nangia et Samuel Bowman (2018), [MultiNLI](https://aclanthology.org/N18-1101/).
  Alexis Conneau et al. (2018), [XNLI](https://aclanthology.org/D18-1269/)
  et [données](https://cims.nyu.edu/~sbowman/xnli/). Fichiers
  [anglais](https://huggingface.co/datasets/facebook/xnli/resolve/b8dd5d7af51114dbda02c0e3f6133f332186418e/en/train-00000-of-00001.parquet)
  et [français](https://huggingface.co/datasets/facebook/xnli/resolve/b8dd5d7af51114dbda02c0e3f6133f332186418e/fr/train-00000-of-00001.parquet)
  enregistrés sous `en-train.pq` et `fr-train.pq`. Français d'entraînement
  traduit automatiquement. Le [test XNLI](https://dl.fbaipublicfiles.com/XNLI/XNLI-1.0.zip)
  est enregistré sous `XNLI.zip`.
- Samuel Bowman et al. (2015), [SNLI](https://aclanthology.org/D15-1075/),
  [test](https://huggingface.co/datasets/stanfordnlp/snli/resolve/cdb5c3d5eed6ead6e5a341c8e56e669bb666725b/plain_text/test-00000-of-00001.parquet)
  sous `snli.pq`. Exclusion des cas sans accord et des prémisses vues en
  apprentissage, soit 176 lignes exclues au total.
- R. Thomas McCoy, Ellie Pavlick et Tal Linzen (2019), [HANS](https://aclanthology.org/P19-1334/),
  [évaluation](https://raw.githubusercontent.com/tommccoy1/hans/7299f6f657089ce06a0f98e7e81f8d0f5b7741ce/heuristics_evaluation_set.txt)
  sous `hans.tsv`. Diagnostic construit. Les réponses neutres et contradictoires
  sont regroupées dans la classe non-implication.

Sur les 392 702 lignes alignées par langue, on réserve d'abord les prémisses
du test XNLI. Les lignes sont ordonnées par l'empreinte de
`SML-G25-holdout-v1/{indice}`. On retient les 100 000 premières dont les
prémisses normalisées anglaise et française n'ont pas encore été réservées.
On alterne la langue de présentation. Les lignes d'apprentissage restantes
ne partagent aucune de ces prémisses normalisées. Les 82 896 lignes sources
restantes sont présentées dans les deux langues, soit 165 792 observations
annotées. Les traductions ne constituent pas des observations indépendantes.
Cette séparation par chaîne normalisée n'exclut pas les paraphrases.
Il s'agit de paires réservées à ces candidats, sans garantie d'indépendance
statistique entre tous les exemples ni d'inédit pour d'autres versions de SML.

L'inférence n'obtient ni étiquette, ni identifiant de langue, ni solution.
Chaque bras lit les mêmes fichiers. Le contrôle sans prémisse la vide et le
contrôle décalé permute les prémisses par demi-tour dans la partition.
Les deux contrôles conservent les hypothèses. Le script compare le routage
et le travail des deux bras avec calcul POSIT, impose l'identité octet par
octet entre les sorties de référence et d'observation, puis ouvre les
annotations d'évaluation. Les matrices utilisent la vérité en ligne et la
prédiction en colonne, dans l'ordre implication, neutre, contradiction.

## Mesures locales et décision

| Ensemble | Paires | Référence = observation | Application | Corrigées | Perdues | Sans prémisse | Décalage |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Réserve EN | 50 000 | 23 262 | 28 778 | 9 735 | 4 219 | 21 157 | 20 723 |
| Réserve FR | 50 000 | 22 626 | 27 980 | 9 801 | 4 447 | 20 585 | 20 367 |
| Total réserve | 100 000 | 45 888 | 56 758 | 19 536 | 8 666 | 41 742 | 41 090 |
| XNLI EN | 5 010 | 2 154 | 2 819 | 1 059 | 394 | 2 204 | 2 147 |
| XNLI FR | 5 010 | 2 046 | 2 681 | 1 036 | 401 | 2 148 | 2 088 |
| SNLI EN | 9 824 | 4 339 | 4 802 | 1 514 | 1 051 | 3 419 | 3 731 |
| HANS recouvrement | 10 000 | 5 000 | 5 000 | 0 | 0 | 5 000 | 4 893 |
| HANS sous-séquence | 10 000 | 5 000 | 5 000 | 0 | 0 | 5 000 | 5 903 |
| HANS constituant | 10 000 | 5 000 | 5 000 | 0 | 0 | 5 000 | 5 047 |

Les corrections sont des erreurs devenues justes, les pertes des réponses
justes devenues fausses. Le gain net vaut (19 536 − 8 666) / 100 000,
soit **10,87 points**. Les deux contrôles montrent une dépendance à la
prémisse. Le recouvrement lexical peut expliquer une telle dépendance.
Sur HANS, le système prédit toujours l'implication et manque ainsi les
15 000 contre-exemples. Sur la réserve, le rappel des contradictions passe
de 4 778 à 15 173 sur 33 248. Le rappel neutre baisse de 21 590 à 19 646
sur 33 305. Sur SNLI, il tombe de 1 892 à 1 412 sur 3 219. Le critère de
conservation échoue.

Les 5 010 paires XNLI se correspondent par identifiant dans les deux langues.
Le nombre de paires correctes simultanément en anglais et en français passe
de 1 502 à 2 183. Les prédictions dans les deux langues concordent sur
3 318 puis 3 587 paires. Ces comptes incluent les erreurs identiques.

### Contrôle supplémentaire du routage

Après le gel des résultats, on échange les deux corps à l'identique, sans
changer l'encodage, les décisions MOR ni le nombre de termes. Cette expérience
exploratoire donne 28 259 réponses justes en anglais et 27 781 en français,
soit 56 040 sur 100 000. L'affectation initiale apporte 718 réponses justes
nettes par rapport à cette permutation. Cet écart ne suffit pas à attribuer
les 10,87 points au routeur. En inversant les corps, on obtient 2 841 sur
XNLI EN (+22), 2 618 sur XNLI FR (−63) et 4 605 sur SNLI (−197).
L'affectation initiale ne gagne donc pas sur chaque banc. Ce contrôle n'a
entraîné aucun changement de poids ou de sélection.

### Coûts

Linux x86-64, un processus neuf par bras fixé à un seul CPU, Rust 1.89.0
profil dev optimisé au niveau 1. Latence de `predict` avec encodage, copie
de l'état initial, routage, calcul et lecture, hors chargement du corpus et
des poids. Le pic VmHWM inclut le corpus, les tampons et la construction
du modèle. Trois passages de mesure supplémentaires par langue et par bras avec rotation de l'ordre.
Chaque cellule indique la médiane des trois mesures, avec vérification de
l'identité des prédictions. Les tests de l'espace de travail s'exécutaient
sur le même hôte. Les temps varient selon la charge. Aucune extrapolation à Thor.

| Réserve | Bras | p50 µs | p95 µs | Pic Kio |
| --- | --- | ---: | ---: | ---: |
| EN | Référence | 106,510 | 192,341 | 13 320 |
| EN | Observation | 108,073 | 195,174 | 16 656 |
| EN | Application | 108,673 | 198,060 | 16 668 |
| FR | Référence | 106,831 | 189,346 | 14 736 |
| FR | Observation | 106,751 | 199,311 | 18 052 |
| FR | Application | 109,195 | 195,675 | 18 032 |

La référence sérialisée occupe 16 octets. L'essai en occupe 2 105 424,
dont 2 × 1 052 704 octets de coefficients. Les 100 000 paires demandent
10 765 474 XOR vectoriels POSIT dans chacun des bras observation et
application. Les deux utilisent les mêmes pages dans le même ordre.
Le contrôle sans chargement effectue zéro XOR POSIT.

## Reproduction

Préparer les cinq fichiers sources nommés plus haut dans un répertoire
privé distinct, avec Python et PyArrow 19.0.1 pour la conversion uniquement.
Le réentraînement et le calcul des prédictions utilisent Rust. Depuis la
racine du dépôt, `SOURCES` désigne le chemin absolu de ce répertoire.

~~~bash
set -euo pipefail
umask 077
cargo test --locked -p sml-core --lib tutor::
cargo test --locked -p sml-tutor --test g25_population
cargo build --locked -p sml-tutor --bin sml-posit-nli
engine="$PWD/target/debug/sml-posit-nli"
protocol="$PWD/scripts/posit"
work=$(mktemp -d)
cd "$work"
python3 "$protocol/prepare_xnli.py" "$SOURCES"
python3 "$protocol/prepare_transfer.py" "$SOURCES"
taskset -c 1 "$engine" train train-en train-fr base.bin trial.bin | tee train.log
taskset -c 1 bash "$protocol/replay.sh" "$engine" snli hans-lexical_overlap hans-subsequence hans-constituent held-fr held-en xnli-fr xnli-en | tee results.log
taskset -c 1 bash "$protocol/measure.sh" "$engine" | tee costs.log
taskset -c 1 bash "$protocol/swap.sh" "$engine" | tee swap.log
~~~

Adapter le numéro de CPU aux ressources autorisées. Le protocole refuse
un fichier de sortie déjà présent et des empreintes inattendues.
[Journal agrégé](SML-TUTOR-POSIT-NLI-results.txt). Les empreintes des
candidats sont distinctes. Le lecteur de la population privée reste séparé.

## Réexamen de la population réelle

Après validation du magasin, de l'ordre des clés et du catalogue par
[Population::open](../crates/sml-tutor/src/g25_population.rs), le propriétaire
de l'export doit disposer des sources, autorisations, certificats et réponses
indépendantes. L'inventaire physique et la vérification d'origine demeurent
obligatoires. [Population::reexamine](../crates/sml-tutor/src/g25_population/review.rs)
reçoit 25 000 empreintes indépendantes dans l'ordre des unités. La session
refuse les références d'objet dupliquées et ne peut conclure à partir d'une
fraction du catalogue.

Pour chaque unité, [Tutor](../crates/sml-core/src/tutor/g25/review.rs)
lie la leçon et son origine au catalogue complet, à l'index, au corps relu
et aux réponses attendues. Il exige les 32 897 sorties canoniques, puis
1 à 1 024 cas par groupe DEV, TEST, TESTTEST et rétention. Ces cas ont un
poids de Hamming supérieur à deux et sont tous distincts. La comparaison
porte sur 256 bits. Après une nouvelle désérialisation, TEST, TESTTEST et
rétention sont rejoués. La vérification respecte le plafond de XOR par cas.
Toute erreur arrête la progression à cette unité. `finish` indique seulement
le nombre d'unités réexaminées. Ni le certificat historique ni la véracité
des métadonnées d'origine ne peuvent être déduits d'une empreinte.

Les tests du contrat utilisent des données synthétiques, dont un magasin
volontairement incomplet. **Zéro expert réel qualifié par cette expérience.**
Les deux candidats linguistiques ont été appris sur des annotations textuelles.
Ils ne fournissent ni oracle quadratique indépendant ni preuve de maîtrise de
la banque G25. La suite exige un export authentifié, une campagne autorisée
et un examen de conservation au niveau du modèle. La prochaine modification
linguistique devra être évaluée sur une nouvelle réserve non consultée.

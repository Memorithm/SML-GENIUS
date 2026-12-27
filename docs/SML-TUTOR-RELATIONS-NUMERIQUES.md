# Comment entraîner le lecteur de relations numériques

Memorithm, 27 décembre 2026. La [version a437684](https://github.com/Memorithm/SML-GENIUS/commit/a437684baaeaf671732eaf638e0848d363f8b1b0) fournit le [calcul exact, les règles et la banque V1](SML-TUTOR-PROGRAMMES-NUMERIQUES.md). La banque V2 ajoute un classement entraînable des formules. Elle est réservée à l’évaluation CPU. Son emploi nécessite une image distincte. Aucune promotion de poids.

## Ce qui s’apprend

| Composant | Origine du comportement |
| --- | --- |
| Détection des mentions, conditions d’admission, unités | Règles Rust, dont le repérage local des multiplicateurs |
| Sélecteur SMLOPS01 ou SMLOPS02 | Apprentissage séparé de la lecture, de la somme, de l’écart et des arguments. L’image chargée reste intacte |
| Banque SMLPLAN01 | Vote des exemples compatibles sur des formules complètes |
| Banque SMLPLAN02 | Vote de soutien et perceptron structuré moyenné pour classer les programmes d’après les relations entre quantités |
| Équations à deux parts, suites arithmétiques, opérations sur les fractions | Règles et calculs exacts. Ces règles ne changent pas pendant l’apprentissage |

À la lecture, le binaire reçoit le passage, puis la question, sans corrigé. Les cas de calcul fermé, les conversions explicites et les demandes courtes de comptage gardent leurs contrôles. Le mode V2 utilise des formes explicites pour retrouver la petite ou la grande part à partir d’une somme et d’un rapport ou d’un écart. Il sait également calculer le dernier terme ou le cumul d’une progression arithmétique dont la première période, le pas et la durée sont indiqués. Ces patrons reposent sur des indices lexicaux français et anglais. Une mauvaise attribution des rôles reste possible.

Sur un récit admissible, la banque essaie de répondre après un refus. Elle peut aussi réexaminer certaines règles générales sur les passages d’au moins 18 mots dont le résultat est entier. Cette limite heuristique protège les énoncés courts. Les règles concernées sont les sommes, soldes, comparaisons simples, proportions, parts, parts imbriquées, partages de sommes et produits simples ou en chaîne. Sans programme assez soutenu, le résultat de la règle est conservé. Une mauvaise hypothèse peut remplacer une bonne réponse. Les pertes sont donc comptées ligne par ligne.

Le catalogue supplémentaire de deux à quatre mentions représente les bases réutilisées, les variations inverses et des compositions de facteurs. Le lecteur exige un indice de comparaison, de partage ou de multiplication pour les opérateurs spéciaux. De cinq à six mentions, il conserve le catalogue borné précédent. Une valeur attendue peut être atteinte par coïncidence. Le nombre de formules compatibles dans l’audit concerne le catalogue filtré par ces indices, avant le contrôle de soutien et indépendamment des patrons directs.

## Apprentissage reproductible

Dans un répertoire neuf, préparer le fichier UTF-8 d’entraînement à trois colonnes séparées par une tabulation. L’ordre est question, passage, réponse entière non signée. Une quatrième colonne facultative fournit la formule canonique pour lever une ambiguïté. Les opérandes n1, n2, etc. correspondent aux mentions du passage puis de la question dans l’ordre de lecture. La formule doit désigner une entrée admissible du catalogue et produire exactement la cible. Une correction invalide interrompt la construction. Le programme ne lance aucun code provenant des annotations.

Les exemples ci-dessous sont synthétiques. Le résultat est vérifiable avec le binaire Rust du dépôt.

```bash
cargo build --locked -p sml-tutor --bin sml-tutor-a5
bin=target/debug/sml-tutor-a5
work=$(mktemp -d)
printf '%s\t%s\t%s\t%s\n' \
  'How many stones are in the basket?' 'The basket has 13 gray stones and 5 white stones.' 18 '(n1+n2)' \
  'How many stones are in the basket?' 'The basket has 21 gray stones and 8 white stones.' 29 '(n1+n2)' \
  'How many stones remain in the basket?' 'The basket has 13 stones and the child removed 5 stones.' 8 '(n1-n2)' \
  'How many stones remain in the basket?' 'The basket has 21 stones and the child removed 8 stones.' 13 '(n1-n2)' > "$work/train.tsv"
pin=$(sha256sum "$work/train.tsv" | cut -d' ' -f1)
"$bin" --numeric-relation-fit "$work/train.tsv" "$pin" "$work/relations.smp"
cargo test --locked -p sml-tutor --test numeric_relations --test numeric_extended --test numeric_anf_cli
```

Pour employer ses propres données, définir les chemins et leurs empreintes SHA-256 comme pour la [banque V1](SML-TUTOR-PROGRAMMES-NUMERIQUES.md). Seule la commande de construction change. La version d’image détermine le chemin de lecture.

```bash
"$bin" --numeric-relation-fit "$TRAIN" "$TRAIN_SHA" "$NEW"
NEW_SHA=$(sha256sum "$NEW" | cut -d' ' -f1)
"$bin" --numeric-plan-read "$OPS" "$OPS_SHA" "$JOURNAL" "$JOURNAL_SHA" "$NEW" "$NEW_SHA"
"$bin" --numeric-plan-eval "$OPS" "$OPS_SHA" "$EXAM" "$EXAM_SHA" "$NEW" "$NEW_SHA"
"$bin" --numeric-plan-audit "$OPS" "$OPS_SHA" "$EXAM" "$EXAM_SHA" "$NEW" "$NEW_SHA"
```

Avec Rust, appeler `extended::plans::PlanBank::fit_relations`, puis les méthodes `encode`, `decode`, `predict`, `evaluate` ou `audit`. L’audit compare la valeur attendue après la prédiction. Il refuse le même jeu complet de questions et de passages, même réordonné et privé des annotations. Le contrôle par empreinte ne détecte pas un recouvrement partiel. Il faut maintenir les familles disjointes. Aucune mise à jour en ligne implicite. Pour ajouter des leçons, reconstruire une image neuve à partir de l’ensemble d’apprentissage enrichi, puis rejouer les contrôles avant de choisir l’image. Pour revenir en arrière, fournir la banque SMLPLAN01 ou omettre la banque.

## Classement et limites

Une observation sans annotation apporte un soutien à une à 24 formules donnant la valeur cible. Les observations sans candidat ou trop ambiguës sont écartées. La phase de classement nécessite des exemples contrastifs. Pour chaque entrée, elle oppose le meilleur candidat compatible au meilleur incompatible. Les variables sont des catégories fermées, les rôles locaux des arguments, les propriétés des valeurs intermédiaires, l’opération à l’ancêtre commun le plus proche de chaque paire de mentions et l’indice structurel de la formule. L’idée des paires est notamment décrite par [Roy et Roth, EMNLP 2015](https://aclanthology.org/D15-1202/). Les implémentations et les protocoles d’évaluation sont différents.

Douze passages dans un ordre pseudo-aléatoire reproductible, marge entière de 128, poids moyennés sur 65 536 cases signées de 16 bits. Des collisions d’indices sont possibles. La banque retient les signatures et soutiens, les poids et des empreintes globales. La mémoire temporaire des vecteurs de caractéristiques est plafonnée à 2²⁶ emplacements de 16 bits, hors allocations annexes. Une image reste limitée à 8 Mio et l’entraînement à 8 192 lignes. Les programmes appris exigent deux observations de soutien avec au moins deux indices communs, un vote positif et une sortie entière de 1 à 999 999. Le score ajoute au produit scalaire 1 024 fois la partie entière du logarithme en base deux du vote. Ce compromis a été étudié sur trois subdivisions des 4 094 exemples d’apprentissage. Le vote seul et le score appris seul ne donnent pas les mêmes réponses. Les limites de preuves, les contrôles de forme et la voie ANF restent inchangés.

## Mesure du 27 décembre 2026

Même binaire, même sélecteur SMLOPS02, mêmes journaux et limites sur CPU, Rust 1.89.0 en profil de développement. Les deux banques sont construites à partir des 4 094 lignes à trois colonnes du [découpage précédent](SML-TUTOR-PROGRAMMES-NUMERIQUES.md) du [TRAIN de GSM8K, OpenAI](https://github.com/openai/grade-school-math/tree/3101c7d5072418e28b9008a6636bde82a006892c). Aucune annotation de formule pour ces mesures. Aucun usage du TEST officiel. La réserve avait déjà servi au bilan V1. Elle a été rejouée pour le premier classement V2, puis de nouveau après les ajouts sur les unités et les effectifs. Un échec est passé de réponse fausse à refus. Aucun des deux jeux ne constitue une épreuve finale inédite. Le recouvrement historique du sélecteur préexistant est inconnu.

| Ensemble | V1 | V2 | Gains | Pertes | Erreurs V2 | Refus V2 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Développement | 169/1 422 | 215/1 422 | 65 | 19 | 929 | 278 |
| Réserve | 133/1 408 | 182/1 408 | 73 | 24 | 937 | 289 |

Les 1 207 échecs du développement comprennent 538 résultats numériquement accessibles avec les contraintes du catalogue V2, 401 valeurs absentes de cette recherche et 268 entrées non admises. Une égalité numérique ne démontre ni l’attribution correcte des rôles ni une compréhension complète. Ces résultats portent sur le changement d’image complet et ne permettent pas d’attribuer tous les gains au perceptron.

Deux rejeux de chaque mode. Sur les six ensembles, les valeurs, opérateurs et sources du défaut, du mode contrôlé, de l’extension et de la banque V1 restent identiques aux traces précédentes. Les banques V1 et V2 conservent 62/62, 96/96, 95/95 et 512/512 sur les contrôles ciblés, y compris les refus attendus. Les contrôles séparés conservent 24/24 en mémoire épisodique, 8/8 scénarios durables avec 40 réponses par version et 240/240 contrôles des quantités. Le fichier de tests numeric_relations.rs contient également 96 variantes synthétiques de partages et de suites. Elles sont distinctes des 96 contrôles bilingues historiques.

La banque V1 reconstruite est identique à la précédente. La V2 retient 2 176 observations et occupe 543 167 octets, contre 2 072 observations et 383 006 octets en V1. Les deux constructions V2 ont pris 3,41 et 3,70 s, avec la même empreinte. Les deux lectures du développement ont pris 1,39 et 0,68 s en V1, puis 2,01 et 1,04 s en V2. Les lectures de réserve ont pris 0,98 et 1,21 s en V1, puis 2,19 et 1,25 s en V2. Ces temps incluent le démarrage et les entrées-sorties sur environnement partagé en cours de compilation. Ils ne constituent pas une mesure de latence isolée.

L’objectif de 1 422 réponses correctes reste ouvert. L’image V2 demeure optionnelle et les fichiers d’apprentissage restent hors du dépôt.

## Stocks en français

Pour deux phrases de possession puis de mouvement du stock, le lecteur V2 reconnaît un ajout ou un retrait explicite. Il contrôle le nom de l’objet et le lien local avec le sujet de la question. Dans ce patron, il refuse notamment un propriétaire différent, une unité par période et un retrait qui rendrait le stock négatif. La règle suppose que le pronom de la seconde phrase désigne le propriétaire de la première. Elle ne résout pas la coréférence en général.

## Vérifications indépendantes avec SciRust

Deux routes supplémentaires du mode V2 utilisent le calcul rationnel local. Elles ne demandent ni copie des poids de SciAgent, ni dépendance à SciRust à l’exécution. Leurs tests s’appuient sur les sources de [Memorithm/scirust, révision dca8556](https://github.com/Memorithm/scirust/tree/dca85566757b298f5dc6ddfa1dcc39e516ae70c6).

- **Débits et vitesses**. Deux ou trois couples explicites, chacun avec une durée dans la même phrase. Pour une distance, une masse ou un volume total, convertir chaque débit et sa durée dans des unités compatibles avant d’additionner les contributions. Pour la moyenne, diviser par la durée cumulée. Une incompatibilité reconnue provoque un refus. Le [module de grandeurs physiques](https://github.com/Memorithm/scirust/blob/dca85566757b298f5dc6ddfa1dcc39e516ae70c6/scirust-units/src/lib.rs) sert de référence indépendante en unités SI, avec contrôle du résultat entier à 10⁻⁸ près. Il ne valide pas l’interprétation du texte.
- **Deux catégories**. Pour un effectif total N, deux quantités par élément a et b et un cumul T, le lecteur résout x + y = N et ax + by = T par élimination. Il vérifie la catégorie demandée, l’unité et l’existence d’une solution entière unique avec les deux effectifs positifs ou nuls. Le [solveur de contraintes](https://github.com/Memorithm/scirust/blob/dca85566757b298f5dc6ddfa1dcc39e516ae70c6/scirust-neuro-symbolic/src/constraint/csp.rs) cherche une première paire puis une seconde après exclusion de la première. Le banc compile le seul module amont inchangé et lui fournit la déclaration minimale du trait Reasoner.

Les patrons explicites ne couvrent pas les débits implicites, les durées elliptiques ou les relations complexes entre objets. Un énoncé hors patron peut atteindre une autre règle. Les contrôles ci-dessous portent sur des formulations synthétiques françaises et anglaises à valeurs variables. Ils ont servi pendant le développement. Aucun ne compte pour le bilan de 1 422.

| Contrôles | V1 | V2 avant ces routes | V2 avec ces routes | Résultats attendus |
| --- | ---: | ---: | ---: | --- |
| Débits et vitesses | 48/240 | 48/240 | 240/240 | 192 valeurs dont 48 durées déjà acquises, 48 refus |
| Effectifs | 0/144 | 0/144 | 144/144 | 48 solutions uniques, 48 impossibilités et 48 ambiguïtés |

### Rejouer les deux contrôles

Depuis le dépôt SML-GENIUS, fournir dans SCIRUST le chemin du dépôt SciRust où la révision indiquée est disponible. Les variables OPS, OPS_SHA, NEW et NEW_SHA sont celles de la lecture V2 ci-dessus. Pour le témoin V1, utiliser le chemin et l’empreinte de cette banque à la place de NEW et NEW_SHA. Les journaux du lecteur excluent la troisième colonne qui contient le corrigé.

```bash
set -euo pipefail
work=$(mktemp -d)
rev=dca85566757b298f5dc6ddfa1dcc39e516ae70c6
git -C "$SCIRUST" show "$rev:scirust-units/src/lib.rs" > "$work/units.rs"
git -C "$SCIRUST" show "$rev:scirust-neuro-symbolic/src/constraint/csp.rs" > "$work/csp.rs"
cp scripts/episodic/typed_counts_oracle.rs "$work/"
rustc --edition 2021 --crate-name scirust_units --crate-type rlib "$work/units.rs" -o "$work/libscirust_units.rlib"
rustc --edition 2021 --extern scirust_units="$work/libscirust_units.rlib" scripts/episodic/typed_rates_oracle.rs -o "$work/rates"
rustc --edition 2021 "$work/typed_counts_oracle.rs" -o "$work/counts"
bin=target/debug/sml-tutor-a5
for panel in rates counts
do
  "$work/$panel" > "$work/cases"
  awk -F '\t' '{printf "M\t%d\t%s\nQ\t-\t%s\n", NR-1, $1, $2}' "$work/cases" > "$work/journal"
  jsha=$(sha256sum "$work/journal" | cut -d' ' -f1)
  "$bin" --numeric-plan-read "$OPS" "$OPS_SHA" "$work/journal" "$jsha" "$NEW" "$NEW_SHA" > "$work/out"
  awk -F '\t' 'NR==FNR {gold[NR]=$3; n=NR; next} {sub(/ \[#.*/, "", $8); ok+=("v" $8=="v" gold[FNR]); m=FNR} END {print ok+0, "/", n; if (!n || n!=m) exit 1}' "$work/cases" "$work/out"
done
```

## Protéger les acquis durant un changement de banque

Le principe de consolidation et de séparation des tâches étudié dans [V888-BOOLEEN](https://github.com/Memorithm/V888-BOOLEEN/blob/11fabc0e239e62006888c85ae263cb1d6b08822f/src/fourier5_task_memory.rs) motive un contrôle de comportement local. Le lecteur ne charge aucun code ni poids de ce projet. L’outil compare deux images immuables sous le même sélecteur. Les deux prédictions précèdent la comparaison au corrigé. Aucune image n’est installée, même en cas de succès.

Utiliser un fichier de contrôle UTF-8 à trois colonnes séparées par une tabulation, dans l’ordre question, passage, réponse. Chaque réponse doit être un nombre dans le format exact du lecteur, par exemple 5, 3.5 ou 7/3, ou le texte littéral `I don't know.` pour un refus attendu. Les deux banques doivent être préparées sur des exemples distincts du contrôle. La même limite de 8 192 lignes et les contrôles d’identité de chacune s’appliquent.

```bash
"$bin" --numeric-plan-guard "$OPS" "$OPS_SHA" "$EXAM" "$EXAM_SHA" "$BASE" "$BASE_SHA" "$NEW" "$NEW_SHA"
```

Le JSON donne les lignes conservées en nombre, les indices des gains et pertes et les changements d’opération et de phrases citées sur les réponses encore justes. Les indices commencent à zéro. Un seul acquis perdu, une opération ou citation différente sur un acquis ou une référence sans aucun acquis suffit à renvoyer un code d’échec. La comparaison porte sur les réponses, leurs opérations et leurs références. Elle ne prouve pas l’équivalence des raisonnements, la validité des corrigés ni l’absence de régression sur des questions non rejouées.

Les quatre contrôles ciblés passent. Le passage de V1 à V2 est refusé pour les deux jeux de problèmes, malgré les gains nets. Conserver V1 pour les usages qui exigent ces acquis. Examiner les pertes sur développement et garder la réserve séparée. Ne jamais utiliser un index de ligne ou un corrigé pour choisir la réponse à l’exécution.

## Notes manquantes et vérification indépendante

Un barème explicite « sur 20 » ou « out of 100 » était pris pour une observation. Pour les questions prises en charge, le lecteur scalaire étendu et les deux banques distinguent désormais le plafond, les notes et la moyenne visée. Ils calculent la note nécessaire, vérifient les bornes, puis recalculent la moyenne en arithmétique rationnelle. Un refus de cette vérification est définitif sur ce patron. La lecture par défaut sans extension reste inchangée.

La règle suppose des notes sur la même échelle, de poids égaux, une seule note manquante, un barème et une moyenne cible tous deux explicites dans la question. Elle ne modélise ni les coefficients, ni les arrondis, ni les barèmes hétérogènes. Une liste mal comprise peut satisfaire une identité arithmétique tout en décrivant un autre problème. Le contrôle par substitution ne prouve donc pas la bonne interprétation de l’énoncé.

Contrôle de développement sur 192 cas synthétiques, français et anglais, 12 séries par langue et par plafond, quatre cibles par série. Une énumération entière de zéro au plafond fournit les références. Avant correction, aucune des 192 réponses ne convenait. Après correction, 96 valeurs et 96 refus attendus. Un vérificateur indépendant rejette également les 192 perturbations de plus ou moins un point. Ces essais utilisent deux formulations et ne mesurent pas la généralisation linguistique.

| Dépôt Memorithm examiné le 27 décembre 2026 | Utilité pour ce contrôle |
| --- | --- |
| [NeuralOperator, calcul de résidu](https://github.com/Memorithm/NeuralOperator/blob/2eba990da4779aeecfea1c4c288d8a6e552c48d8/crates/neural-operator-rust/src/lib.rs) | Réutilisation du principe de substitution dans la relation d’origine. La nouvelle règle ne résout aucune équation de Darcy. |
| [COGNO-1, décision lexicographique](https://github.com/Memorithm/COGNO-1/blob/5c34537c95a6eef00816d6600f727d04628403bd/crates/cogno-core/src/decision.rs) | Un score élevé ne compense jamais la violation d’une contrainte. Le banc externe appelle la fonction de décision sur des candidats dont le score est maximal. |
| [TDI-25, comparaison appariée](https://github.com/Memorithm/TDI/blob/26910f6ea4825b553445f95585b7de33fe7124f7/tdi-ai/src/tdi25_matched_reference.rs) | Même entrée et même cible pour les deux versions. Le contrôle externe vérifie aussi l’identité et le rôle de chaque résultat. Aucune campagne TDI lancée. |
| [ITD-34, prédiction sélective](https://github.com/Memorithm/itd-simulator/blob/384c18e085f682ff90674461693cf8b3ea338978/itd_research/uq.py) | Mesurer ensemble la couverture et le taux d’erreur des réponses retenues. Sur le développement, garder uniquement les réponses numériques communes aux deux banques conserve 150 succès sur 543 réponses. Cette sélection écarte aussi 65 bonnes réponses de V2. Aucun filtrage de ce type activé. |

Aucun des quatre dépôts n’est une dépendance du binaire. Les bancs externes sont des contrôles de développement et les chiffres portent uniquement sur les cas décrits.

La [mémoire de compétences V3](SML-TUTOR-COMPETENCES-NUMERIQUES.md) peut se construire séparément sur V1 ou V2. Chaque parcours a son propre contrôle de conservation.

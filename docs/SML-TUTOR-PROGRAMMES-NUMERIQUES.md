# Lecteur numérique étendu de SML-TUTOR

Évaluation du 27 décembre 2026 à partir de [SML-GENIUS f4f0046](https://github.com/Memorithm/SML-GENIUS/commit/f4f0046b0032615127406594b728b3fd2d564336). Le chemin par défaut, le mode contrôlé et la voie ANF de [l’audit précédent](SML-TUTOR-LECTEUR-NUMERIQUE.md) restent disponibles. Les nouveautés sont expérimentales et s’exécutent sur CPU. Les résultats actuels interdisent de conclure à une résolution générale.

## Calcul exact

Le binaire `sml-tutor-a5` et la fonction Rust `sml_tutor::episodic::operations::extended::calculate` interprètent une grammaire fermée. Chaque opération réduit une fraction. Les valeurs finies s’affichent sans arrondi et les autres sous forme de fraction irréductible. Seul un appel explicite à `round` demande un arrondi au plus proche, avec les égalités éloignées de zéro.

```bash
cargo build --locked -p sml-tutor --bin sml-tutor-a5
bin=target/debug/sml-tutor-a5
"$bin" --numeric-calc 'soit prix=12,50; soit net=prix*8*(1-15%); arrondi(net*1,2;2)' fr
"$bin" --numeric-calc '3x + 4 = 2x - 5'
"$bin" --numeric-calc 'convert(1/3;hour;minutes)'
"$bin" --numeric-calc 'median(20;7;12;9)'
```

Les résultats attendus sont 102, −9, 20 et 10,5. Les arguments sont séparés par un point-virgule. Utiliser `fr` pour lever l’ambiguïté entre la virgule décimale et le groupement anglais des milliers. Une suite de déclarations `let` ou `soit` précède éventuellement l’expression finale. Les constantes ne vivent que dans cette requête. Seule l’inconnue x est admise dans une équation affine à solution unique.

Les opérations comprennent +, −, ×, ÷, puissance entière, pourcentage postfixé, racine exacte, valeur absolue, quotient arrondi vers le bas ou vers le haut, modulo entier, PGCD et PPCM. Les agrégats comprennent somme, produit, minimum, maximum, étendue, moyenne, médiane, moyenne pondérée par couples valeur et poids, variance de population et écart type exact. La conversion ne traverse pas les dimensions ou les devises. Le mois n’a pas de durée fixe en jours.

Chaque fraction réduite admet des composantes de valeur absolue au plus 10¹⁸. Les intermédiaires sont contrôlés en i128. La grammaire limite chaque expression à 1 024 octets, 16 niveaux de profondeur, 16 constantes, 96 appels de lecture d’expression et 48 valeurs par agrégat. La valeur absolue d’un exposant entier est limitée à 32. Une erreur entraîne un refus, y compris pour une division par zéro, une racine irrationnelle ou une syntaxe incomplète.

## Lecture sur journal et lien au modèle

Une ligne M fournit le passage et l’identifiant de session. La ligne Q qui suit fournit la question. Le séparateur est la tabulation. Les expressions peuvent être fournies dans M, avec une commande comme « Calcule » ou « Solve » dans Q. Pour les énoncés libres, le lecteur recherche les nombres du passage et de la question, leurs rôles et leurs unités. Une réponse exige au moins une phrase du passage et au plus 1 024 octets de preuves. La limite est de 48 mentions, avec 2 048 octets pour la question et 16 384 pour le passage.

Les règles couvrent notamment les quantités écrites en lettres en français et anglais, les devis unitaires, les achats à plusieurs lignes, les frais fixes, les remises, les variations successives, les durées, les dates ISO, les trajets, les partages, les inventaires et la géométrie élémentaire. Leurs conditions lexicales sont limitées. Les nombres et unités sans espace, les ellipses, la portée des négations, les modifications de contexte, les ordres temporels et les comparaisons entre propriétaires restent des sources possibles d’erreur. Les calculs sur heures exigent un passage au lendemain explicite quand l’heure finale est antérieure.

`Selector::predict_extended` et `Selector::evaluate_extended` s’appliquent aux deux formats de leçon. Les questions entières courtes peuvent encore passer par la sélection contrôlée. La voie ANF refuse l’option étendue. Elle conserve ses deux opérations natives et ses reçus habituels.

```bash
"$bin" --numeric-read-pinned "$OPS" "$OPS_SHA" "$JOURNAL" "$JOURNAL_SHA"
"$bin" --numeric-read-pinned "$OPS" "$OPS_SHA" "$JOURNAL" "$JOURNAL_SHA" --checked-numbers
"$bin" --numeric-read-pinned "$OPS" "$OPS_SHA" "$JOURNAL" "$JOURNAL_SHA" --extended-numbers
"$bin" --numeric-eval "$OPS" "$OPS_SHA" "$DEV" "$DEV_SHA" --extended-numbers
```

## Choix de programmes en plusieurs étapes

`extended::plans::PlanBank` est une image auxiliaire. L’apprentissage faible énumère des formules fermées de deux à six mentions. Chaque opérande correspond à une occurrence. L’indexation commence dans le passage puis se poursuit dans la question. Les constantes 1 dans les facteurs de variation sont internes. Les parenthésages restent bornés, notamment pour cinq ou six mentions. Deux sondes fixes réduisent les doublons de formules. Ce procédé peut fusionner des expressions différentes.

Une observation d’apprentissage contribue si une à 24 formules atteignent sa cible. Une signature de rôles et de relations partage son vote entre les formules compatibles. Le score repose sur la similarité de Dice entière élevée à la puissance neuf, choisie par comparaison interne sur les données d’apprentissage. Une formule nécessite deux observations de soutien. La banque auxiliaire accepte au plus 8 192 lignes d’apprentissage, 128 indicateurs par signature et 8 Mio par image. Sa sortie apprise est limitée aux entiers strictement positifs à six chiffres. Les routes de calcul exact et de lecture contrôlée passent en premier. La prédiction apprise intervient uniquement après leur refus sur les problèmes admissibles et peut produire des réponses erronées. Les formules choisies sont tracées sur stderr.

Les fichiers d’apprentissage et d’évaluation ont trois colonnes séparées par une tabulation, dans l’ordre question, passage, réponse. Le chemin avec banque attend un entier non signé dans la dernière colonne. L’entrée d’évaluation doit être distincte des images d’apprentissage. La vérification d’identité globale ne détecte pas à elle seule une intersection partielle. L’utilisateur de l’API doit séparer les familles en amont.

```bash
"$bin" --numeric-plan-fit "$TRAIN" "$TRAIN_SHA" "$BANK"
BANK_SHA=$(sha256sum "$BANK" | cut -d' ' -f1)
"$bin" --numeric-plan-read "$OPS" "$OPS_SHA" "$JOURNAL" "$JOURNAL_SHA" "$BANK" "$BANK_SHA"
"$bin" --numeric-plan-eval "$OPS" "$OPS_SHA" "$DEV" "$DEV_SHA" "$BANK" "$BANK_SHA"
"$bin" --numeric-plan-audit "$OPS" "$OPS_SHA" "$DEV" "$DEV_SHA" "$BANK" "$BANK_SHA"
cargo test --locked -p sml-tutor --test numeric_extended --test numeric_anf_cli
```

La commande d’audit produit une observation JSON par ligne. La prédiction précède la comparaison avec la référence. Un résultat exact peut survenir par coïncidence. Le diagnostic d’accessibilité concerne exclusivement la bibliothèque bornée de formules. Même si la bonne valeur y figure, d’autres contrôles peuvent empêcher sa sélection.

## Résultats appariés

Mêmes entrées et mêmes images de base, exécutions CPU locales avec Rust 1.89.0 et le profil de développement du dépôt. Les sorties par défaut après modification sont identiques aux sorties initiales sur les six séries pour la valeur, l’opération et les références. Deux rejeux par configuration. Aucune promotion de poids.

| Série | Défaut initial et actuel | Contrôlé | Étendu | Étendu avec banque |
| --- | ---: | ---: | ---: | ---: |
| 13 lectures, 10 sommes, 7 écarts, 32 refus | 25/62 | 62/62 | 62/62 | 62/62 |
| 24 sommes, 24 écarts et 48 refus, moitié en français | 13/96 | 96/96 | 96/96 | 96/96 |
| 70 énoncés et 25 refus de la nouvelle suite | 3/95 | 7/95 | 95/95 | 95/95 |
| 16 patrons avec 32 variantes chacun | 1/512 | 1/512 | 512/512 | 512/512 |
| Développement GSM8K | 25/1 422 | 20/1 422 | 78/1 422 | 169/1 422 |
| Réserve GSM8K | 21/1 408 | 17/1 408 | 65/1 408 | 133/1 408 |

Les quatre premières séries sont synthétiques et ciblées. Les 96 cas imposent aussi l’opération et les références attendues. La suite publique utilise des exemples créés pour ces règles. Le rejeu épisodique séparé conserve 24/24, les scénarios de mémoire durable 8/8 avec 40 réponses par version et les contrôles de quantités typées 240/240.

Les trois ensembles mathématiques proviennent du [TRAIN de GSM8K publié par OpenAI](https://github.com/openai/grade-school-math/tree/3101c7d5072418e28b9008a6636bde82a006892c), empreinte SHA-256 `17f347dc51477c50d4efb83959dbb7c56297aba886e5544ee2aaed3024813465`. Les questions sont regroupées après normalisation de la casse, des chiffres et de la ponctuation. Le reste de la division par cinq des huit premiers chiffres hexadécimaux du SHA-256 de famille donne le groupe. La classe 0 reste le développement, la classe 1 constitue la réserve, les autres servent à ajuster la banque. Un représentant par famille admissible, réponse entière de six chiffres au plus, puis séparation de la dernière question du passage. Les groupes contiennent respectivement 1 422, 1 408 et 4 094 lignes. La réserve a été mesurée après fixation du code. Aucun accès au TEST officiel. Le recouvrement historique des poids V2 est inconnu.

La banque de 383 006 octets conserve 2 072 observations sur 4 094. Deux apprentissages ont produit la même empreinte. Les deux durées ont été de 1,52 et 1,98 s. Sur 1 422 lignes, le nouveau défaut a pris 114 et 127 ms, l’extension 241 et 243 ms, la banque 781 et 784 ms. Ces mesures englobent le processus et les entrées-sorties sur machine partagée. Aucune affirmation d’accélération.

Sur le développement, 167 gains et 23 pertes par rapport au défaut donnent 169 valeurs exactes, 975 réponses erronées et 278 refus. Parmi les 1 253 échecs, 551 valeurs sont présentes dans les formules énumérées, 434 en sont absentes et 268 lignes sont hors admission de la recherche. Par rapport aux règles étendues seules, la banque ajoute 91 succès et aucune perte. Sur la réserve, 132 gains et 20 pertes face au défaut donnent 133 valeurs exactes, 987 erreurs et 288 refus. La banque ajoute 68 succès aux règles seules. Les refus restent au dénominateur.

**Décision.** L’objectif de 1 422/1 422 demeure ouvert. La banque reste expérimentale et hors du dépôt. Pour revenir au comportement initial, omettre les options et employer la lecture numérique ordinaire. Aucune conversion des leçons V1/V2 ou des journaux n’est requise.

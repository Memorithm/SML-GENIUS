# A9 • Routage de spécialistes et mémoire lexicale

Expérience optionnelle rattachée à sml-tutor-a5, base b0a35d87ff94aaee36c9746e0c22199bceabc5ff. Aucun déploiement. Les modes antérieurs conservent leurs interfaces. Les données, poids et historiques privés restent hors du dépôt.

## Utilisation

Préparer les banques A6 et A8 et le processus de recherche décrit dans [A8](SML-TUTOR-A8.md). Utiliser un dossier de session privé distinct. A8 et A9 conservent les conversations en clair sur disque. Un seul écrivain par dossier. Les identifiants affichés sont locaux à une session et peuvent changer au compactage.

    cargo build --release --locked -p sml-tutor --bin sml-tutor-a5
    bin=target/release/sml-tutor-a5
    args=(a6/science.tsv a6/banks a8/banks ./ccos-a8 broad/out a9)
    "$bin" --a9-chat "${args[@]}" ./session-privee

Le dossier broad/out contient francais, new, science-en, science-fr et tasks. Le dossier a9 contient FR, EN et graph.tsv. Chaque spécialiste contient counts.a5 et COMPLETE. Les sept fichiers de poids et le graphe doivent correspondre à la sélection figée dans a9.rs. Les experts sont des prédicteurs d’octets. Le routeur sélectionne le coût minimal sur la fin de la question, dans la limite de 256 octets. Ce choix mesure une affinité linguistique. Le score de recherche associe BM25, recouvrement lexical, variantes, associations et coût du passage selon le spécialiste.

- /sources suivi d’une question affiche le spécialiste sélectionné et jusqu’à cinq passages. Les passages peuvent appartenir à la même session.
- Une déclaration de forme clé = valeur peut être corrigée par /correct clé = nouvelle valeur. Cette commande nécessite une clé de session déjà connue. Les notes permanentes sont indépendantes.
- Une question terminée par ? reçoit un extrait. Le garde-fou maintient les abstentions A8 et vérifie les premiers termes requis avant une substitution. Le mode de réponse plus permissif reste limité au banc.
- /usage, /compact, /reset et /save suivent les règles A8.

## Apprentissage et contrôles

Les deux tables locales supplémentaires sont entraînées avec le calcul natif Model sur les partitions TRAIN privées. Le graphe associe des mots voisins à partir des mêmes textes, une séquence par ligne, sans les réponses du banc. Il n’établit pas de relation logique. La sortie est déterministe grâce au tri des mots et des ex æquo.

    rustc -O --edition 2021 scripts/a9/associate.rs -o associate
    ./associate a9/FR.train a9/EN.train > a9/graph.tsv
    "$bin" --a9-bench "${args[@]}" a9/blind.txt > a9/paired.tsv

Le banc attend 500 cas indépendants. Chaque ligne M contient l’ordinal local de session et le texte cité d’un message avec date et rôle. Les champs sont séparés par des tabulations. Terminer chaque cas par une ligne Q contenant son numéro séquentiel depuis zéro et la question. Neutraliser le signe égal et les questions terminales dans les citations afin de conserver tous les passages dans les deux index. Ne pas fournir les réponses, identifiants des sessions pertinentes, catégories ou annotations au moteur. L’index en mémoire est détruit après chaque question.

Le TSV de sortie contient numéro, jetons, spécialiste, sessions BM25 initiales, sessions reclassées, extrait A8, extrait candidat, extrait protégé, sessions avec expert fixe new, puis sessions sans associations. Les listes sont dédoublonnées et limitées à cinq sessions parmi les seize passages candidats. Conserver cette sortie privée. Les deux dernières colonnes isolent le routage et les associations. Le texte restitué est une citation du dialogue. Une sous-chaîne commune à la référence ne démontre pas une réponse correcte. Une régression sur une famille ou sur l’abstention suspend la promotion. Pour revenir à A8, utiliser --a8-chat avec ses banques et son répertoire d’origine.

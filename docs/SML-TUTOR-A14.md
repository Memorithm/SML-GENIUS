# SML-TUTOR A14 • Vérifier les extraits et classer les notes

Expérience CPU sur la base SML-GENIUS A13 `a9e1c1de97846111d90a2262f91ca69e1ab6440b`. La sélection initiale des documents, le moteur CCOS-core, les quatre niveaux de mémoire et les poids A13 restent figés. A14 est facultatif. Aucun changement de service, de déploiement ou de technologie de recherche.

## Reproduire sur une machine de recherche autorisée

Le programme est intégré à crates/sml-tutor/src/bin/sml-tutor-a5.rs. Sous Linux x86-64, utiliser Rust 1.89.0 et les banques privées de [la campagne A13](SML-TUTOR-A13.md). Les conversations restent en clair. Créer un dossier distinct pour chaque variante.

    cargo build --locked --release -p sml-tutor --bin sml-tutor-a5
    bin=target/release/sml-tutor-a5
    bash scripts/a14/replay.sh a14/train.tsv a13/weights a14/rejeu
    (cd a14/rejeu && sha256sum --strict -c COMPLETE)
    args=(a6/science.tsv a6/banks a8/banks a9/ccos broad/out a9 a10/full "$(cat a10/full/PIN)" a11/fit/pointer.bin a12/selector.bin)
    "$bin" --a13-flex-chat "${args[@]}" a14/rejeu 1024 ./temoin
    "$bin" --a14-chat "${args[@]}" a14/rejeu 1024 ./variante

Exemple de dialogue synthétique à entrer dans chaque mode.

    Le projet Estran vise à stabiliser les dunes.
    Le projet Estran est piloté par Iris.
    Pour Estran la remise est attendue en janvier.
    Résume le projet Estran ?
    Le projet Estran est piloté par Luc.
    Résume le projet Estran ?

La variante peut citer la troisième note telle quelle dans une synthèse. Deux responsables contradictoires doivent provoquer une abstention. Le retour à --a13-flex-chat ou --a13-chat et à son dossier initial désactive toutes les nouveautés.

## Apprentissage du lecteur français

Les données viennent de la partie piaf du [corpus frenchQA de CATIE-AQ](https://huggingface.co/datasets/CATIE-AQ/frenchQA/tree/39b678ad23eef447fb6eda390b17388ae8457718). Les poids A13, les passages et questions d’évaluation restent hors du dépôt. Le dérivé d’apprentissage privé comporte quatre champs séparés par des tabulations. Le premier vaut T ou D. Les suivants sont la question, le contexte et la réponse. Le script de rejeu en contrôle l’empreinte avant toute écriture. Aucun fichier TEST n’est requis pour entraîner le modèle.

Un ensemble de 64 arbres apprend la pertinence d’un passage. Un autre de 88 arbres apprend la correspondance exacte de cinq extraits candidats au plus par phrase. Les exemples positifs sont annotés. Les textes concurrents proviennent du même ensemble de données, avec tirage aléatoire et présélection lexicale. La partition de calibration est distincte par passage. Les arbres utilisent la perte logistique et une profondeur maximale de quatre. Le texte des questions d’apprentissage n’est pas chargé en inférence.

Le lecteur vérifie les indices du passage, les noms et les quantités. Il tient compte de l’accord entre l’extrait d’A13 et celui d’A14 et privilégie un extrait déjà accepté par A13 dans la même source lorsque les contrôles le permettent. Les seuils de base sont déterminés sur D. Les règles qui les combinent avec la décision d’A13 ont été étudiées sur les premiers bancs de lecture. Les scores ne sont pas des probabilités calibrées. Les calculs structurés, l’historique personnel explicite et les questions reconnues comme anglaises conservent leurs voies existantes.

## Synthèses bilingues

Au démarrage, 156 fragments annotés de roles14.txt servent à reconnaître les rôles par proximité des mots, paires de mots et groupes de quatre caractères. Les phrases reconnues par le rédacteur A13 gardent la formulation apprise. Pour les autres, un rôle suffisamment distinct peut autoriser une citation exacte de l’observation. Toute citation est contrôlée dans le journal et décomptée du budget de justificatifs. La détection des corrections et de la négation est incomplète. Les noms de projet doivent encore tenir en un seul mot. Cette expérience ne démontre ni génération libre ni compréhension générale.

## Contrôle comparatif

    "$bin" --a13-bench "${args[@]}" a14/rejeu 1024 a9/blind.txt > temoin.tsv
    "$bin" --a14-bench "${args[@]}" a14/rejeu 1024 a9/blind.txt > variante.tsv
    cmp <(cut -f1-15 temoin.tsv) <(cut -f1-15 variante.tsv)
    cargo test --locked -p sml-tutor --bin sml-tutor-a5

Chaque banc attend 500 groupes de messages et questions sans les réponses. Les quinze premières colonnes sont historiques. La colonne 16 contient une proposition de lecture et la colonne 17 la décision complète. Les clés de réponse appartiennent au seul évaluateur. Mesurer séparément la correspondance exacte, la part exacte parmi les réponses données, les refus corrects sans source, les gains et pertes par question. Le plafond de 1 024 octets concerne les justificatifs sélectionnés. Les poids, l’index, le classement, le texte généré et les allocations temporaires occupent de la mémoire supplémentaire.

## Comparaison des deux politiques

Les commandes --a14-chat et --a14-bench appliquent la vérification complémentaire des indices lexicaux du passage. Les commandes --a14-wide-chat et --a14-wide-bench gardent les mêmes modèles, le même classement et le même budget mais désactivent uniquement ce dernier filtre. Elles servent à mesurer le compromis entre le nombre de bonnes réponses retrouvées et les affirmations sans support. Le mode strict est la référence A14, sans activation automatique à la place d’A13.

    "$bin" --a14-wide-bench "${args[@]}" a14/rejeu 1024 a9/blind.txt > couverture.tsv

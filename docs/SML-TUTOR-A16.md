# SML-TUTOR A16 • Relier plusieurs souvenirs

Expérience bilingue sur CPU, à partir de [SML-GENIUS A15](https://github.com/Memorithm/SML-GENIUS/commit/8bb26b35327b043288a5e27b39c60de0202c8ca4). Le point d’entrée est crates/sml-tutor/src/bin/sml-tutor-a5.rs. Le mode A15 et le format du journal restent disponibles. Les nouveaux calculs sont optionnels. Aucun entraînement en ligne, déploiement, accès distant ou changement de CCOS-Enterprise.

## Entraînement reproductible

Utiliser Rust 1.89.0 sur Linux x86-64 et les fichiers privés autorisés de la campagne. Les commandes partent du dépôt avec les banques privées de travail présentes à la racine.

    bash scripts/a16/replay.sh a16/train.tsv a15/weights a16/rejeu
    (cd a16/rejeu && sha256sum --strict -c COMPLETE)
    cargo test --locked -p sml-tutor --bin sml-tutor-a5
    cargo build --locked --release -p sml-tutor --bin sml-tutor-a5

Le lanceur vérifie les empreintes des entrées, des cinq composants gelés et du nouveau modèle. Il refuse un dossier de sortie existant. Les fichiers d’origine, les poids et les conversations ne sont pas publiés. Le fichier privé contient cinq champs TSV, langue, partition, question, passage, réponse. Les partitions proviennent des exemples T et D non traduits du protocole A13, après exclusion des passages réservés, avec sélection d’un quart environ des questions anglaises par empreinte. Les sources sont [PIAF d’Etalab](https://huggingface.co/datasets/etalab-ia/piaf/tree/bda8c063bc7297180796cd835d1974c0bc71c521) et [SQuAD de Rajpurkar et collaborateurs](https://huggingface.co/datasets/rajpurkar/squad/tree/7b6d24c440a36b6815f21b70d25016731768db1f). LongMemEval-S et NewsQuadFR sont exclus de ce nouvel apprentissage.

- Le classifieur de plan apprend sept décisions par régression logistique multinomiale sur les mots et les paires adjacentes. Les six passes utilisent 6 570 questions synthétiques et 2 160 exemples de rapprochement entre fragment de question et observation. Les tâches portent sur la date, l’écart temporel, l’ordre, la somme et la différence. Une classe supplémentaire laisse la main à A15.
- Le vérificateur de réponse personnelle apprend à distinguer les extraits exacts des autres propositions, y compris dans des passages concurrents. Il utilise 17 329 exemples en T et 2 497 en D. Les propositions viennent du lecteur gelé. Les seuils de décision sont ajustés sur D et sur une série synthétique supplémentaire de 6 048 candidats personnels. Ce transfert depuis des questions encyclopédiques et des dialogues courts peut échouer sur des historiques réels.
- Les poids appris sont dans reason.bin, 114 820 octets. Les calculs de calendrier, les conversions d’unités, les contrôles de contradiction et les formulations sont programmés. La sélection des indices repose sur le modèle et des conditions lexicales strictes. Le moteur ne doit pas interpréter la date d’un message comme celle d’un événement sans expression temporelle explicite.

## Comparaison à ressources égales

    bin=target/release/sml-tutor-a5
    args=(a6/science.tsv a6/banks a8/banks a9/ccos broad/out a9 a10/full "$(cat a10/full/PIN)" a11/fit/pointer.bin a12/selector.bin a16/rejeu 1024)
    for mode in a15 a16-plan a16-verify a16; do
      "$bin" "--$mode-bench" "${args[@]}" a9/blind.txt >"$mode.tsv"
      cmp <(cut -f1-16 a15.tsv) <(cut -f1-16 "$mode.tsv")
    done

La dernière colonne contient la décision à mesurer. La comparaison doit vérifier séparément les gains, pertes et refus sur les mêmes questions et les mêmes historiques. Les seize colonnes inchangées incluent le classement initial et la proposition brute. Le module de planification peut ensuite chercher des indices dans le journal. Il examine les 32 premiers passages classés, les 64 plus récents et au plus 24 occurrences récentes par mot pour douze mots de chaque opérande. Le budget partagé de 1 024 octets borne les justificatifs sélectionnés, sans plafonner la mémoire vive globale. Un identifiant de passage ne garantit pas une session distincte.

## Exemple de dialogue

Ouvrir des répertoires séparés pour les essais. Les journaux sont conservés en clair.

    "$bin" --a15-chat "${args[@]}" ./session-temoin
    "$bin" --a16-chat "${args[@]}" ./session-essai

Saisir les mêmes lignes dans les deux sessions.

    2024/03/01 (Fri) 08:15 user J'ai reçu le colis hier.
    2024/03/06 (Wed) 11:15 user J'ai installé la batterie il y a deux jours.
    Quelle est la date de la réception du colis ?
    Explique combien de jours entre la réception du colis et l’installation de la batterie ?

Le préfixe Explique ou Explain demande les deux valeurs et leurs références lorsque le plan est reconnu. Le moteur peut refuser une demande à cause d’une expression ambiguë, d’une unité incompatible, d’un fait manquant ou d’un conflit. Le retrait des options A16 et la reprise de la session témoin avec les poids d’origine rétablissent A15.

## Portée

Les cas artificiels, même avec des faits inversés et des distracteurs, partagent leur structure avec les exercices de développement. Mesurer aussi des formulations moins contraintes. Les égalités normalisées LongMemEval-S et NewsQuadFR sont des diagnostics internes. Une égalité littérale peut manquer une réponse sémantiquement valable. Une bonne sélection d’identifiants ne suffit pas à démontrer une compréhension ou une génération autonome générale.

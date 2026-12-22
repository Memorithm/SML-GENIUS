# SML-TUTOR A12 • Composer une réponse à partir de souvenirs

Mode de recherche en Rust, base A11 `eb66a8251bb32751f21a32ab5c0ccc2db1a9ff11`. Point d’entrée dans `crates/sml-tutor/src/bin/sml-tutor-a5.rs`. Conserver les poids, les journaux de conversation et les données de travail privés. Les fichiers de dialogue sont en clair. Cette version ne déclenche aucune action externe.

## Démarrage

Préparer les banques et le processus CCOS décrits dans [A11](SML-TUTOR-A11.md). Une instance par répertoire de dialogue.

    cargo build --release --locked -p sml-tutor --bin sml-tutor-a5
    bin=target/release/sml-tutor-a5
    args=(a6/science.tsv a6/banks a8/banks ./ccos-a8 broad/out a9 a10/full "$(cat a10/full/PIN)" a11/fit/pointer.bin)
    "$bin" --a12-chat "${args[@]}" a12/selector.bin 1024 ./session-a12

### Essai de décision

    Mon budget est de 1200 €.
    Le délai maximal est de 8 jours.
    Atlas coûte 940 €.
    Atlas prend 7 jours.
    Boréal coûte 1150 €.
    Boréal prend 5 jours.
    Compare Atlas et Boréal et choisis le plus rapide.
    Si mon budget passe à 1000 €, compare Atlas et Boréal et choisis le plus rapide ?
    Compare Atlas et Boréal et choisis le plus rapide.

Les choix attendus sont Boréal, Atlas, Boréal. La simulation n’écrit aucun fait. La comparaison admet deux à six solutions nommées, un budget, une échéance et un coût et une durée par option. Indiquer explicitement les unités. Une comparaison consulte aussi les entrées de l’index portant sur les contraintes, les prix et les durées, même quand les termes « budget » et « délai » sont absents de la question. Au-delà de 512 passages distincts pour ces termes, elle s’abstient afin de ne pas écarter silencieusement une contrainte contradictoire. Cette limite du nombre de candidats est indépendante du plafond de 1 024 octets des justificatifs. Sans préférence, le moteur conserve les solutions que les autres ne dominent pas à la fois sur le prix et le délai.

### Essai d’explication

    La livraison est retardée parce que le contrôle est bloqué.
    Le contrôle est bloqué car le capteur manque.
    Pourquoi la livraison est-elle retardée ?

Pour les implications, employer « Si le capteur est calibré et la batterie est chargée alors le banc est prêt. » puis « Peut-on déduire que le banc est prêt ? ». Les deux observations doivent être disponibles. Les règles chaînées sont limitées en profondeur. L’algorithme recherche des prémisses explicites, écarte les cycles et refuse certaines négations ou causes concurrentes. Un témoignage causal fourni par un utilisateur reste une assertion de cet utilisateur.

### Essai de trajectoire

    /learn 2026-01-02 stock = 100
    /learn 2026-01-15 stock = 80
    /learn 2026-01-28 stock = 115
    Résume la tendance du stock.

Le rapport décrit les variations intermédiaires, le retournement et le bilan net. Deux à douze observations datées avec une unité commune sont acceptées. Pour un bilan arrêté à une date, ajouter « au 2026-01-15 ». Les faits appris avec /learn survivent à /reset comme dans A11.

## Fonctionnement et limites

Chaque sous-question possède son classement propre. Le moteur partage un plafond de 256, 512 ou 1 024 octets de texte justificatif entre les lectures. Les index, le calcul transitoire et la rédaction occupent une mémoire distincte. Les réponses et les demandes impératives reconnues ne deviennent pas des observations. Un résumé libre reprend au plus quatre extraits attribués. Des phrases courtes, fragmentées ou reformulées peuvent être ignorées. Les identifiants de passage sont propres à l’index.

Les calculs, les plans d’explication et la réalisation des phrases reposent sur des règles contrôlées. Une sélection statistique complète le lecteur A11 quand celui-ci s’abstient. Le nouveau sélecteur apprend à ordonner des hypothèses d’extraits produites phrase par phrase. L’apprentissage porte sur 24 caractéristiques, dont le recouvrement lexical, la marge du lecteur, la position et la forme des mots. Les deux seuils linguistiques sont choisis sur DEV, en retirant aussi les phrases contenant la réponse pour simuler des distracteurs. Le contrôle final examine les nombres, la fréquence et les unités. Les résultats restent sensibles à la formulation. Ce mécanisme ne garantit ni la vérité des sources, ni la complétude d’un récit, ni l’absence d’erreur d’attribution.

## Réplication et comparaison

Le pilote CPU local reçoit le lecteur et le fichier train-dev.tsv du rejeu A11. Les empreintes sont vérifiées avant et après. Les lignes TEST sont refusées. Aucune conversation privée ne met automatiquement les poids à jour. Pour lancer sur un autre hôte, passer par RemoteOps après admission.

    bash scripts/a12/replay.sh essai-a11/fit/pointer.bin essai-a11/train-dev.tsv nouvel-essai-a12
    "$bin" --a11-bench "${args[@]}" 1024 blind.txt > baseline.tsv
    "$bin" --a12-bench "${args[@]}" a12/selector.bin 1024 blind.txt > paired.tsv
    cut -f1-14 paired.tsv | cmp - baseline.tsv

Chaque exécution rejoue 500 questions sans réponses de référence. Les 14 premières colonnes sont la sortie A11 complète. La quinzième contient la réponse A12. Conserver les références dans le seul processus de notation. Plusieurs observations du banc ont motivé des corrections, notamment sur les quantités. Réserver un banc indépendant à la décision de promotion. Revenir aux modes A11 ou A8 avec les répertoires antérieurs pour désactiver A12.

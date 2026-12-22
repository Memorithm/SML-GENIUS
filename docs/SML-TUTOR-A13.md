# SML-TUTOR A13 • Planifier, rédiger et vérifier

Version de recherche sur la base A12 `b16135ec69c1c66daef64b3462e2bd30ad8a5a72`. Point d’entrée dans `crates/sml-tutor/src/bin/sml-tutor-a5.rs`. Le moteur de recherche et les poids historiques sont inchangés. Le mode par défaut reste inchangé. A13 n’exécute aucune action sur un système externe.

## Démarrage

Préparer les banques et le processus de recherche selon [A12](SML-TUTOR-A12.md). Conserver le répertoire du dialogue en privé. Les conversations sont en clair. Le dossier A13 contient spans.bin, anchors.bin et discourse.bin. Le chargeur vérifie les tailles et les empreintes des trois modèles. Aucun téléchargement implicite.

    cargo build --release --locked -p sml-tutor --bin sml-tutor-a5
    bin=target/release/sml-tutor-a5
    args=(a6/science.tsv a6/banks a8/banks ./ccos-a8 broad/out a9 a10/full "$(cat a10/full/PIN)" a11/fit/pointer.bin a12/selector.bin)
    "$bin" --a13-chat "${args[@]}" a13/weights 1024 ./session-a13

## Synthèses apprises

    Le projet Noroît vise à diminuer le temps d’attente.
    Le projet Noroît est piloté par Sofia.
    La livraison de Noroît est prévue le 14 mars 2027.
    Le projet Noroît est bloqué par le retard du fournisseur.
    La prochaine étape de Noroît est de tester le nouveau module.
    Résume le projet Noroît.
    Résume les risques du projet Noroît.
    Présente le calendrier du projet Noroît.
    Le projet Noroît est piloté par Omar.
    Résume le projet Noroît.

Les trois premières réponses devraient commencer respectivement par l’objectif, le blocage puis la date. La dernière devrait refuser de départager deux responsables incompatibles. Les noms de projet sont formés d’un mot alphanumérique. Conserver la casse dans les faits et la question.

La source originale scripts/a13/discourse.txt décrit 14 exemples de plans et 31 paires de phrases annotées. Le modèle apprend les rangs par indice lexical, les transitions entre sept rôles par langue et les probabilités des mots suivants selon les deux mots précédents et le rôle. La recherche garde au plus huit suites candidates et vérifie que le nom et la valeur de chaque fait sont copiés exactement une fois. Le texte justificatif provient des observations utilisateur reconnues. Le système vérifie de nouveau le passage et cite son identifiant. Les phrases reconnues sont bornées par les alignements du corpus. Les paraphrases hors de ces patrons restent fragiles. Des notes libres peuvent relever du résumé extractif A12. Il ne s’agit pas d’une génération de texte libre généraliste.

## Questions courtes et vérification

Deux modèles de sélection, un par langue, apprennent une distribution conjointe sur les bornes d’un extrait de un à douze mots. L’apprentissage maximise la probabilité de l’extrait dans la phrase source. Un classifieur logistique sépare les phrases justificatives des phrases concurrentes du même document. L’arrêt par époque et les seuils utilisent DEV. La calibration complémentaire estime la rareté des mots sur les documents TRAIN distincts et le 98e percentile du recouvrement sur des groupes de textes de validation. Ces groupes peuvent contenir des paragraphes du même article. Ce percentile ne garantit aucun taux d’erreur en production.

A13 conserve les calculs contrôlés et les réponses déjà étayées d’A12 sous réserve de vérifications supplémentaires, puis tente de répondre aux demandes laissées ouvertes. Il contrôle notamment les quantités, les périodes délimitées, les noms et la concurrence entre hypothèses. Les calculs et plusieurs refus sont programmés. La présence d’un passage compatible ne démontre ni sa vérité ni son actualité.

Le plafond partagé de 256, 512 ou 1 024 octets concerne les justificatifs sélectionnés par réponse. Le classement, les poids, le journal et les calculs intermédiaires sont distincts de ce budget. Une recherche de synthèse est limitée à 512 passages indexés pour le nom du projet. Les réponses et requêtes reconnues restent hors des observations.

## Rejeu et retour arrière

L’apprentissage CPU hors ligne utilise un dérivé privé TSV (langue, partition T ou D, question, contexte, réponse) contrôlé par empreinte. Les exemples de test et les clés du banc restent séparés. Exécuter avec Rust 1.89.0 et un nouveau répertoire de sortie.

    bash scripts/a13/replay.sh a13/train-dev.tsv nouvelle-sortie
    (cd nouvelle-sortie && sha256sum -c COMPLETE)
    "$bin" --a12-bench "${args[@]}" 1024 blind.txt > baseline.tsv
    "$bin" --a13-bench "${args[@]}" nouvelle-sortie 1024 blind.txt > paired.tsv
    cut -f1-15 paired.tsv | cmp - baseline.tsv

Chaque banc attend 500 groupes de messages et questions sans clés de réponses. La colonne 16 expose le meilleur extrait brut avant vérification. La colonne 17 contient la décision complète A13. La colonne brute sert uniquement au diagnostic. La comparaison A12 contre A13 mesure la chaîne complète. Les bancs consultés pendant les corrections servent à l’exploration. Réserver des données inédites à toute décision de promotion. Reprendre le dialogue antérieur avec --a12-chat et son répertoire initial pour revenir à A12.

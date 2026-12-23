# SML-TUTOR A15 • Délimiter les réponses et rapprocher les souvenirs

Expérience CPU sur la base de [SML-GENIUS A14](https://github.com/Memorithm/SML-GENIUS/commit/9432c7d79de7e29f58d83206ce4841dcb4658bf0). Le point d’entrée est crates/sml-tutor/src/bin/sml-tutor-a5.rs. Aucun changement de modèle par défaut, d’index CCOS-core, de déploiement ou de technologie de recherche.

## Rejeu privé

Linux x86-64, Rust 1.89.0, entrées autorisées de la campagne A15 et banques de la [campagne précédente](SML-TUTOR-A14.md). Le dérivé de travail privé comporte quatre colonnes TSV, partition T ou D, question, passage, réponse. Les empreintes des données et des poids sont vérifiées avant et après le calcul. La partition de test n’est jamais fournie à l’entraîneur.

    cargo build --locked --release -p sml-tutor --bin sml-tutor-a5
    cargo test --locked -p sml-tutor --bin sml-tutor-a5
    bash scripts/a15/replay.sh a15/train.tsv a14/weights a15/rejeu
    (cd a15/rejeu && sha256sum --strict -c COMPLETE)
    bin=target/release/sml-tutor-a5
    args=(a6/science.tsv a6/banks a8/banks a9/ccos broad/out a9 a10/full "$(cat a10/full/PIN)" a11/fit/pointer.bin a12/selector.bin a15/rejeu 1024)
    "$bin" --a14-chat "${args[@]}" ./session-temoin
    "$bin" --a15-chat "${args[@]}" ./session-variante

Utiliser des dossiers distincts. Le journal reste en clair. Pour revenir en arrière, utiliser le dossier A14 initial et sa commande --a14-chat ou --a14-wide-chat.

## Apprentissage du lecteur

Les poids A14 sont gelés. Les sources françaises sont [PIAF d’Etalab](https://huggingface.co/datasets/etalab-ia/piaf/tree/bda8c063bc7297180796cd835d1974c0bc71c521) et les sous-ensembles piaf et pragnakalp/squad_v2_french_translated de [CATIE-AQ frenchQA](https://huggingface.co/datasets/CATIE-AQ/frenchQA/tree/39b678ad23eef447fb6eda390b17388ae8457718). Les 16 767 exemples T proviennent des données d’apprentissage antérieures. Le réglage utilise les 759 exemples D d’A14, séparés par passage normalisé. La réservation exclut les questions et passages NewsQuadFR de l’apprentissage. La traduction automatique et le dédoublonnage par égalité normalisée ne garantissent pas la qualité sémantique ou l’absence de paraphrases.

Pendant cinq passes, le lecteur apprend par vraisemblance conditionnelle avec AdaGrad à choisir les deux extrémités d’un extrait contenant un mot témoin. Il énumère des segments contigus de 12 mots et 128 octets maximum. Il combine 44 caractéristiques portant sur les limites, la question, la ponctuation, la forme des mots, les mots voisins et la longueur. La graine vient de l’annotation pendant l’entraînement et de la proposition du moteur en dialogue. Le nombre de succès en ligne de l’entraîneur ne constitue donc pas une mesure de bout en bout.

Deux politiques sont ajustées sur D avec des passages concurrents ordinaires et difficiles puis un retrait du passage utile. Le choix pénalise les affirmations sans support et les extraits inexacts. Le mode --a15-bench conserve le filtre lexical A14 et ajoute une voie de vérification par pertinence et classement. Le mode --a15-wide-bench reprend le filtre étendu A14 et combine les deux scores sur la voie supplémentaire. Les deux modes vérifient le passage proposé et l’unicité de l’extrait initial avant redécoupage. Un résultat refusé par le contrôle final ne devient jamais une observation. Le budget de 1 024 octets borne les justificatifs choisis et ne représente ni la RAM totale ni la longueur du dialogue.

## Tests avec et sans correction des limites

La même entrée aveugle de 500 groupes est envoyée au même moteur. Les seize premières colonnes doivent rester identiques en lecture factuelle. Seule la colonne 17 contient la réponse finale. L’option --a15-support-bench utilise le même contrôle d’admission que le mode standard en désactivant le redécoupage.

    for mode in a14 a14-wide a15-support a15 a15-wide; do
      "$bin" "--$mode-bench" "${args[@]}" a9/blind.txt >"$mode.tsv"
    done
    cmp <(cut -f1-16 a14.tsv) <(cut -f1-16 a15.tsv)
    cmp <(cut -f1-16 a15-support.tsv) <(cut -f1-16 a15.tsv)

En plus de LongMemEval-S, mesurer les réponses exactes, le F1 lexical, la proportion exacte parmi les réponses données et les abstentions après retrait de source. Contrôler séparément les pertes par question. Les questions NewsQuadFR restantes partagent des articles déjà examinés. Les cas fquad_v2 du corpus frenchQA ont des annotations vides et vérifient uniquement le refus sur des paires question-passage sans réponse annotée.

## Synthèse et rapprochement

Le rédacteur apprend les contextes gauche et droit des valeurs annotées dans frames15.txt. Une correspondance peut tolérer des variantes lexicales limitées. Il réutilise la planification et le décodeur de phrases appris par A13. En cas d’alignement insuffisant, le classement de rôle par voisinage peut autoriser une citation. Les exemples de rédaction s’inspirent de difficultés observées sur les anciennes séries, qui doivent rester des exercices de développement. La génération est contrainte et peut encore rejeter des paraphrases légitimes.

Exemple à saisir dans chaque session.

    La mission de Mistral consiste à moderniser les quais.
    Nina supervise actuellement Mistral.
    Le but de Levant est de réduire les fuites.
    Éric chapeaute Levant.
    Compare le projet Mistral et le projet Levant ?
    Le responsable de Levant est Paul.
    Compare le projet Mistral et le projet Levant ?

Les faits des deux projets sont rapprochés par rôle avec une citation par affirmation, un seul budget et deux sujets différents. Une contradiction, un rôle sans contrepartie ou une référence réutilisée entraîne un refus. Le rapprochement compare des renseignements enregistrés et ne choisit pas de gagnant. Les sujets doivent encore tenir en un seul mot. Les corrections et les négations complexes restent imparfaitement détectées.

# Préparation A27 et contrôle de la référence

Memorithm, 25 décembre 2026. **Entraînement bloqué.** Base du contrôle
`53b755844e9741a092edc3ae419c42658ef87a3a` (#1357). Seules les commandes
de diagnostic ont été exercées. Les images historiques restent en lecture seule.

## Lecteur à contrôler au point d'utilisation

Compiler avec Rust 1.89.0 et le verrou du dépôt. Obtenir les quatre empreintes
attendues par les reçus de construction et de provenance indépendants. Exécuter
la vérification sur un journal de régression déjà ouvert et dans un répertoire
privé. Refaire le contrôle sur la machine cible, avec son propre binaire ARM64.

```bash
cargo build --locked --release -p sml-tutor --bin sml-tutor-a5
bash scripts/episodic/check_a27.sh "$BIN" "$BIN_SHA" "$IMAGE" "$IMAGE_SHA" \
    "$LESSONS" "$LESSONS_SHA" "$JOURNAL" "$JOURNAL_SHA"
python3 -B scripts/episodic/test_qualify_a27.py
cargo test --locked -p sml-tutor --test csl1_compose_off_on --test anf_native_convergence
```

| Composant | Condition et appel effectif | Vérification |
| --- | --- | --- |
| Référence A26 + Claude | `--a26-read IMAGE PIN EPISODIC PIN JOURNAL` ouvre les deux images par empreinte. EPA, largeur 2, 1 024 octets de preuves, préservation et chronologie. | Comparer les sept colonnes hors horloge à `--supervised-read IMAGE PIN EPISODIC PIN epa JOURNAL` et à l'alias `--a27-read`. Refuser une identité absente ou fausse avant toute sortie. |
| Ancien témoin | Six paramètres après le drapeau, dont mode, largeur et budget. | Égalité avec `--a26-baseline-read`. Le scoreur A24 accepte le préambule explicite, puis contrôle la forme du journal. |
| Lecteur épisodique | `native::first` utilise le juge pour N et la réponse supervisée pour Q/R simples. Un refus est terminal. L'absence de proposition laisse la main à A26. | `episodic_cli`, `scripts/episodic/check.sh`, `check_experiments.sh`. La comparaison supervisé/non supervisé est une ablation distincte. |
| Q-Pages E/P/A | `Profile::route` dans le repli A26. Fenêtre de session implicite pour E sous conditions. Z/H fournissent les annotations, étapes et cibles des voies P et A. Conflit, autorité, preuve, révision, limites et topologie bornent la sélection. | `scripts/a26/check.sh` compare off, E, P, A, EP, EA, PA, EPA et oracle. Tests de réouverture et de retrait de droits avec `sml-ccos-replay`. Garder CCOS au verrou `36b20924793fcf13c6ee2312709634fcd66ef93c`. |
| Experts et décodage | L'image contrôle deux experts. Prédiction conditionnelle pour N dans le repli et qualification des preuves. Les revendications typées, arêtes, horloges et citations reconnues ont leur parcours propre. Pour le texte, lecteur A9/A10 et générateur A11 avec pointeur, sélecteur et mode A22. | `cargo test --locked -p sml-tutor --bin sml-tutor-a5` et relecture des cas typés. Une prédiction directe du juge épisodique peut court-circuiter les experts. |
| Métacognition | Contrôle d'attribution, objection, révision et abstention. L'évaluateur de compétences de Tutor agit dans la boucle pédagogique. | Cas d'attribution contradictoire, absence, retrait et rétention. Les poids résiduels, le mode G25 et le lecteur numérique séparé demandent leur point d'entrée explicite. |
| ANF, Compose et Witness | `Engine::open` choisit Compose. Witness peut réutiliser les circuits certifiés des prérequis, avec ajustement de rang plein, validation tenue à part, examen et rétention. | `csl1_compose_off_on` vérifie la provenance Compose puis Witness-transfer. Après réouverture, les deux politiques du moteur natif examinent 8 192 décisions chacune sans modifier le magasin. Le témoin Witness seul reste disponible. |

Les 95 contributions de [l'inventaire Claude](CLAUDE-A27-ACTIVATION-INVENTORY.md)
sont un inventaire de provenance. Il faut une trace d'appel pour attribuer un effet.
Les expériences indépendantes, les adaptateurs de modèles tiers et les travaux de
compression restent hors du chemin normal, sauf démonstration au point d'appel.

## Expérience de lecture facultative

`--a27-candidate-read` accepte les mêmes cinq paramètres et les mêmes images.
Les règles, limitées aux formes reconnues, vérifient la portée d'un quantificateur
et l'appartenance, l'équipement nommé, la période, l'attribution et les intervalles.
Les préférences explicites exigent une déclaration de l'utilisateur. En présence
d'une date de question, elles exigent une preuve datée admissible. Des réponses
ouvertes à une demande de recommandation nécessitent un autre examen.
Les optimisations communes évitent de tokeniser deux fois et limitent les
recherches de termes. Revenir au binaire épinglé de #1357 pour les désactiver.
Pour désactiver les règles seules, reprendre les cinq paramètres de référence.

Sur les diagnostics locaux réutilisés pour le développement, le candidat
récupère 8 réponses sur 500 sans perte exacte, dont 7 refus. Avec questions
datées des deux côtés, il en récupère 7 sans perte. Les deux petits volets
synthétiques réunis gagnent 20 réponses sans perte sur 144. Les 1 106 lignes
du banc de régression conservent leurs sorties hors horloge. Les préférences
ouvertes restent non résolues. Ce constat est exploratoire et ne qualifie
aucun nouveau poids. Le budget des preuves rendues ne couvre pas toute la
mémoire parcourue par le premier lecteur.

```bash
python3 scripts/episodic/qualify_a27.py date "$HISTORICAL_JSON" "$OLD_IN" "$NEW_IN"
python3 scripts/episodic/qualify_a27.py compare "$GOLD_QA" "$REFERENCE_ROWS" "$TRIAL_ROWS"
```

La commande de datation lie l'empreinte du fichier, l'index, la question et
`question_date`. L'index seul n'est jamais une date. Conserver les deux journaux
et rejouer chaque bras sur des entrées identiques. Une référence affichée,
datée ou non, invalide un refus. Le score de correspondance exacte ne prouve
ni l'attribution, ni la validité d'une explication. Mesurer aussi couverture,
erreurs sous réponse, refus excessifs, citations justes et erreurs par famille.

## Deux parcours distincts à préparer

1. **ANF.** `cargo run --release --locked -p sml-tutor --example sml_tutor_a27_plan`
   produit les identités de quatre leçons chaînées sans magasin ni apprentissage.
   La proposition fixe 12 entrées, 64 lignes initiales et 512 au maximum par
   tentative. Les partitions internes servent à l'examinateur pédagogique.
   Un autre générateur, des familles et des graines indépendantes sont requis
   pour l'examen externe. Préserver les identités historiques du cursus dense.
2. **Langue.** Le point d'entrée natif `sml-sparse-gradient-stream-fit` distingue
   `--stream-50m-msb` pour un départ neuf et
   `--continue-50m-msb-8-tutor-plan-v1` avec parent MSB, empreinte indépendante
   des métriques, reçu de base, données, manifeste, plan TRAIN, empreinte
   indépendante du plan et nouvelle sortie. Aucun parent n'est admis ici.
   Une image SMG A26 ou un modèle IndependentBits ne peut pas tenir lieu de
   parent. La [continuation A10](SML-A26-LANGUAGE-TRAINING-FORMAT.md) réclame
   ses propres statistiques. Il manque la preuve du raccord d'un résultat MSB
   au lecteur final, y compris après redémarrage.

## Verrous avant décision

- Le [catalogue](SML-CORPUS-FACTORY-NATIVE-CATALOG.md) reste soumis à
  `--verify-corpus-catalog-v1`, à la jointure globale et à la revue des droits
  par document. `scripts/corpus/a27_split_audit.py METADATA.tsv SHA256` contrôle
  uniquement une projection séparée dont les colonnes sont définies par
  `FIELDS`. Les identifiants doivent être canoniques. Rôles HISTORY/SEEN
  (EXCLUDED), ANF et MSB avec TRAIN, DEV, TEST (APPROVED). Les périodes
  d'origine doivent être ordonnées et disjointes. Famille, source, auteur,
  identité brute, normalisée et groupe de quasi-doublons sont contrôlés entre
  rôles. La projection ne peut certifier l'exhaustivité, les droits ou les
  empreintes à elle seule. Tester les rejets avec
  `python3 -B scripts/corpus/test_a27_split_audit.py`.
- Exclure les diagnostics déjà consultés. Sceller avant tout réglage un autre
  examen de logique, compréhension FR et EN, maths, métacognition, rétention
  et refus. Séparer responsable, sources, familles et périodes. Fixer la
  notation avant lecture et réserver le TEST à la décision finale.
- Exiger une copie versionnée, l'essai de restauration de chaque voie, des
  plafonds approuvés de temps, mémoire, stockage, événements et checkpoints.
  Obtenir une preuve d'exécution GPU sur le calcul utile de **chaque** voie
  avec contrôle numérique indépendant et refus du repli CPU silencieux.
- Comparer chaque changement isolément contre A26 + Claude sur les mêmes
  entrées et budgets. Inclure lecture, chargement, premier résultat, débit,
  p50, p95 et mémoire de pointe. Aucun lancement ni promotion automatique.

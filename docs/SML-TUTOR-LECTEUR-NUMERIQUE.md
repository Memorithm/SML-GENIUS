# Audit du lecteur numérique et épisodique du 27 décembre 2026

Référence de comparaison [SML-GENIUS f322563](https://github.com/Memorithm/SML-GENIUS/commit/f322563999d187818b2bfa370299e2f0d442352e). Point d’entrée Rust `sml-tutor-a5`, CPU, Rust 1.89.0, mêmes images de leçons et données de part et d’autre. Les journaux et les images de qualification restent privés.

## Décision

Le lecteur épisodique reçoit les corrections par défaut. Le sélecteur entier V1/V2 conserve son comportement de référence pour les entrées valides. Une option explicite `--checked-numbers` donne accès à la variante expérimentale pour les lectures et l’évaluation numériques. Le mode expérimental échoue au contrôle élargi. Ne pas le promouvoir sur la foi des cas synthétiques.

| Contrôle | Référence | Défaut après correction | Avec option | Gains / pertes de la variante évaluée |
| --- | ---: | ---: | ---: | ---: |
| Épisodique, réponse, type et sources | 16/24 | 24/24 | sans objet | +8 / 0 |
| Mémoire durable, scénarios complets | 8/8 | 8/8 | sans objet | 0 / 0 |
| Entiers V2, cas ciblés, valeur ou abstention | 25/62 | 25/62 | 62/62 | +37 / 0 |
| Entiers V2, variations FR/EN, opération, réponse et sources | 13/96 | 13/96 | 96/96 | +83 / 0 |
| Entiers V2, développement GSM8K, valeur exacte | 25/1 422 | 25/1 422 | 20/1 422 | +2 / 7 |

Les lignes ont des critères distincts. Aucune moyenne globale. Les 24 cas ont été rejoués deux fois par version dans des processus distincts. Les huit scénarios durables comprennent chacun cinq lancements avec contrôle des références et de l’intégrité du journal lors de la reprise, de l’ajout et du rejeu. Aucun ajustement des poids.

### Ce qui change dans le lecteur épisodique

- Dans `episodic/inference.rs`, une affirmation courte sur un sujet et une autre action non reliée ne suffisent plus à établir une contradiction. Le contrôle laisse la priorité aux preuves et liens reconnus. Une négation reste distincte d’une hypothèse ouverte.
- Dans `episodic/reason.rs`, une question simple portant sur deux noms coordonnés récupère le groupe complet depuis une seule phrase admissible. La recherche française tient compte de quelques accords verbaux. Les alternatives explicites ne justifient pas de choisir arbitrairement un nom. Cette règle ne résout pas la coordination générale.
- Dans `episodic/quantity.rs`, le calcul de l’heure attend la validation de la plage. La multiplication par un facteur d’échelle et la conversion des années en mois sont vérifiées. Deux entrées extrêmes provoquaient un arrêt sous contrôle de dépassement. Le nouveau lecteur s’abstient sur ces deux entrées. Les groupements de milliers espacés conservent leurs positions UTF-8. Les fragments signés ou fractionnaires reconnus sont exclus des quantités non signées. Les centièmes négatifs conservent leur signe à l’affichage.
- Dans `episodic/calendar.rs` et les calculs de durée, les décalages sont élargis avant conversion et bornés par la plage du calendrier. Un dépassement ne doit pas créer une date plausible par troncature.

### Ce qui change dans le sélecteur entier

Le lecteur de journal retire uniquement le délimiteur de ligne. Une tabulation parasite ou un contenu vide est refusé. L’option expérimentale agit lors de la segmentation des mentions et de la sélection du programme. Elle ne modifie ni l’apprentissage ni le format SMLOPS01/02. En Rust, appeler `Selector::with_checked_numbers()` après décodage. En ligne de commande, ajouter le drapeau en dernier.

```bash
bin=target/debug/sml-tutor-a5
"$bin" --numeric-read-pinned "$OPS" "$OPS_SHA" "$JOURNAL" "$JOURNAL_SHA" --checked-numbers
"$bin" --numeric-read-anf "$OPS" "$OPS_SHA" "$JOURNAL" "$JOURNAL_SHA" --checked-numbers
"$bin" --numeric-eval "$OPS" "$OPS_SHA" "$DEV" "$DEV_SHA" --checked-numbers
```

Le contrôle écarte notamment les morceaux de dates, les fractions, les intervalles et les pourcentages détachés de leur unité. Il admet les entiers de six chiffres au plus, y compris les groupes séparés par des espaces. Des questions simples de somme ou d’écart peuvent imposer les deux occurrences du nom demandé. Les autres questions utilisent le classement appris. La reconnaissance des personnes repose sur la proximité et les majuscules. Les corrections, les doublons, les quantités implicites et les phrases complexes restent difficiles. La variante ne fournit aucune arithmétique rationnelle générale.

Les exécutions entière et ANF ont fourni les mêmes champs hors latence, y compris les références. Les reçus ANF sont contrôlés par requête. Seules les additions et différences absolues sont routées. Sur le contrôle élargi, 767 calculs ANF ont eu lieu par défaut contre 662 avec l’option. Ces comptes ne prouvent aucun gain de vitesse. Le budget de preuve reste de 1 024 octets.

## Portée de la mesure

Les deux séries synthétiques numériques ciblent délibérément les règles modifiées. La seconde comprend 24 sommes, 24 écarts et 48 refus attendus. Pour le contrôle élargi, la source est le [fichier TRAIN de GSM8K, OpenAI](https://github.com/openai/grade-school-math/blob/3101c7d5072418e28b9008a6636bde82a006892c/grade_school_math/data/train.jsonl), SHA-256 `17f347dc51477c50d4efb83959dbb7c56297aba886e5544ee2aaed3024813465`. Aucun accès au TEST. Le découpage interne par familles de questions normalisées fournit 1 517 familles de développement admissibles et 1 422 couples question/passage après séparation. Empreinte du TSV trié `f9aca348fd6c3b41049cf527b72ba140a57c18e5d80c945ffc67aa8e4d146327`. Toutes les questions restent au dénominateur, y compris les refus. Le recouvrement historique est inconnu.

La référence émet 1 310 réponses, la variante 1 263. Le score compte la valeur finale, même si un calcul intermédiaire incorrect tombe sur le bon nombre. L’examen des pertes montre notamment des fractions séparées en deux opérandes et des pourcentages lus comme des entiers. Une égalité numérique accidentelle ne valide pas le raisonnement. La variante perd également des réponses lorsque la restriction sur le nom ou le propriétaire ne suffit pas à résoudre le contexte. Les trois opérations disponibles ne couvrent que la lecture, l’addition et l’écart absolu. Il faut évaluer séparément toute extension vers les ratios, les produits et les calculs à plusieurs étapes.

## Vérification publique et retour arrière

```bash
cargo test --locked -p sml-tutor --lib episodic::
cargo test --locked -p sml-tutor --test episodic_cli --test numeric_anf_cli
cargo test --locked -p sml-tutor --bin sml-tutor-a5 numeric::
cargo build --locked -p sml-tutor --bin sml-tutor-a5
bash scripts/episodic/check_numeric_links.sh target/debug/sml-tutor-a5
```

Ces tests emploient des exemples synthétiques indépendants et vérifient le chemin natif. Omettre le drapeau rétablit la politique numérique de référence. Pour annuler les autres changements, rétablir le code de la révision de référence par une PR de retour arrière et rejouer les mêmes contrôles. Aucune migration d’image ou de journal.

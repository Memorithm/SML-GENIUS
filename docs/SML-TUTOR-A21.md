# SML-TUTOR A21 • Relier deux événements du journal

Mode de recherche explicite dans `crates/sml-tutor/src/bin/sml-tutor-a5.rs`. Les poids A18, le classement des passages et le format du journal restent ceux d’A20. L’activation change la réponse vérifiée. Le lecteur ne réentraîne aucun poids.

| Mode de dialogue | Comportement |
| --- | --- |
| `--a20-chat` | Référence et retour arrière |
| `--a21-link-chat` | Ajoute la liaison de mentions datées, les intervalles et les choix ordonnés |
| `--a21-chat` | Ajoute aussi les chaînes de corrections de dates et certaines rectifications de lieu sur deux phrases |

Remplacer `-chat` par `-bench` pour le rejeu de 500 questions. Les arguments et le budget de 1 024 octets de preuves sont ceux de [la commande de contrôle](../scripts/a21/check.sh). On peut repasser en A20 avec le même journal.

## Exemple

Avec un journal vide, saisir les lignes suivantes dans l’ordre.

~~~text
2026-03-20 I sold my violin on March 16th, 2026.
2026-03-03 I bought my violin on 2026-03-01.
How many days passed between the day I purchased my violin and the day I sold my violin?
2026-03-08 Correction: I purchased my violin on 2026-03-02 instead of 2026-03-01.
How many weeks after I bought my violin did I sell my violin?
@2026-03-05 How many days ago did I purchase my violin?
~~~

La première durée vaut 15 jours. La seconde vaut 2 semaines et cite l’achat initial, sa correction puis la vente. La dernière question revient au 5 mars, avant la rectification. Elle donne 4 jours. Le préfixe `@AAAA-MM-JJ` fournit le jour de référence des requêtes temporelles A21. Sans jour de référence, une durée relative au présent reste inconnue.

En rejeu, la ligne facultative `T<TAB>ordinal de la question<TAB>AAAA-MM-JJ` suit les messages M et précède immédiatement Q. La date est validée, hors du texte indexé, puis effacée à la fin de chaque exemple. A20 l’ignore. Cette convention ne remplace ni un filtrage des entrées en amont ni un contrôle d’accès. Les chemins de réponse historiques qui ne reconnaissent pas une requête A21 ne fournissent aucune garantie de filtrage temporel.

## Preuves et limites

- Le lecteur examine au plus 4 096 débuts de messages conservés. Une mention doit appartenir à l’utilisateur et être datée dans sa phrase. Le début du message fournit la date d’enregistrement. Elle sert à résoudre « hier », « two weeks ago » ou un jour de semaine passé. Un jour et un mois sans année désignent la dernière occurrence calendaire valide recherchée sur l’année du message ou la précédente.
- Les indices `[#n]` désignent des passages. Un intervalle ou un choix exige deux messages distincts. A21 n’impose aucune frontière de session à ces deux messages. Les sessions réellement citées sont comptées séparément après le rejeu.
- La liaison repose sur un lexique bilingue fini et des règles locales. Les coïncidences de vocabulaire, les pronoms, les phrases longues ou coordonnées, les dates approximatives et les lieux composés restent des sources possibles d’erreur. Les mentions au-delà du premier fragment d’un message long ne sont pas examinées.
- Une correction de date doit indiquer l’ancienne valeur et concorder avec une observation antérieure unique. La réponse cite la chaîne complète. Les conflits, le dépassement de budget, une orientation impossible ou deux dates identiques dans un choix entraînent un refus sur cette voie. Les semaines et les mois doivent être entiers.
- Ces contrôles internes ne mesurent pas la qualité globale du dialogue. Comparer les sorties appariées, les abstentions, les preuves et les coûts avant toute promotion. Aucun changement de mode par défaut.

## Vérification locale

Depuis le dépôt, avec les banques et l’auxiliaire CCOS autorisés déjà présents et une destination neuve.

~~~bash
cargo test --locked -p sml-tutor --bin sml-tutor-a5
cargo build --locked --release -p sml-tutor --bin sml-tutor-a5
bash scripts/a21/check.sh target/release/sml-tutor-a5 "$LAB" "$SORTIE"
~~~

Le script compare les trois transcriptions octet par octet. Les exemples et leurs sorties sont synthétiques. Le dépôt ne contient ni poids, ni corpus d’évaluation, ni discussions privées.

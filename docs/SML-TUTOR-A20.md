# SML-TUTOR A20 — Lire le passé d’un journal

Le binaire `crates/sml-tutor/src/bin/sml-tutor-a5.rs` ajoute deux modes au lecteur vérifié d’A19. Ils utilisent les mêmes poids A18, les mêmes banques et le même budget. Le lecteur brut reste inchangé. Le calcul se fait à la demande sur les messages conservés. Une réponse ne devient jamais une observation.

## Reconstituer une situation

Dans `--a20-state-chat`, la première date indique quand le message est entré dans le journal. La date dans la phrase indique depuis quand le fait est valable. Par exemple, entrer les lignes suivantes dans une session neuve.

~~~text
2026-03-02 Depuis le 2026-03-01, mon atelier est à Lille.
2026-03-11 Rectification du 2026-03-01 : mon atelier est à Rouen au lieu de Lille.
Où était mon atelier le 10/03/2026 d’après le journal du 10/03/2026 ?
Où était mon atelier le 10/03/2026 ?
~~~

La première réponse est `Lille [#0]`. La seconde est `Rouen [#0] [#1]`. Sans limite de connaissance, le lecteur dispose de tout le journal. Avec une limite, il ignore les messages postérieurs et refuse de dater une contribution sans horodatage. Le jour demandé est inclus, sauf pour « juste avant le ». Les messages peuvent arriver dans le désordre.

Le sujet entier doit correspondre. La version applicable la plus récente l’emporte. Une rectification doit viser la même date d’effet et citer la valeur active, consignée un jour antérieur. Un retrait explicite bloque cette version, sans réactiver une valeur périmée. Une nouvelle version de date d’effet ultérieure peut prendre le relais. Une contradiction non résolue, une date invalide reconnue dans le protocole ou un budget insuffisant entraînent une abstention. Un fait daté de l’ancien lecteur peut rester accessible si le sujet n’a aucune version dans ce protocole.

## Dater et comparer des évènements

Le mode `--a20-chat` ajoute la première occurrence, la dernière, la date unique et les intervalles en jours, semaines ou mois entiers. Il distingue la date d’un évènement de celle du message. Les expressions relatives prises en charge utilisent la date du message. Le rôle assistant d’un tour horodaté est ignoré. Une durée orientée exige deux évènements dans le bon ordre. Les intervalles entre première et dernière occurrence exigent deux dates distinctes.

~~~text
2024-03-05 I visited York yesterday.
2024-02-29 I visited York two days ago.
How many days elapsed between the first and last time I visited York?
~~~

Le résultat attendu est `6 days [#1] [#0]`. Voir aussi [le scénario bilingue](../scripts/a20/journal.in).

## Limites et retour à A19

La grammaire est délibérément restreinte. Elle couvre des sujets courts, des dates explicites et quelques prédicats à la première personne en français et en anglais. La recherche dépend des mots indexés. Le parcours est borné à 4 096 candidats par recherche. Les paraphrases, les homonymes, les pronoms, les évènements corrigés en prose, les passages fractionnés et les dates approximatives peuvent donner lieu à un refus ou à une erreur. Hors des formes reconnues, le lecteur précédent peut répondre. Le journal est local et en clair. Cette étape ne crée aucun rapprochement entre personnes, aucun entraînement et aucune activation en production.

## Rejouer sur CPU Linux x86-64

Préparer les banques A19 et l’auxiliaire autorisé dans `LAB`. Définir `RUN` comme un nouveau chemin privé. Utiliser Rust 1.89.0 depuis la racine du dépôt.

~~~bash
set -euo pipefail
cargo build --locked --release -p sml-tutor --bin sml-tutor-a5
cargo test --locked -p sml-tutor --bin sml-tutor-a5 temporal
bash scripts/a20/check.sh "$PWD/target/release/sml-tutor-a5" "$LAB" "$RUN"
~~~

Le contrôle compare trois transcriptions intégrales, chacune avec 1 024 octets de justification. Les modes `--a19-bench`, `--a20-state-bench` et `--a20-bench` acceptent aussi les mêmes entrées masquées. Comparer les 16 premières colonnes puis la réponse et ses références en colonne 17. Les exemples de développement servent à vérifier les mécanismes. Mesurer séparément le transfert sur des questions non utilisées pour les écrire. Pour revenir à A19, utiliser `--a19-chat` ou l’ancien binaire avec son journal séparé.

## Formulations prises en charge après le premier essai

Le premier lecteur répétait la valeur périmée sur 20 rectifications en prose. Pour les formulations explicites reconnues, le lecteur transmet les mêmes quatre éléments au calcul historique, à savoir l’opération, la date d’effet, le sujet et la valeur. Une formulation telle que « Je me suis trompé, depuis le 02/03/2025 mon bureau se trouve à Metz, et non à Nancy. » doit aussi justifier l’ancienne valeur. Une intention de correction reconnue mais incomplète qui nomme le sujet bloque la réponse. Cette précaution ne comprend pas toutes les paraphrases possibles. Les variantes sur la première ou la dernière visite réutilisent les dates d’évènements.

Les 80 reformulations qui ont servi à cette adaptation font désormais partie des cas de développement. Les réutiliser pour mesurer la généralisation serait trompeur.

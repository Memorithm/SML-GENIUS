# SML-TUTOR A22 • Corriger un événement et relier deux achats

La commande Rust `crates/sml-tutor/src/bin/sml-tutor-a5.rs` propose trois lectures comparables sur le même journal.

| Dialogue | Rejeu | Portée |
| --- | --- | --- |
| `--a21-chat` | `--a21-bench` | Référence, également disponible pour le retour arrière |
| `--a22-revision-chat` | `--a22-revision-bench` | Ajoute les corrections indirectes et certaines visites exprimées par un nom |
| `--a22-chat` | `--a22-bench` | Ajoute la somme de deux prix portant sur des objets distincts |

Les trois modes sont facultatifs. Les poids A18, les entrées, la limite de 1 024 octets de preuves du scénario et le format du journal sont identiques. Aucun entraînement. Le champ T du rejeu et le préfixe de question `@AAAA-MM-JJ` conservent le sens indiqué dans le [guide A21](SML-TUTOR-A21.md). Ils bornent les nouvelles lectures reconnues et ne fournissent aucune garantie générale de contrôle d’accès.

## Vérification d’une rectification

~~~text
2026-10-08 J’ai signé mon bail le 01/10/2026.
2026-10-10 Je reviens sur la date du bail. C’était le 3 octobre 2026 et non le premier.
Quand ai-je signé mon bail ?
@2026-10-09 Quand ai-je signé mon bail ?
~~~

Sans limite de connaissance, la réponse attendue est `2026-10-03 [#0] [#1]`. Le 9 octobre, seule l’observation initiale était disponible. La réponse attendue devient `2026-10-01 [#0]`.

Le sujet nommé et la correction doivent être dans le même message de l’utilisateur. Le lecteur accepte des formes limitées en français et en anglais. Il reconstruit l’ancienne date à partir d’une date complète, d’un jour opposé dans le même mois, ou d’un décalage explicite en jours ou en semaines. Il exige ensuite un antécédent daté unique et conserve les preuves de la chaîne. Une autre action sur le même objet peut rendre une reprise sans verbe ambiguë. Une rétractation reconnue sans nouvelle date bloque la réponse. Une formulation inconnue peut encore laisser passer une date périmée.

Certaines formulations partagent un objet. Dans « Entre mon envoi de colis et sa réception, combien de jours se sont écoulés ? », le lecteur rattache « sa » au colis. Chaque extrémité de l’intervalle doit ensuite retrouver sa propre observation datée. Les verbes absents ou les événements incompatibles ne sont pas déduits d’un simple ordre de messages.

## Deux prix

Le lecteur recherche un montant explicite pour chacun des deux objets nommés dans la question. Il reconnaît certaines références locales au même objet dans un message. Deux messages distincts sont exigés. Leurs sessions peuvent être identiques. Le rejeu mesure séparément les sessions citées. Un conflit de montant, une devise différente, une preuve absente ou un budget insuffisant entraînent un refus sur cette voie. Les prix sont additionnés en centièmes avec contrôle de dépassement. La grammaire est limitée aux formes personnelles reconnues, avec symbole monétaire. Elle ne modélise ni les remises, ni les prix unitaires, ni les factures détaillées.

Les journaux entièrement dépourvus de dates restent sur le lecteur arithmétique historique en l’absence de date limite explicite. Les deux mécanismes A22 lisent les débuts de messages horodatés. Les longs messages, la portée des pronoms, les noms voisins et les assertions indirectes restent des limites. Une réussite sur les exemples ne suffit pas pour activer le mode par défaut.

## Rejeu local

Depuis la racine du dépôt, sur Linux x86-64, avec les banques et l’auxiliaire CCOS autorisés dans `LAB` et un chemin de sortie neuf.

~~~bash
cargo test --locked -p sml-tutor --bin sml-tutor-a5
cargo build --locked --release -p sml-tutor --bin sml-tutor-a5
bash scripts/a22/check.sh target/release/sml-tutor-a5 "$LAB" "$SORTIE"
~~~

Le [journal bilingue](../scripts/a22/journal.in) est synthétique. Le script compare chaque transcription aux réponses contrôlées du même mode puis enregistre les empreintes des trois sorties.

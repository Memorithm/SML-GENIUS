# SML-TUTOR A19 · Dépenses récapitulées et corrections

La révision [A18](SML-TUTOR-A18.md) reste disponible. A19 est un mode de recherche du binaire `crates/sml-tutor/src/bin/sml-tutor-a5.rs`. Le parcours par défaut est inchangé. Le classifieur de plan et les sept autres poids restent ceux d’A18. L’expérience mesure le traitement des preuves dans le lecteur Rust. Elle ne modifie aucun poids et ne réentraîne pas le classifieur.

## Règles à vérifier

Pour une demande de prix unitaire reconnue, le lecteur examine les phrases des passages retenus par A17. Il distingue le prix total de l’achat du nombre d’objets. Les références du calcul doivent provenir de deux passages différents et respecter le même budget de justification.

- Le mode `a19-recap` vérifie les mentions de l’objet et les listes de deux à huit dépenses explicites. Une liste peut confirmer le montant d’une observation indépendante. Elle ne suffit pas pour établir ce montant. Une confirmation placée avant l’observation attend une concordance. Un écart de montant ou de devise bloque le calcul.
- Le mode `a19-forms` ajoute quelques correspondances de pluriels français et anglais. Le périmètre est limité aux prix unitaires.
- Le mode `a19` traite aussi les rectifications explicites. L’ancienne valeur doit correspondre à une observation antérieure pour le même objet. Avec des messages horodatés, la correction doit être datée d’un jour ultérieur. Une correction retenue porte sa propre référence et remplace la valeur correspondante. Le journal d’origine est conservé.

Les exemples utilisent la première personne, des noms d’objets simples et des prix en euros, dollars ou livres. La syntaxe des rectifications est volontairement limitée. Les formes libres, les références implicites, les achats répétés, les destinataires, les descriptions longues et les mentions hors des passages retrouvés peuvent produire des erreurs ou une abstention. Un prix isolé dans une liste ne doit jamais devenir une quantité. Le coût des citations reste calculé sur les phrases originales.

## Comparer sur CPU Linux x86-64

Construire le lecteur avec Rust 1.89.0 depuis la révision à tester. Utiliser une extraction privée des données A18 avec ses huit fichiers de poids, ses banques et le lecteur auxiliaire autorisé déjà construit. Les scripts ne nécessitent aucun téléchargement. Les journaux sont en clair. Chaque mode utilise un répertoire neuf et la même limite de 1 024 octets.

~~~bash
set -euo pipefail
cargo build --locked --release -p sml-tutor --bin sml-tutor-a5
cargo test --locked -p sml-tutor --bin sml-tutor-a5 receipt19
bash scripts/a19/check.sh "$PWD/target/release/sml-tutor-a5" "$LAB" "$RUN"
~~~

`LAB` désigne le paquet préparé. `RUN` doit être un nouveau dossier sur un espace privé. La commande compare les quatre transcriptions intégrales de [la série synthétique](../scripts/a19/receipts.in). Pour une comparaison à grande échelle, les options `--a18-bench`, `--a19-recap-bench`, `--a19-forms-bench` et `--a19-bench` acceptent les mêmes arguments et les mêmes entrées masquées. Comparer les 16 premières colonnes, puis noter séparément la réponse et les références de la colonne 17. Les mesures sur les exemples de développement ne constituent pas une validation externe.

Pour revenir à A18, utiliser le binaire précédent avec les poids d’origine, `--a18-chat` et son journal séparé. Aucune activation automatique en production.

# SML-TUTOR · Liaison des quantités et synthèse de programmes R3

Memorithm, 27 décembre 2026. Première tranche de recherche sur [la V5](https://github.com/Memorithm/SML-GENIUS/commit/b3ff73e736c7e2fdbe4d8f70ebc1f6b761793cd9). Le chemin habituel reste inchangé. Le modèle peut recevoir une intention d'achat via `Conversation::ask_purchase_document`. Une prémisse épisodique tronquée ou une mémoire longue dont le contenu exact n'est plus disponible provoque un refus. Le chemin document du même module accepte aussi un passage explicite avec ses retours à la ligne. Aucun service externe ne participe à la résolution.

## Domaine annoncé

Le [lecteur interne](../crates/sml-tutor/src/episodic/operations/extended/ir/scoped.rs) traite une table d'achats française ou anglaise. La première ligne contient des noms de colonnes séparés par des barres verticales. Chaque autre ligne est une transaction avec une référence distincte, un acheteur, un produit et une année sur quatre chiffres. Les noms de produits désignent des catégories exactes, sans racinisation. Un prix unitaire ou un montant comporte un entier non signé de 512 bits au plus et un code EUR, USD, GBP, CAD ou CHF. Pas de conversion implicite. Plusieurs devises hors du périmètre peuvent coexister. Une somme monétaire sélectionnée doit être homogène.

| Intention | Exemple | Données nécessaires |
| --- | --- | --- |
| Dépense | Combien Léa a-t-elle dépensé pour les livres en 2026 ? | Quantité et prix unitaire, ou montant explicite |
| Dépense | How much did Ada spend on books in 2026? | Même règle |
| Quantité | Combien de livres pour Léa en 2026 ? | Quantité |
| Quantité | How many books did Ada buy in 2026? | Quantité |

Les leçons de rôle contiennent un nom de rôle et un intitulé séparés par une tabulation. Le modèle apprend des votes entiers par mot présent dans les intitulés annotés. Un mot inconnu ne vote pas. Une colonne sans vote, deux meilleurs rôles ex æquo, une colonne en double ou une collision avec le contrat de lecture indépendant invalident la liaison. Seule l'attribution des colonnes est apprise ici. La grammaire des intentions et le planificateur sont déterministes.

## Du texte à la conclusion

1. **Observation.** Les cellules sont repérées par leurs intervalles d'octets UTF-8 dans le document exact. Les références restent des identifiants. Chaque ligne porte une décision de sélection par propriétaire, période et catégorie. Les nombres égaux ne sont jamais fusionnés par valeur.
2. **Contrôle de la liaison.** [Witness](../crates/sml-tutor/src/episodic/operations/extended/ir/scoped/witness.rs) relit les colonnes d'origine avec un lexique fermé distinct des votes. Il reconstruit les questions permises à partir des données et vérifie aussi la localisation des cellules. Si un montant et ses facteurs sont tous présents, les deux expressions doivent concorder par transaction avant tout calcul natif.
3. **Programme.** Le graphe typé est construit à partir des lignes sélectionnées, hors du catalogue fixe de PlanBank. Chaque ligne fournit un montant observé, un produit quantité × prix unitaire ou une quantité. Les sous-totaux sont réduits par paires. Le vérificateur de graphe contrôle l'ordre des dépendances, le type, l'identité de la ligne des deux facteurs, la couverture exacte des opérandes et l'unicité de la racine. Il interdit les doublons, les sources étrangères, les cycles et les nœuds inutilisés.
4. **Exécution.** Le [circuit réutilisable de sml-core](../crates/sml-core/src/anf_integer/natural.rs) emploie les portes XOR et AND du moteur ANF natif CPU. Une addition de largeur effective w consomme 5w portes. La multiplication exécute une rangée de 6w portes pour chaque bit du facteur le plus court. Pour chaque passe, une porte AND par bit sélectionne le multiplicande, une chaîne d'addition produit la somme et sa retenue, le signal bas devient un bit du résultat et les autres alimentent la passe suivante. La sortie d'un produit peut atteindre 1 024 bits. L'accumulation conserve les retenues supplémentaires. Le dernier circuit est réutilisable à opération et largeur identiques pendant la même requête.
5. **Conclusion.** Un calcul décimal indépendant vérifie chaque étape puis le résultat global. Il ne remplace jamais la sortie native. Un montant lu directement reste identifié comme une lecture. Les quatre indicateurs du verdict permettent de distinguer liaison, validité du programme, exécution native complète et conclusion. L'épuisement du budget conserve les étapes déjà exécutées et ne fournit aucune réponse.

Le plafond d'entrée est celui de l'IR existant, 2 048 octets pour la question et 16 384 pour le passage. Le budget des portes est fourni par l'appelant, par requête. Le code consigne largeur, nombre de passes, portes effectivement exécutées et largeur de sortie pour chaque opération. Le coût de conversion décimale, du contrôle et des entrées-sorties est distinct du budget de portes.

## Test de destination et rejeu

Depuis la racine du dépôt, avec Rust 1.89.0 et un interpréteur Bash sous Linux.

```bash
set -euo pipefail
cargo test --locked -p sml-core --lib anf_integer::natural
cargo test --locked -p sml-tutor --test numeric_scope
cargo build --locked -p sml-tutor --bin sml-tutor-a5
bin="${CARGO_TARGET_DIR:-target}/debug/sml-tutor-a5"
dossier="$(mktemp -d)"
roles=scripts/episodic/scoped/columns.tsv
docs=scripts/episodic/scoped/example.jsonl
sml_scope_pin() { sha256sum -- "$1" | cut -d' ' -f1; }
args=("$roles" "$(sml_scope_pin "$roles")" "$docs" "$(sml_scope_pin "$docs")" 4000000)
git rev-parse HEAD > "$dossier/revision"
sha256sum "$bin" > "$dossier/binaire"
"$bin" --numeric-scope-read "${args[@]}" > "$dossier/preuves.jsonl"
"$bin" --numeric-scope-profile "${args[@]}" > "$dossier/bis.jsonl" 2> "$dossier/temps.jsonl"
cmp "$dossier/preuves.jsonl" "$dossier/bis.jsonl"
"$bin" --numeric-scope-replay "${args[@]}" "$dossier/preuves.jsonl" "$(sml_scope_pin "$dossier/preuves.jsonl")"
"$bin" --numeric-scope-read "${args[@]:0:4}" 0 > "$dossier/sans-portes.jsonl"
grep -v $'^price\t' "$roles" > "$dossier/roles-reduits.tsv"
"$bin" --numeric-scope-read "$dossier/roles-reduits.tsv" "$(sml_scope_pin "$dossier/roles-reduits.tsv")" "${args[@]:2}" > "$dossier/sans-prix.jsonl"
```

Le premier exemple donne 54 EUR pour les deux achats de livres de Léa en 2026, malgré les autres produits, les montants identiques et les autres propriétaires. Un budget nul doit y produire un refus. Retirer les leçons du prix prive le modèle du rôle indispensable. Le second exemple refuse de mélanger USD et EUR. Les durées en nanosecondes sont sur stderr pour le profilage et exclues du rejeu déterministe. Une identité de trace ne prouve pas le sens d'un texte arbitraire. Conserver séparément les documents, les leçons, leurs empreintes, celles de l'exécutable et la révision pour un rejeu hors du processus.

## Frontières et suite

Cette tranche ne revendique aucune mesure sur GPU, aucune qualification de texte libre, aucun changement de score GSM8K et aucune intégration validée avec CCOS-Enterprise. Elle ne couvre pas les avoirs signés, les fractions monétaires, les conversions entre monnaies, les anaphores, les relations d'inclusion ou le raisonnement mathématique général. Un prochain essai devra qualifier des liaisons et des stratégies proposées par apprentissage sur des documents de familles distinctes. Les tables construites servent à contrôler le contrat. Pour revenir au comportement initial, ne pas demander cette intention et conserver les anciens points d'entrée et images. Aucune promotion automatique.

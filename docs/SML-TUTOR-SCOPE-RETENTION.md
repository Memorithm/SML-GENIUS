# SML-TUTOR · Conservation des liaisons apprises

Memorithm, 27 décembre 2026. Extension du [lecteur R3](SML-TUTOR-NUMERIC-SCOPE-R3.md) de la [PR 1406](https://github.com/Memorithm/SML-GENIUS/pull/1406). Le modèle de rôles peut progresser en français et en anglais, tout en oubliant des intitulés rares. Un contrôle limité aux documents rejoués ne voit pas nécessairement ces pertes.

## Deux vérifications complémentaires

La méthode [Model::review](../crates/sml-tutor/src/episodic/operations/extended/ir/scoped/retention.rs) évalue deux modèles déjà entraînés. La commande `--numeric-scope-guard` charge les deux fichiers de leçons et un lot annoté, tous trois identifiés par SHA-256. Seuls la question, le passage et le budget par lecture parviennent à `Model::read`. Les valeurs attendues servent au contrôle. Aucun fichier de leçons n'est écrit ou installé.

1. **Contrat des colonnes.** Les deux modèles classent séparément les 35 intitulés normalisés du [vérificateur](../crates/sml-tutor/src/episodic/operations/extended/ir/scoped/witness.rs). Pour chaque intitulé reconnu avec le bon rôle auparavant, le candidat doit donner le même rôle sans ambiguïté. Un rôle différent de celui du contrat bloque le candidat même pour un intitulé auparavant inconnu. Une abstention commune reste permise. Il faut au moins un nouvel intitulé reconnu.
2. **Documents.** Chaque paire reçoit la même entrée et le même budget de portes. Le contrôle compare la valeur, l'unité, les lignes retenues et les verdicts. Pour les réponses conservées, les décisions sérialisées entières sont comparées en excluant l'empreinte des leçons et les votes bruts, que l'apprentissage peut modifier. Les durées sont déjà exclues du rejeu R3. Un changement de cellule, d'opération ou de reçu d'exécution interdit la validation même à valeur finale égale.

Le rapport exige une réponse conservée, un gain sur document et au moins un refus du type attendu. Une réponse chiffrée erronée du candidat, un refus injustifié sur un acquis, une modification de preuve ou un incident d'exécution bloque le contrôle. Une panne de calcul ou un budget épuisé ne peut servir de refus sémantique. Les questions positives sans succès des deux côtés restent dans `unresolved`. Elles ne rapportent aucun point.

### Portée de la couverture

Dans cette version, la classification ne dépend que des mots de l'intitulé normalisé et de la table des votes. Une décision positive doit passer la vérification indépendante de chaque intitulé du document. Si tous les rôles déjà reconnus sont conservés, un changement limité à cette table ne peut retirer un de ces rôles, même sur une combinaison absente des exemples. Cette propriété suppose le même code de normalisation, de vérification et de calcul, les mêmes ressources et des entrées identiques. Elle ne s'étend ni aux expressions hors contrat, ni à une nouvelle grammaire, ni au lecteur général. La fiabilité des annotations demeure à établir par la source du lot.

## Vérification exécutable

Les [trois situations](../scripts/episodic/scoped/review.jsonl) utilisent un achat de livres déjà compris, une dépense à acquérir et un mélange de devises à refuser. Les références des lignes commencent à zéro, sans l'en-tête. Les annotations `target.answer` contiennent la chaîne décimale, l'unité et les indices triés des lignes. Une contre-épreuve comporte `target.refusal` avec le motif attendu. Les entrées répétées, champs supplémentaires et annotations invalides provoquent une erreur.

Depuis la racine du dépôt sous Linux, avec Rust 1.89.0 et Bash.

```bash
set -euo pipefail
cargo test --locked -p sml-tutor --test numeric_scope_review --test numeric_scope
cargo test --locked -p sml-tutor --lib every_supported_heading
cargo build --locked -p sml-tutor --bin sml-tutor-a5
bin="${CARGO_TARGET_DIR:-target}/debug/sml-tutor-a5"
rep=scripts/episodic/scoped
temp="$(mktemp -d)"
sml_scope_digest() { sha256sum -- "$1" | cut -d' ' -f1; }
sml_scope_review() {
    "$bin" --numeric-scope-guard "$rep/initial.tsv" "$(sml_scope_digest "$rep/initial.tsv")" \
      "$1" "$(sml_scope_digest "$1")" "$rep/review.jsonl" "$(sml_scope_digest "$rep/review.jsonl")" 150
}
sml_scope_review "$rep/columns.tsv" > "$temp/accord.json"
{ cat "$rep/columns.tsv"; printf 'count\tclient\n'; } > "$temp/conflit.tsv"
if sml_scope_review "$temp/conflit.tsv" > "$temp/rejet.json"; then exit 1; fi
grep -F '"lost":["client"]' "$temp/rejet.json"
grep -F '"passes":false' "$temp/rejet.json"
grep -F '"passes":true' "$temp/accord.json"
```

Le modèle initial couvre 15 intitulés. Le candidat à 22 leçons conserve les 15 et en acquiert 20. L'ajout d'une étiquette qui classe aussi « client » comme quantité crée une égalité des votes. Les deux candidats réussissent les mêmes exemples, mais le second perd l'intitulé « client ». Le code de sortie est alors non nul. Les [tests du lecteur](../crates/sml-tutor/tests/numeric_scope_review.rs) reproduisent cette perte sur un quatrième document.

Un résultat favorable concerne ce contrôle expérimental uniquement. Le modèle actif, les poids, le routage et les archives restent inchangés. Pour revenir au fonctionnement antérieur, conserver le fichier de leçons d'origine et utiliser les commandes de lecture R3 sans lancer d'évaluation de candidat.

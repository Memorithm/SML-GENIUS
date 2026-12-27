# Lecteur numérique de SML-TUTOR, mémoire de compétences V3

Memorithm, 27 décembre 2026. Base de comparaison [a437684](https://github.com/Memorithm/SML-GENIUS/commit/a437684baaeaf671732eaf638e0848d363f8b1b0). Le lecteur Rust de `crates/sml-tutor` expose `episodic::operations::extended::plans::PlanBank::fit_skills`, `predict` et `retention` par le binaire `sml-tutor-a5`. Aucun changement du mode par défaut. Les banques entraînées restent hors du dépôt.

La [V4 du lecteur](SML-TUTOR-CONTRAINTES-NUMERIQUES-V4.md) ajoute quatre voies facultatives et un outil pour départager les formules compatibles avec une même leçon.

## Ce qui est conservé

Le lecteur construit une image distincte sur chaque parent. V3 sur V1 protège les acquis de V1. V3 sur V2 permet de poursuivre la recherche sur le classement de formules. Le passage de V1 à V2 est refusé. L'adoption de V3 sur V2 comme remplaçant global de V1 est également refusée.

| Comparaison | Développement sur 1 422 | Gains | Pertes | Réserve sur 1 408 | Gains | Pertes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| V1 vers V2 | 169 → 215 | 65 | 19 | 133 → 182 | 73 | 24 |
| V1 vers V3 sur V1 | 169 → 191 | 22 | 0 | 133 → 137 | 4 | 0 |
| V2 vers V3 sur V2 | 215 → 237 | 22 | 0 | 182 → 186 | 4 | 0 |
| V1 vers V3 sur V2 | 169 → 237 | 83 | 15 | 133 → 186 | 77 | 24 |

Chaque parcours direct conserve aussi l'opération et les références des réponses justes de son parent. Ces mesures concernent les exemples rejoués. Sur les 1 422 questions, V3 sur V2 donne 237 réponses exactes, 908 fausses et 277 refus. Sur les 1 408 questions de réserve, elle donne 186 réponses exactes, 934 fausses et 288 refus. Un refus compte comme échec sur ces deux jeux.

[Découpage par famille](SML-TUTOR-PROGRAMMES-NUMERIQUES.md) du [TRAIN de GSM8K, OpenAI](https://github.com/openai/grade-school-math/tree/3101c7d5072418e28b9008a6636bde82a006892c). Les banques parentes utilisent les mêmes 4 094 problèmes. Pour chacune, l'ajustement des compétences reprend ces problèmes et ajoute [29 leçons synthétiques](../crates/sml-tutor/tests/data/numeric-skills.tsv). Aucun corrigé d'évaluation n'entre dans la prédiction. Le développement a servi à la conception. La réserve a servi de contrôle de régression répété. Une première version à 238 sur le développement a perdu un acquis de V2 sur la réserve. Le contrôle de la borne supérieure du total a aussi échoué. Désormais, la règle de partage fondée sur l'ordre des mots ne s'applique que si le parent s'abstient. Une nouvelle évaluation indépendante sera nécessaire pour estimer la généralisation. Aucun résultat sur le test officiel.

## Les cinq axes

1. **Relations entre quantités.** Le graphe associe des personnes à des quantités, des décalages et des facteurs. Il permet de remonter d'une quantité connue aux autres et d'exploiter un total. D'autres règles traitent les mouvements de stock, prix par lot, pourcentages, unités, durées et périmètres. Ces règles utilisent des patrons lexicaux limités.
2. **Mémoire par compétence.** Le format SMLPLAN03 conserve l'empreinte du parent, des compteurs par tâche et des empreintes des couples question et passage. Deux succès au minimum et au moins deux tiers de réussite sur les propositions d'apprentissage activent une compétence. Ce seuil empirique ne garantit aucune précision sur d'autres exemples. Les compteurs activés sont figés pour les lots ultérieurs. Les empreintes servent à rejeter les doublons et les chevauchements exacts dans les contrôles V3. Les paraphrases peuvent échapper à ce filtre. Les règles sont écrites en Rust, l'apprentissage porte sur leur admission.
3. **Vérification inverse.** Le résultat doit satisfaire une relation de contrôle en arithmétique rationnelle exacte. Pour une quantité partagée, le lecteur retrouve l'autre quantité par soustraction puis vérifie la relation entre les deux. Une équation satisfaite peut encore correspondre à une mauvaise interprétation du texte.
4. **Contraintes.** Le nouveau calcul exige notamment une sortie entière entre 0 et 999 999, des références bornées et des devises compatibles. Une proposition rejetée laisse la décision du parent en place. Une réponse identique conserve l'opération et les références antérieures.
5. **Non-régression.** Le contrôle apparié rejoue deux banques avec le même sélecteur. Une perte, un changement d'opération ou de citation sur un acquis, ou l'absence de tout acquis initial entraîne un échec. Les refus attendus font partie des acquis. Le programme ne remplace jamais une banque automatiquement.

Les [références Memorithm et les contrôles SciRust](SML-TUTOR-RELATIONS-NUMERIQUES.md) décrivent les principes repris de V888-BOOLEEN, NeuralOperator, COGNO-1, TDI et itd-simulator. Ces dépôts ne sont pas chargés par le lecteur.

## Reproduire au point d'entrée

Depuis la racine du dépôt, ces tests autonomes créent le sélecteur et les banques de contrôle, exécutent le binaire avec et sans la compétence, puis testent une régression volontaire.

```bash
cargo test --locked -p sml-tutor --lib -- plans::skills::tests
cargo test --locked -p sml-tutor --test numeric_relations --test numeric_skills
```

Pour un rejeu complet, fournir TRAIN avec les 4 094 lignes terminées par un saut de ligne, OPS avec le sélecteur SMLOPS02, JOURNAL avec les textes sans corrigés et EXAM avec les mêmes questions, passages et cibles séparés par des tabulations. Vérifier leurs empreintes contre le manifeste des données avant le rejeu. Les deux branches ci-dessous utilisent les mêmes budgets, entrées et contrôles CPU.

```bash
set -euo pipefail
cargo build --locked -p sml-tutor --bin sml-tutor-a5
bin="${CARGO_TARGET_DIR:-target}/debug/sml-tutor-a5"
work=$(mktemp -d)
digest() { sha256sum "$1" | cut -d' ' -f1; }
cat "$TRAIN" crates/sml-tutor/tests/data/numeric-skills.tsv > "$work/skills.tsv"
"$bin" --numeric-plan-fit "$TRAIN" "$(digest "$TRAIN")" "$work/V1"
"$bin" --numeric-relation-fit "$TRAIN" "$(digest "$TRAIN")" "$work/V2"
for v in V1 V2
do
  base="$work/$v"
  new="$work/V3-$v"
  "$bin" --numeric-skill-fit "$work/skills.tsv" "$(digest "$work/skills.tsv")" "$base" "$(digest "$base")" "$new"
  for image in "$base" "$new"
  do
    "$bin" --numeric-plan-read "$OPS" "$(digest "$OPS")" "$JOURNAL" "$(digest "$JOURNAL")" "$image" "$(digest "$image")" > "$image.out"
  done
  "$bin" --numeric-plan-guard "$OPS" "$(digest "$OPS")" "$EXAM" "$(digest "$EXAM")" "$base" "$(digest "$base")" "$new" "$(digest "$new")"
done
```

Le retour au comportement précédent consiste à sélectionner l'image parente intacte. La lecture ordinaire reste accessible sans aucune banque.

## Contrôles et coût

Avec V3 sur V2, les huit séries ciblées conservent 1 437/1 437, y compris les refus attendus. Les 62 admissions, 96 cas bilingues, 95 histoires, 512 variations, 240 débits, 144 effectifs, 192 notes et 96 opérations ne sont pas ajoutés au score de développement. V3 sur V1 reproduit sur ces séries les sorties de V1, y compris 0/144 pour les effectifs. Sur cette série seule, le garde refuse de certifier la conservation de V1 faute d'une réponse juste de référence.

Sur CPU partagé, Rust 1.89.0 en profil de développement, deux lectures du même journal de 1 422 problèmes dans les deux ordres, chargement et entrées-sorties compris. Les temps sont indicatifs, plusieurs tests tournaient en parallèle.

| Banque | Octets | Lecture 1 en ms | Lecture 2 en ms |
| --- | ---: | ---: | ---: |
| V1 | 383 006 | 838 | 1 369 |
| V3 sur V1 | 660 032 | 2 701 | 1 510 |
| V2 | 543 167 | 1 701 | 2 056 |
| V3 sur V2 | 820 193 | 3 490 | 2 369 |

L'audit du développement avec V3 sur V2 classe les 1 185 échecs en trois groupes. Dans 521 cas, au moins une formule du catalogue filtré atteint la cible numérique. Dans 396 cas, aucune ne l'atteint. Dans 268 cas, l'entrée sort du domaine de la recherche de formules. Une égalité numérique peut être fortuite. L'audit ne justifie pas le choix d'une formule à partir du corrigé en lecture.

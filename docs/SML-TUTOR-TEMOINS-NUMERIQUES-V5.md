# SML-TUTOR · Lecteur numérique V5

Memorithm, 27 décembre 2026. La [V4 de référence](https://github.com/Memorithm/SML-GENIUS/commit/fe35003f675d0da241ca103e1fa83ea4035ddd7f) et son mode facultatif `wording` restent utilisables. La V5 ajoute une politique de calcul au [lecteur de programmes](../crates/sml-tutor/src/episodic/operations/extended/plans.rs). Aucun poids, catalogue, sélecteur, service ou comportement par défaut ne change.

## Construire et annuler une expérience

Dans `sml_tutor::episodic::operations::extended::plans`, `PlanBank::with_witnesses` consomme une V4 vérifiée et produit une autre image. Le chargement de SMLPLAN05 reconstitue la V4, vérifie son empreinte et vérifie aussi le lien de la V4 avec la V3. Les paramètres du mode et les empreintes des parents ne suffisent pas à identifier le code. Enregistrer aussi le commit et l’empreinte de l’exécutable.

Le point d’entrée commun est `PlanBank::predict`. Une proposition doit produire un entier de 0 à 999 999 par calcul rationnel borné. Les mêmes critères de saisie que pour les [contraintes V4](SML-TUTOR-CONTRAINTES-NUMERIQUES-V4.md) s’appliquent. Un résultat V4 explicite a priorité. Si plusieurs familles V5 proposent un résultat ou si la valeur ne change pas, le lecteur renvoie la réponse antérieure et sa justification d’origine. Un cas particulier concerne l’opérateur historique `mean_speed`. Il additionne des distances. La V5 peut intervenir uniquement si elle rattache chaque vitesse explicite à sa durée et calcule une vitesse pondérée. Les trajets déjà exprimés en distances et durées restent inchangés.

| Mode | Question traitée | Contrôle déterminant |
| --- | --- | --- |
| [average](../crates/sml-tutor/src/episodic/operations/extended/constraints/witness/average.rs) | Moyenne de groupes, moyenne restante, observation manquante | Distinguer effectif et observation, vérifier l’effectif annoncé |
| [portion](../crates/sml-tutor/src/episodic/operations/extended/constraints/witness/portion.rs) | Part en pourcentage, changement de population, [fractions du reste](../crates/sml-tutor/src/episodic/operations/extended/constraints/witness/remainder.rs) | Vérifier le groupe cible et la base de chaque fraction avant de les additionner |
| [motion](../crates/sml-tutor/src/episodic/operations/extended/constraints/witness/motion.rs) | Étapes, vitesse requise, poursuites, pauses partielles et consommation | Ramener les vitesses à la même base de temps et diviser la distance totale par la durée totale |
| [schedule](../crates/sml-tutor/src/episodic/operations/extended/constraints/witness/schedule.rs) | Calendrier actif, production, [tarifs](../crates/sml-tutor/src/episodic/operations/extended/constraints/witness/tariff.rs) | Distinguer durée active, durée écoulée, frais uniques, périodicité et dépassement hebdomadaire |
| [change](../crates/sml-tutor/src/episodic/operations/extended/constraints/witness/change.rs) | Évolutions successives, somme de termes et état initial | Distinguer le nombre d’observations du nombre de changements, borner la puissance à 32 |
| all | Les cinq familles sur la même V4 | Conserver le parent si plusieurs familles répondent |

Le [binaire de recherche](../crates/sml-tutor/src/bin/sml-tutor-a5/numeric.rs) prend des fichiers épinglés par SHA-256. Dans une copie du dépôt, partir des fichiers privés `selector.smo`, `wording-V2.smp`, `dev.journal` et `dev.tsv` de la V4. Le journal contient uniquement le passage et la question. Le corrigé appartient à la comparaison appariée.

```bash
set -euo pipefail
cargo build --locked -p sml-tutor --bin sml-tutor-a5
bin="${CARGO_TARGET_DIR:-target}/debug/sml-tutor-a5"
empreinte_lecteur() { sha256sum -- "$1" | cut -d' ' -f1; }
dossier="$(mktemp -d)"
parent=wording-V2.smp
nouvelle="$dossier/all-V2.smp"
"$bin" --numeric-witness-bank "$parent" "$(empreinte_lecteur "$parent")" all "$nouvelle"
for image in "$parent" "$nouvelle"
do
    "$bin" --numeric-plan-read selector.smo "$(empreinte_lecteur selector.smo)" \
        dev.journal "$(empreinte_lecteur dev.journal)" "$image" "$(empreinte_lecteur "$image")" \
        > "$dossier/$(basename "$image").tsv" 2> "$dossier/$(basename "$image").log"
done
"$bin" --numeric-plan-guard selector.smo "$(empreinte_lecteur selector.smo)" \
    dev.tsv "$(empreinte_lecteur dev.tsv)" "$parent" "$(empreinte_lecteur "$parent")" \
    "$nouvelle" "$(empreinte_lecteur "$nouvelle")"
```

Le fichier de destination doit être neuf. Pour isoler une famille, reprendre la même V4 et changer le mode et le nom de destination. Pour revenir en arrière, redonner le fichier V4 au lecteur. Le garde refuse toute perte, modification de formule, changement d’opération ou changement de référence sur les acquis. Il exige au moins un acquis initial. Le champ `program_changes` est omis quand il est vide.

## Vérifier un calcul et ses limites

Chaque nouveau programme journalisé par `--numeric-plan-read` contient un [témoin JSON](../crates/sml-tutor/src/episodic/operations/extended/constraints/witness.rs). Dans `sources`, chaque identifiant pointe vers un quadruplet formé du champ (`p` pour passage, `q` pour question), des bornes d’octets UTF-8 début inclus et fin exclue, et de la valeur rationnelle normalisée. Les indices commencent à zéro. Un pourcentage est déjà divisé par cent. La suite `rpn` s’évalue sur une pile. Les symboles `+`, `-`, `*`, `/` et `^` dépilent d’abord le membre droit, puis le membre gauche. Les opérations `abs` et `floor` sont unaires. Les autres entrées représentent une source ou une constante de structure ou d’unité. L’interpréteur est borné à 96 entrées et doit terminer avec une unique valeur.

Le témoin permet de refaire le calcul et de retrouver les nombres dans le texte. Il ne garantit ni que les mots ont été bien interprétés, ni que les unités ont été attribuées au bon objet. Plusieurs formulations sémantiquement équivalentes restent hors du domaine reconnu. La réserve est un contrôle de conservation déjà utilisé lors de versions antérieures. Le développement et les questions construites ne mesurent pas la généralisation sur un corpus inédit.

## Contrôles publics

```bash
cargo test --locked -p sml-tutor --lib constraints::witness
cargo test --locked -p sml-tutor --test numeric_skills
```

Le [générateur de contre-épreuves](../scripts/episodic/typed_witness_oracle.rs) utilise le [solveur de contraintes SciRust](https://github.com/Memorithm/scirust/blob/dca85566757b298f5dc6ddfa1dcc39e516ae70c6/scirust-neuro-symbolic/src/constraint/csp.rs) sans dépendance d’exécution supplémentaire pour le lecteur. Il cherche une réponse dans les entiers de 0 à 2 000 puis exclut cette réponse et vérifie qu’il n’en existe aucune autre dans cet intervalle. Les 160 questions sont construites par paires français-anglais avec permutation d’ordres ou changement de population. Pour reproduire cette vérification depuis un clone SciRust local, indiquer son chemin dans la variable `SCIRUST`.

```bash
set -euo pipefail
dossier="$(mktemp -d)"
git -C "$SCIRUST" show dca85566757b298f5dc6ddfa1dcc39e516ae70c6:scirust-neuro-symbolic/src/constraint/csp.rs > "$dossier/csp.rs"
cp scripts/episodic/typed_witness_oracle.rs "$dossier/"
rustc --edition 2021 -D warnings -O "$dossier/typed_witness_oracle.rs" -o "$dossier/generateur"
"$dossier/generateur" > "$dossier/independant.tsv"
```

# SML-TUTOR · Lecteur numérique V4

Memorithm, 27 décembre 2026. Base de comparaison [921c84f](https://github.com/Memorithm/SML-GENIUS/commit/921c84fe7e1239a0c83d5b7396ff63f36abe9029). La nouvelle voie est facultative. Le sélecteur, les poids, les leçons, les images V1 à V3 et le comportement par défaut restent inchangés.

## Résultat apparié

| Parcours | Développement sur 1 422 | Gains / pertes | Réserve sur 1 408 | Gains / pertes |
| --- | ---: | ---: | ---: | ---: |
| V3 sur V1 → V4 sur V1 | 191 → 235 | 44 / 0 | 137 → 144 | 7 / 0 |
| V3 sur V2 → V4 sur V2 | 237 → 281 | 44 / 0 | 186 → 192 | 6 / 0 |

Les deux parcours gardent la valeur, l'opération et les références de chaque réponse correcte de leur parent direct. Le parcours V2 conserve les 1 437 contrôles ciblés. Le parcours V1 en réussit toujours 1 089. Le garde refuse de certifier la série des 144 effectifs sur V1, puisque le parent y a zéro acquis. Les 1 296 exercices sur les relations entre propriétaires restent exacts sur les deux parcours.

**La substitution entre parcours reste bloquée.** Comparée directement à V1, la V4 sur V2 perd 15 acquis en développement et 24 en réserve. L'augmentation du total ne suffit donc pas à justifier un remplacement global.

Les jeux suivent [le découpage par famille](SML-TUTOR-PROGRAMMES-NUMERIQUES.md) du [TRAIN de GSM8K, OpenAI, 2021](https://github.com/openai/grade-school-math/tree/3101c7d5072418e28b9008a6636bde82a006892c). Les deux banques V3 proviennent des mêmes 4 094 problèmes et des [29 leçons complémentaires](../crates/sml-tutor/tests/data/numeric-skills.tsv). Le développement sert à la conception. La réserve a servi plusieurs fois à la vérification des pertes. Un premier essai cumulant des montants sans prix unitaire lié à une quantité a perdu un acquis V2 en réserve. Cette catégorie a été retirée sur les deux parcours, avec ses gains. Le test officiel de GSM8K n'intervient dans aucune de ces mesures.

Le contrôle complémentaire de 304 variantes numériques passe de 71 à 304 réussites sur les deux parcours. Un deuxième ensemble de 160 formulations passe de 40 sur V1 et 22 sur V2 à 160 pour les deux. Une version intermédiaire en réussissait 120. Le traitement du « il y a » temporel et des pluriels anglais en « -ves » a été ajusté ensuite. Ces deux ensembles sont des tests de mise au point, hors dénominateur de 1 422.

## Quatre mécanismes isolables

L'entrée Rust est [PlanBank](../crates/sml-tutor/src/episodic/operations/extended/plans.rs) dans `sml_tutor::episodic::operations::extended::plans`. `with_constraints` crée une image SMLPLAN04 contenant l'empreinte de la V3 et le mode utilisé. Le chargement reconstruit l'image parente et vérifie son empreinte. Une nouvelle leçon doit être ajoutée à la V3 avant de dériver une autre V4.

| Mode | Calcul et contrôle | Gains sur 1 422, V1 / V2 | Gains sur 1 408, V1 / V2 |
| --- | --- | ---: | ---: |
| [time](../crates/sml-tutor/src/episodic/operations/extended/constraints/time.rs) | Associer les dates aux observations d'âge, résoudre le système rationnel et substituer la solution dans chaque équation | 23 / 23 | 7 / 6 |
| [ledger](../crates/sml-tutor/src/episodic/operations/extended/constraints/ledger.rs) | Rapprocher quantités et prix par nom, distinguer prix unitaire et total, vérifier le solde ou retrouver un prix manquant | 12 / 12 | 0 / 0 |
| [rates](../crates/sml-tutor/src/episodic/operations/extended/constraints/rates.rs) | Relier objectif, avancement et rythme, dissocier durées fixes et mois calendaires | 6 / 6 | 0 / 0 |
| [measure](../crates/sml-tutor/src/episodic/operations/extended/constraints/measure.rs) | Lier les nombres et unités à leurs positions UTF-8, attribuer les rôles et contrôler le calcul par le graphe typé R1 | 3 / 3 | 0 / 0 |
| all | Activer les quatre voies avec retour au parent si plusieurs voies proposent une réponse | 44 / 44 | 7 / 6 |

Les gains sont mesurés séparément sur le même parent. Aucun de ces passages isolés n'entraîne de perte sur les deux jeux. La politique conserve également le parent si la valeur est inchangée ou l'opération antérieure protégée. Elle impose au plus 1 024 octets de passage, 12 phrases, 2 à 12 valeurs positives, une réponse entière de 0 à 999 999 et des calculs rationnels bornés. Le calcul des mesures utilise le profil CPU `TypedReference` du [graphe numérique R1](SML-TUTOR-NUMERIC-IR-R1.md). La cohérence arithmétique seule ne garantit pas la bonne interprétation du texte.

## Apprentissage par questions discriminantes

La commande `--numeric-lesson-probes` appelle [PlanBank::lesson_probes](../crates/sml-tutor/src/episodic/operations/extended/probes.rs). Elle exige les octets exacts de l'apprentissage initial de la banque, ignore les lignes déjà corrigées et ne modifie aucun poids ni aucune image. Pour deux à quatre opérandes et deux à vingt-quatre formules compatibles, elle essaie de changer un entier écrit en chiffres de 1 ou 2 unités. Le texte modifié est relu. Les unités, positions de phrases et autres opérandes doivent rester cohérents. Toutes les formules doivent encore produire un entier positif borné. La proposition retenue sépare le plus de paires de formules.

Par exemple, 2 + 2 et 2 × 2 donnent 4. En remplaçant le premier 2 par 3, on obtient 5 et 6. Le tuteur peut demander quelle relation décrit réellement l'énoncé. Les hypothèses restent à vérifier, car le changement peut rendre l'histoire incohérente. Une formule validée pour le problème d'origine peut rejoindre la quatrième colonne de `--numeric-relation-fit`, avec une nouvelle évaluation appariée.

Sur les 4 094 leçons, 368 propositions séparent 1 248 formules sur V1 et 381 propositions séparent 1 387 formules sur V2. Une vérification indépendante en fractions exactes retrouve la cible d'origine et toutes les sorties proposées. Chaque parcours produit le même fichier depuis V3 et V4. Les deux jeux d'évaluation sont refusés à cette entrée.

L'audit du développement V4 sur V2 compte 281 réponses exactes, 866 réponses erronées et 275 refus. Parmi les 1 141 échecs, 490 admettent au moins une formule du catalogue donnant la cible, 384 n'en ont aucune et 267 sortent du domaine du catalogue. Ce diagnostic utilise le corrigé après la prédiction. Il ne prouve pas qu'une formule compatible soit sémantiquement correcte.

## Vérification indépendante avec SciRust

Le [générateur Rust](../scripts/episodic/typed_ages_oracle.rs) utilise le [solveur de contraintes de Memorithm/scirust](https://github.com/Memorithm/scirust/blob/dca85566757b298f5dc6ddfa1dcc39e516ae70c6/scirust-neuro-symbolic/src/constraint/csp.rs) dans un exécutable distinct. Il cherche deux âges entiers de 0 à 100 qui vérifient un écart présent et une somme future. Une seconde recherche exclut la première réponse pour vérifier son unicité. Une somme modifiée d'une unité doit rendre le système impossible.

Lors du contrôle après gel du lecteur, les deux V4 retrouvent 192 résultats sur 192, dont 96 en français, contre zéro pour chacune des V3. Le garde rejette par construction une certification de conservation sur un jeu sans acquis. Le gain est mesurable séparément. Ces résultats portent sur 24 systèmes déclinés en huit questions chacun. Le solveur indépendant produit les corrigés sans servir à l'inférence.

Pour régénérer le contrôle, fournir dans `SCIRUST` le dépôt SciRust avec la révision indiquée. Comparer les lignes avec celles du dossier de rejeu.

```bash
set -euo pipefail
tmp="$(mktemp -d)"
rev=dca85566757b298f5dc6ddfa1dcc39e516ae70c6
git -C "$SCIRUST" show "$rev:scirust-neuro-symbolic/src/constraint/csp.rs" > "$tmp/csp.rs"
test "$(git hash-object "$tmp/csp.rs")" = efc547111876da96e2626ea0c60a73786776e39d
cp scripts/episodic/typed_ages_oracle.rs "$tmp/"
rustc --edition 2021 -D warnings -O "$tmp/typed_ages_oracle.rs" -o "$tmp/ages"
"$tmp/ages" | cmp - "$DATA/scirust.tsv"
```

## Coût mesuré

Rust 1.89.0, profil de développement du dépôt, Linux CPU, un processus de lecture à la fois sur un cœur logique. Médiane de six lectures complètes du journal de développement. Chaque mode occupe une fois chaque position dans l’ordre de passage. Temps CPU en millisecondes du processus, chargement des images compris. Les valeurs dépendent de la charge de la machine partagée.

| Lecture | Parcours V1, ms CPU | Parcours V2, ms CPU |
| --- | ---: | ---: |
| Parent V3 | 1028,8 | 1222,2 |
| Âges | 1171,7 | 1639,2 |
| Achats | 976,4 | 1686,0 |
| Rythmes | 966,9 | 1447,2 |
| Mesures | 980,4 | 1431,1 |
| V4 avec les quatre voies | 1021,7 | 1609,8 |

Le mode `all` ajoute 104 octets à chaque image. La préparation des leçons est chronométrée séparément. Les six passages contrôlent aussi les réponses, opérations et références. Les différences de durée ne constituent pas une garantie d'accélération.

## Reproduire et revenir au parent

Exécuter les tests publics depuis la racine de SML-GENIUS. Les problèmes synthétiques vérifient les deux parents, les quatre modes isolés, leur union, les refus, le retour arrière, les empreintes et une régression volontaire.

```bash
cargo test --locked -p sml-tutor --lib -- plans::constraints::tests
cargo test --locked -p sml-tutor --test numeric_skills
cargo build --locked -p sml-tutor --bin sml-tutor-a5
```

Pour le rejeu privé, définir `DATA` sur le dossier des images et journaux vérifiés. Avec `V3-V1.smp` ou `V3-V2.smp`, conserver le même sélecteur, le même journal sans corrigé et le même budget.

```bash
set -euo pipefail
: "${DATA:?Dossier du rejeu privé}"
(cd "$DATA" && sha256sum --check SHA256SUMS)
BIN="${CARGO_TARGET_DIR:-target}/debug/sml-tutor-a5"
OUT="$(mktemp -d)"
digest() { sha256sum "$1" | cut -d' ' -f1; }
OPS="$DATA/selector.smo"
for BASE in V1 V2; do
  PARENT="$DATA/V3-$BASE.smp"
  "$BIN" --numeric-lesson-probes "$DATA/train.tsv" "$(digest "$DATA/train.tsv")" \
    "$PARENT" "$(digest "$PARENT")" > "$OUT/lessons-$BASE.jsonl"
  for MODE in time ledger rates measure all; do
    NEXT="$OUT/$MODE-$BASE.smp"
    "$BIN" --numeric-constraint-bank "$PARENT" "$(digest "$PARENT")" "$MODE" "$NEXT"
    for PANEL in dev reserve; do
      JOURNAL="$DATA/$PANEL.journal"
      EXAM="$DATA/$PANEL.tsv"
      for BANK in "$PARENT" "$NEXT"; do
        "$BIN" --numeric-plan-read "$OPS" "$(digest "$OPS")" "$JOURNAL" "$(digest "$JOURNAL")" \
          "$BANK" "$(digest "$BANK")" > "$OUT/$PANEL-$MODE-$(basename "$BANK").tsv"
      done
      "$BIN" --numeric-plan-guard "$OPS" "$(digest "$OPS")" "$EXAM" "$(digest "$EXAM")" \
        "$PARENT" "$(digest "$PARENT")" "$NEXT" "$(digest "$NEXT")"
    done
  done
done
```

Les fichiers de sortie sont créés exclusivement. Pour revenir au comportement initial, fournir directement l'image V3 et son empreinte à `--numeric-plan-read`. Aucun basculement automatique.

## Analyse partagée pendant une prédiction

La [première implémentation de la V4](https://github.com/Memorithm/SML-GENIUS/commit/7f56d2fcc868f9023b4097b95e7e6c2496ecd17d) relisait parfois les mêmes phrases, mots et valeurs quatre fois. Le sélecteur, la banque de programmes, les compétences et les contraintes partagent maintenant une [lecture temporaire](../crates/sml-tutor/src/episodic/operations/extended/reading.rs). Elle expire au retour de `PlanBank::predict` ou de `Selector::predict_extended`. Les interprétations française et anglaise de la virgule ont des emplacements séparés. Une analyse interrompue ne fournit aucune valeur partielle. Les nombres gardent leurs positions dans la phrase, puis le graphe typé reçoit sa propre copie avec les positions dans le passage.

Même sélection des programmes, mêmes contrôles et mêmes interfaces. Sur 6 219 entrées réparties en 14 séries et les 14 images de la comparaison, les 87 066 couples de lectures coïncident après retrait du seul chronométrage. La sortie de diagnostic est identique, y compris les 52 527 traces de programme. Les 14 images reconstruites et les deux fichiers de propositions d’apprentissage sont identiques octet par octet. Ce contrôle porte sur les entrées rejouées.

| Image | Avant, ms CPU | Après, ms CPU | Réduction |
| --- | ---: | ---: | ---: |
| V3 sur V1 | 806,1 | 511,3 | 36,6 % |
| V4 sur V1 | 851,6 | 569,7 | 33,1 % |
| V3 sur V2 | 1 291,3 | 915,2 | 29,1 % |
| V4 sur V2 | 1 366,3 | 1 023,9 | 25,1 % |

Médianes de huit lectures de développement par configuration, après les compilations et tests. Chaque passage sur un cœur logique alterne quatre configurations selon un ordre équilibré. Le point de comparaison est le même lecteur sans partage, compilé avec Rust 1.89.0 et le même profil. Le coût inclut le chargement. Les gains sont calculés par rapport à chaque ligne avant modification. Avec le partage, la V4 sur V2 utilise encore 11,9 % de temps CPU en plus que la V3 sur V2. Ces temps ne préjugent pas des performances sur une autre machine.

Pour isoler l’effet, employer les binaires de la version initiale 7f56d2f et de cette optimisation, avec les mêmes images. Le dossier privé de rejeu contient les scripts de comparaison des deux exécutables. Depuis le dépôt, le contrôle public `cargo test --locked -p sml-tutor --lib reading::tests` couvre les deux ordres de langue, les positions UTF-8 et l’isolation des échecs. Pour annuler le partage seul, revenir au binaire de la version initiale 7f56d2f en gardant les fichiers de données et de banque.

## Reformulations facultatives

Le mode `wording` utilise le même parent V3 que `all`. La comparaison finale inclut les modifications du [graphe numérique R2](https://github.com/Memorithm/SML-GENIUS/commit/cc44a7e57f4866a721da335aedc82489319f149b). Les nouvelles formulations restent sur le chemin CPU. Aucun résultat ANF supplémentaire n’est revendiqué.

Les règles de [liaison des rôles](../crates/sml-tutor/src/episodic/operations/extended/constraints/wording.rs) s'appliquent une fois les quatre voies initiales épuisées. En cas de conflit, la prédiction du parent est conservée. Le texte source reste intact. Le lecteur peut relier un article à son prix quel que soit l'ordre des articles dans la commande, identifier revenus et dépenses dans un groupe nominal ou reconnaître un conditionnement exprimé par un infinitif. Les capacités passent par les positions UTF-8 et le graphe typé. Un écart d'âge entre deux personnes n'a de signe que si le texte indique explicitement laquelle est l'aînée ou la plus jeune. Le cardinal dans « des deux » désigne la taille du groupe.

| Série | V4 sur V1, all → wording | V4 sur V2, all → wording |
| --- | ---: | ---: |
| Développement | 235 → 235 | 281 → 281 |
| Réserve | 144 → 144 | 192 → 192 |
| 96 situations déclinées en quatre formulations, mise au point | 194 → 384 | 192 → 384 |
| 8 formulations supplémentaires et 12 variantes numériques par formulation, après gel | 0 → 96 | 0 → 96 |

Sur V2, le mode initial répondait correctement à 96 des 96 questions anglaises directes, à 72 des 96 questions françaises directes et à 24 des 192 reformulations. Aucun problème ne réussissait les quatre lectures. L'option réussit les quatre lectures des 96 problèmes. Cette série a servi à la conception. La série supplémentaire porte sur des questions d'âge, des paniers de trois produits, des revenus hebdomadaires et le conditionnement de masses. Le garde ne certifie pas la conservation sur les 96 questions sans acquis initial. Ces résultats ne s'additionnent pas au développement.

L'image ajoute quatre octets par rapport à `all`. Pendant les compilations, deux lectures de développement par configuration, en ordre inversé, ont donné 1 420 ms CPU en moyenne pour `all` et 1 457 ms pour `wording` sur V2. Une différence aussi petite ne permet pas de conclure sur l'efficacité de cette option. Les profils et conditions diffèrent des mesures isolées de l'analyse partagée.

```bash
cargo test --locked -p sml-tutor --lib wording::tests
cargo test --locked -p sml-tutor --test numeric_skills
```

Dans la boucle de rejeu précédente, ajouter `wording` à la liste des modes après `all` et comparer les deux nouvelles images sur le même journal. Recharger l'image `all` pour désactiver les reformulations. L'image V3 désactive la politique entière.

## Essai de réapprentissage écarté

Sur les 381 propositions V2, les calculs intermédiaires du TRAIN ont permis de rattacher 61 formules à des suites complètes d'opérations entières. Chaque étape consomme deux valeurs liées sans ambiguïté. Les deux expressions sont comparées par produit croisé de polynômes, puis la variante numérique est vérifiée. Le test porte sur l'égalité arithmétique. Le sens linguistique doit encore être validé.

Le réapprentissage de la banque V2 avec ces 61 formules, suivi des mêmes compétences et de la politique `all`, donne 7 gains et 5 pertes sur le développement, puis 13 gains et 7 pertes en réserve. L'opérateur change également sur deux acquis de développement et un de réserve. Le garde refuse cette banque. Le lecteur livré conserve les leçons, poids et images parents d'origine.

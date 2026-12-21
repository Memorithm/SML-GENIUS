# Relations dirigées et sélection contextuelle des experts

Memorithm, 21 décembre 2026. Base acceptée
[SML-Genius #1297](https://github.com/Memorithm/SML-GENIUS/commit/36d4f9db1a7841459dc551b99537a04fe6e094d3).
La [banque POSIT de référence](SML-TUTOR-G25-CAMPAIGN.md) est celle de
[l'exécution sur Thor](https://github.com/Memorithm/RemoteOps/actions/runs/50909187289/job/157149318398).
Les cinq paliers, les deux ancrages linguistiques et la référence restent
en lecture seule. La banque demeure expérimentale.

## Hypothèses et décision avant examen

Dans la tête NLI de SML-Genius, tester si le classement appris par SML-Tutor
sélectionne des votes plus utiles que la priorité lexicale. Tester aussi
si une représentation dirigée des arguments des deux phrases permet de
distinguer une paraphrase, une inversion, une négation et un simple ajout
d'information. Le modèle conversationnel et D27 restent hors de l'essai.

Le comparateur principal est le mode complet de #1297. La variante principale
est la combinaison des deux apports. La variante prudente, fixée avant
l'examen, exige une relation explicite reconnue et au moins un expert sélectionné.
Dans les autres cas, elle garde la sortie du comparateur. Les mesures
séparent les succès nouveaux et les acquis perdus. Une seule perte à
l'égard de la référence ou de l'union des succès antérieurs suffit pour
refuser une adoption. Ce protocole ne modifie aucun poids actif, même en
cas de résultat favorable. La maîtrise exigerait un examen indépendant.

## Ce que SML-Tutor apprend

[Coach et politique](../crates/sml-core/src/tutor/posit_nli/relations.rs).
`Inference::relation_tutor(&bank)` exige deux ancrages et 25 000 membres.
`teach` reçoit uniquement les 82 896 exemples MultiNLI en anglais puis
leurs traductions en français de XNLI. Les deux langues sont alignées,
donc les 165 792 lignes ne sont pas indépendantes. Les deux mécanismes
sont entraînés sans les résultats des précédents examens individuels.

- Pour chaque langue, la prémisse tokenisée détermine un groupe parmi
  quatre, sans considérer l'hypothèse ou la réponse. Pour estimer un vote
  sur une ligne, on retire le groupe entier des histogrammes de la mission
  et de la langue. Les huit champs produisent des probabilités moyennes
  lissées. On mesure la réduction de l'erreur quadratique sur les trois
  classes relativement à la langue seule. Il s'agit d'une approximation
  du vote, distincte du calcul des poids G25. Les missions et leur
  vocabulaire restent figés depuis #1297, où leur sélection a vu tout
  TRAIN. Le retrait des groupes concerne le calcul des fréquences.
- Les moyennes par mission sont ramenées vers zéro avec un poids de 64.
  Pour chaque famille de relations, une moyenne locale est ensuite ramenée
  vers celle de la mission avec un poids de 32. Les familles prioritaires
  sont l'écart de polarité, le changement de quantificateur ou d'opérateur,
  puis le recouvrement élevé et les cas restants. La priorité MOR vaut
  700 000 + (ancienne priorité − 800 000) / 4 + 6 000 × utilité estimée,
  bornée entre 100 000 et 1 000 000. Le choix reste limité à quatre
  missions présentes, selon la langue décidée dans le modèle.
- Le lecteur statistique utilise des alignements de mots, des substitutions
  orientées, des adjacences, des nouveautés, des indices d'ordre, des
  nombres, des rôles et des opérateurs. Il apprend trois scores par
  coordonnée sur quatre passages en arithmétique entière par moindres
  carrés normalisés, puis conserve la moyenne des quatre états. Le hachage
  des indices lexicaux sur 262 144 cases implique des collisions possibles.
  Les 24 groupes de champs non lexicaux disposent de cases séparées.
- Le [lecteur grammatical](../crates/sml-core/src/posit/nli/progressive/relations/syntax.rs)
  reconnaît une partie des phrases transitives avec déterminants définis,
  un complément prépositionnel facultatif, la voix passive et la négation.
  La direction inversée ou le remplacement par un modifieur rend
  l'implication indéterminée. Une inversion seule ne prouve pas une
  contradiction. Les cas jugés ambigus sont laissés au lecteur statistique
  ou au comparateur selon la variante. Cette grammaire partielle et sa
  normalisation morphologique sont heuristiques. Elles ne couvrent pas
  toutes les ambiguïtés de temps, de portée, de coréférence ou de réciprocité.

## Raccord et variantes

[Chemin natif](../crates/sml-core/src/posit/nli/progressive/relations.rs).
`Inference::predict_relations` entre dans la boucle SBG. La première
décision MOR fixe la langue. Pour cette langue, la même liste de missions
possibles est classée deux fois. Chaque voie évalue réellement les deux
sélections de même taille et le lecteur de relations. Le gain de qualité
s'isole en choisissant les voix utilisées avant Delta-KV. Les trois scores
additionnels occupent les octets 21 à 26. Une décision grammaticale
explicite vaut 2 048 pour sa classe, au-dessus du maximum des votes
précédents. La classe est lue dans l'état final.

| Variante | Routage retenu | Sortie des relations |
|---|---|---|
| full | #1297 seul | Aucune |
| shadow | #1297, second routage calculé | Aucune |
| selection | Appris | Aucune |
| relations | #1297 | Grammaticale ou statistique |
| joint | Appris | Grammaticale ou statistique |
| conservative | Appris si relation explicite et route non vide, sinon #1297 | Grammaticale si activée |
| blind-joint | Appris sur l'hypothèse seule | Contrôle sans prémisse |
| swap-joint | Appris après décalage d'une demi-partition des prémisses | Contrôle de dépendance |

Le retour à `predict_progressive(..., 25000, Arm::Full)` désactive les deux
ajouts. Le retour à `predict(..., None)` sur la référence supprime la banque.
Aucun service et aucune nouvelle dépendance. Pour limiter les comparaisons
de coût injustes, comparer les modes appariés à `shadow`, puis rapporter
séparément le surcoût par rapport à `full`. Les contrôles sans prémisse
et avec permutation changent les entrées et sortent de la comparaison appariée.

## Nouveau test et mémoire des acquis

La nouvelle partition emploie le même [export SNLI de Bowman et al.](https://huggingface.co/datasets/stanfordnlp/snli/resolve/cdb5c3d5eed6ead6e5a341c8e56e669bb666725b/plain_text/train-00000-of-00001.parquet)
([publication de 2015](https://aclanthology.org/D15-1075/)) que le défi
antérieur. SML réserve cet export train à la mesure. Voir les [autres
sources et leurs auteurs](SML-TUTOR-POSIT-NLI.md), la [sélection déterministe](../scripts/posit/prepare_relations.py)
et [les empreintes de cette partition](../scripts/posit/paired.sha256).

Exclure les 293 296 prémisses normalisées présentes dans TRAIN et dans
toutes les évaluations de #1297. Classer les lignes de SNLI par le SHA-256
de `SML-REL-2/{indice}`. Ignorer les lignes sans annotation. Retenir deux
hypothèses normalisées distinctes par prémisse affichée identique, sans
filtrage sur la classe. Arrêter à 50 000 groupes, soit 100 000 nouvelles
paires anglaises. Les deux hypothèses peuvent avoir la même classe. Les
résultats indiquent la réussite sur les deux réponses ensemble et sur les
groupes qui changent de classe. Ne pas traiter les 100 000 lignes comme
indépendantes. L'exclusion par chaîne ne garantit pas l'absence de paraphrases.

Rejouer les 100 000 paires historiques, les 100 000 paires de #1297,
XNLI anglais et français, SNLI officiel, HANS et les diagnostics industriels
séparément. Ces bancs déjà examinés mesurent la rétention. Les 160 anciennes
traces doivent retrouver leur empreinte agrégée antérieure. La comparaison
sur les mêmes entrées protège l'union des réponses justes de dix variantes
antérieures, référence, pilote, quatre paliers intermédiaires, lexique,
rôles, garde et banque complète. Cette union est plus exigeante que la seule
conservation du comparateur, qui en perd lui-même une partie.

L'[examinateur](../crates/sml-tutor/src/bin/g25_campaign/examination.rs)
enregistre les empreintes des 289 traces avant d'ouvrir la première réponse
d'évaluation. Il exige l'identité des deux routes et des rangs entre
les cinq variantes à travail comparable ainsi que la parité complète
de l'observation avec #1297, avant regroupement binaire des sorties HANS.
Les images de poids et les réponses individuelles restent privées.

## Reproduire sur CPU

Préparer les six fichiers du [protocole précédent](SML-TUTOR-G25-CAMPAIGN.md)
dans `SOURCES` et définir `ORIGIN` comme le répertoire privé de #2644 qui
contient les deux ancrages et `packs/`. Depuis la racine du dépôt, sur un
hôte autorisé avec PyArrow disponible, utiliser un répertoire neuf.

```bash
set -euo pipefail
umask 077
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --locked -p sml-tutor --bin sml-g25-campaign
bin=$PWD/target/debug/sml-g25-campaign
protocol=$PWD/scripts/posit
work=$(mktemp -d)
cd "$work"
cp "$ORIGIN/base.bin" "$ORIGIN/trial.bin" .
for part in xnli transfer fresh relations; do
  python3 "$protocol/prepare_$part.py" "$SOURCES"
done
"$bin" fit-relations "$ORIGIN/packs"
bash "$protocol/relations.sh" "$bin" "$ORIGIN/packs" "$(cat relations.pin)" > raw.log
```

Le contrôle sur Thor passe uniquement par RemoteOps. Il vérifie et copie
les sept fichiers candidats sans modifier les originaux, recalcule la
politique sur place et vérifie la trace agrégée, hors latences et pics RSS.

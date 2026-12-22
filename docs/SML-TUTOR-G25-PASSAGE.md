# Distinguer recherche du passage et interprétation

Memorithm, protocole figé le 22 décembre 2026 avant l'essai. SML-Genius,
base [627a6a4](https://github.com/Memorithm/SML-GENIUS/commit/627a6a4fe54f48ebee9ff6558f570ef910f8ef38).
Seule l'interface d'évaluation de SML-Tutor change. Aucun réglage, aucun
apprentissage et aucune modification du lecteur D27, des 25 000 candidats
POSIT, de la référence ou des réponses de conversation. Le mécanisme de
[#1300](https://github.com/Memorithm/SML-GENIUS/pull/1300) reste inactif.
Il ne sert ni à la sélection ni à la vérification.

## Hypothèse et séparation

Le [banc Rust](../crates/sml-tutor/src/bin/g25_campaign/passage.rs) appelle
uniquement `Inference::predict_progressive(p,h,bank,25000,Arm::Full)`
de [#1297](https://github.com/Memorithm/SML-GENIUS/pull/1297). Le même
point d'entrée assure les trois lectures. Le verdict du texte complet R
reste la seule référence. Le routage dépend naturellement du texte transmis.
Aucun autre classifieur, aucune projection de seuil, aucune étiquette ni aucun
identifiant de famille ne sont transmis au modèle.

- R lit la prémisse complète et l'hypothèse.
- A lit la phrase qui maximise le rapport intersection / union des ensembles
  de mots avec l'hypothèse. Découpage aux caractères non alphanumériques,
  casse ignorée, première phrase en cas d'égalité, même à zéro.
  Ce sélecteur lexical sert de sonde de diagnostic.
- G lit la phrase annotée et la même hypothèse. Pour un cas indéterminé,
  elle est pertinente mais insuffisante. Donner une entrée vide révélerait
  la classe. Les trois phrases sont toutes évaluées séparément avant
  d'ouvrir la clé. Le score G utilise une seule de ces trois réponses.
  La réponse de A doit être identique à la lecture isolée du même passage.
  G est un contrôle expérimental, jamais un mode d'exploitation.

## Nouvelles familles et annotations

Les [textes](../scripts/posit/diagnosis-cases.tsv) et les
[réponses de l'auteur](../scripts/posit/diagnosis-author.tsv) ont été produits
par un agent sans accès aux prédictions. Un autre agent a
[annoté](../scripts/posit/diagnosis-blind.tsv) les textes seuls à l'aveugle
et contrôlé l'effet attendu des retraits. Cette double lecture automatisée
ne vaut pas une validation humaine. Aucun jugement n'est résolu par le modèle
testé. Les 96 positions concordent, ainsi que 94 verdicts. Exclusion préalable
de deux désaccords et de trois cas signalés comme ambigus, sans remplacement.
Un contrôle supplémentaire avant inférence exclut en030, dont la phrase témoin
est déjà présente dans les sources antérieures. L'analyse vérifie aussi
l'absence de doublons sur chacune des 270 phrases isolées retenues.
Il reste 47 textes français et 43 anglais, distincts et non traduits, dont
31 implications (0), 32 indéterminations (1) et 27 contradictions (2).
Les [annotations retenues](../scripts/posit/diagnosis.meta) donnent l'identifiant,
la langue, la famille, la classe, le numéro de la phrase pertinente puis
le numéro de la phrase témoin, à partir de 1. La liste n'est jamais lue par
l'exécutable d'inférence.

Les quatre familles comportent des reformulations, des inversions de rôles,
des négations de portée variable et des causes industrielles établies, exclues
ou simplement plausibles. Une inversion seule ne nie pas la relation inverse.
Les données sont originales et contrôlées. L'échantillon est petit, notamment
pour la causalité contradictoire en anglais. Aucun résultat ne démontre à lui
seul une compréhension générale. Le filtre de [préparation](../scripts/posit/prepare_diagnosis.py)
vérifie les champs normalisés entiers des deux colonnes, sur le texte complet
et les trois suppressions possibles, contre les données antérieures de
[la précédente étude](SML-TUTOR-G25-EVIDENCE.md) et ses six nouveaux panneaux.
Il ne garantit pas l'absence de paraphrase ou la nouveauté de chaque fragment.

## Lecture des erreurs

La [notation](../scripts/posit/review_diagnosis.py) s'effectue après scellement
des 26 fichiers de prédictions. Un succès perdu et une erreur corrigée se
comptent ligne à ligne, par transition R→A, A→G, R→G, classe attendue,
langue et famille. Les trois catégories ci-dessous partitionnent les erreurs de A.

1. Preuve absente et conclusion injustifiée. La classe attendue est indéterminée,
   A affirme ou contredit. Une abstention correcte ne compte pas comme un échec.
2. Preuve présente non retrouvée. La classe attendue est ferme, A choisit
   une autre phrase et se trompe. On isole les erreurs effectivement réparées
   par G. Les autres peuvent cumuler deux difficultés. Les bonnes réponses par
   hasard sur le mauvais passage sont aussi comptées séparément.
3. Passage retrouvé et mal interprété. A sélectionne la bonne phrase mais
   donne une classe erronée, y compris une abstention injustifiée.

La couverture des décisions fermes est leur nombre divisé par N. La précision
est la fraction correcte parmi ces décisions. La couverture de recherche est
la part des 58 preuves existantes effectivement retrouvées. La précision des
justifications exige aussi le bon passage. Une réponse chanceuse ne la relève pas.

## Retrait contrôlé et rétention

Pour chaque texte, retirer chacune des trois phrases à tour de rôle et refaire
R et A sans marqueur de retrait. Sur les cas conclusifs, retirer la preuve doit
rendre le verdict indéterminé. Retirer le témoin non pertinent doit conserver
le verdict correct. Le critère strict exige les trois réponses correctes sur
le même cas. Le dénominateur des bascules est le nombre de bonnes réponses
initiales sur ces cas. Sur les indéterminés, retirer la phrase pertinente mais
insuffisante ou le témoin doit préserver l'indétermination. Les variantes d'un
même texte ne constituent pas des observations indépendantes.

Sur les 563 380 contrôles, exiger l'égalité de chaque réponse R avec la
première colonne des [25 fichiers scellés](../scripts/posit/previous-passage.sha256)
de [l'essai antérieur](https://github.com/Memorithm/RemoteOps/actions/runs/50959406960).
Les autres colonnes ne sont pas utilisées. HANS reste binaire, les diagnostics
industriels historiques restent séparés des cas nouvellement écrits et tous
restent hors réglage. Ces contrôles ne disposent pas tous d'un passage annoté,
donc seule la comparaison R→A y figure. Une phrase unique ne teste pas le tri
entre plusieurs passages. Toute perte interdit une promotion. Le retour à
la référence consiste à ne pas appeler le banc de diagnostic.

## Reproduction et coûts

Un seul lot CPU sur Thor via RemoteOps. Les données sont préparées selon
le protocole précédent. Les ancrages, les cinq packs et les 25 relevés privés
restent sur Thor. Dans un répertoire neuf contenant ces fichiers vérifiés et
les entrées historiques, exécuter les commandes suivantes.

```bash
set -euo pipefail
umask 077
python3 -I "$protocol/test_diagnosis.py"
python3 -I -X utf8 "$protocol/prepare_diagnosis.py" "$sources" "$reader"
cp "$protocol/diagnosis.input" .
"$engine" diagnose-passage packs | tee inference.log
python3 -I -X utf8 "$protocol/review_diagnosis.py" | tee review.log
```

Le fichier public des 90 prédictions encode, dans l'ordre de `diagnosis.input`,
15 chiffres par ligne. D'abord R, A et l'indice de la phrase retenue, puis les
réponses aux trois phrases isolées. Enfin, pour chacun des trois retraits dans
l'ordre initial, R, A et l'indice d'origine de la phrase retenue. Les tableaux
historiques privés utilisent deux octets par verdict apparié R, A.

Ordre des cinq appels initiaux en rotation. Les temps CPU de A incluent le
classement sur des phrases déjà segmentées. Les latences des phrases isolées
portent sur toutes les phrases candidates, pas seulement celles retenues par G.
Les indices de p50 et p95 sont n/2 et 95n/100 en division entière, base zéro.
Le pic mémoire est commun au processus. Ces mesures n'incluent ni le contrôle
après scellement ni un essai GPU. Les coûts d'une future comparaison matérielle
doivent inclure les transferts et les opérations hôtes sur les mêmes tâches.

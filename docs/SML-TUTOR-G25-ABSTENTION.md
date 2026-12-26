# Abstention face à une conclusion insuffisamment étayée

Memorithm, 22 décembre 2026. Protocole fixé avant la mesure, à partir de
[SML-Genius #1298](https://github.com/Memorithm/SML-GENIUS/commit/9e16f9c002f67f0773866d2fd1a028496eb06fb5).
Une seule modification scientifique dans la tête d'inférence entre deux textes.
La banque de [#1297](https://github.com/Memorithm/SML-GENIUS/pull/1297),
les deux ancrages, le classement original des experts, les poids du lecteur
de relations et le lecteur D27 restent inchangés.

## Décision proposée

Comparer sur les mêmes paires, dans le même processus CPU, trois décisions.

- A utilise `predict_progressive(..., 25000, Arm::Full)` de #1297.
- B utilise `predict_relations(..., Variant::Relations)` de #1298. Les voix
  du classement alternatif ne sont pas retenues.
- C utilise [`Inference::predict_abstaining`](../crates/sml-core/src/posit/nli/progressive/relations.rs)
  avec exactement les voix et scores de B. Dans l'état final après Delta-KV,
  le modèle retrouve A en lisant les scores antérieurs aux relations.
  Si A vaut indéterminé, B donne une conclusion, le lecteur grammatical
  n'a pas tranché et l'hypothèse ajoute un terme de contenu non aligné,
  calculer le score de B moins celui d'indétermination. Rétablir la
  classe indéterminée si l'écart est inférieur ou égal au seuil. Dans
  tous les autres cas, conserver B. Ce retour compte comme une prédiction
  ordinaire. Aucune ligne n'est retirée du dénominateur.

C ne peut donc pas ajouter une erreur à B sur une ligne réussie par A.
En revanche, il peut annuler une correction de B. Le programme contrôle
sur chaque ligne la classe avant abstention, les routes ordonnées, le
respect du seuil, l'identité de la référence et les pertes dans les deux sens.
Revenir à B par `Abstention::default()` ou à A par l'entrée historique.
Aucun code du modèle conversationnel ne change.

## Séparation des données

Les [sept sources supplémentaires](../scripts/posit/abstention-sources.tsv)
et les [treize fichiers obtenus](../scripts/posit/abstention.sha256) sont
liés à leurs empreintes. Consulter les conditions des sources pour toute
réutilisation. Aucune ligne ni aucun poids n'est publié dans ce dépôt.

- Développement uniquement, par langue, 3 853 lignes de SICK (train et dev)
  et 800 de RTE-3 (dev). Maximos Skandalis et al., 2024,
  [SICK-FR](https://huggingface.co/datasets/maximoss/sick-fr/tree/bd3072e2a527be0663500c81e02d5572806eac52)
  et [RTE-3 multilingue](https://huggingface.co/datasets/maximoss/rte3-multi/tree/aca8033a07cdccfb01d3bbd72c31dcef219c4b16).
  SICK utilise la colonne entailment_label. RTE conserve les annotations
  numériques propres à chaque langue, y compris les quatre désaccords.
- Test uniquement, par langue, 12 000 ANLI, 23 000 WANLI et 15 000 FEVER-NLI.
  Moritz Laurer, Wouter van Atteveldt, Andreu Salleras Casas et Kasper Welbers,
  2022, [collection multilingue](https://huggingface.co/datasets/MoritzLaurer/multilingual-NLI-26lang-2mil7/tree/510a233972a0d7ff0f767d82f46e046832c10538).
  Chaque original anglais et sa traduction automatique française partagent
  une annotation. Rapporter séparément les résultats des deux langues.
  Une erreur de traduction peut changer le sens. Il ne s'agit pas d'un
  échantillon de français industriel rédigé par des francophones.

La [préparation](../scripts/posit/prepare_abstention.py) exclut les deux
colonnes, dans les deux langues, des 19 entrées des travaux antérieurs et
des exports bruts MultiNLI anglais et français, SNLI train et test.
Elle exclut du test même les lignes de développement non retenues.
Normaliser par NFKC, repli de casse et suites alphanumériques. Rejeter
toute collision de phrase dans l'un des quatre champs, toute répétition
de paire dans une langue et les lignes vides ou trop larges. Classer
par empreinte de famille et d'indice. Priorité aux quadruplets de phrases
inutilisées, puis complément dans la famille jusqu'au quota. L'ordre final
est commun aux deux langues et indépendant des réponses. Les 100 000
paires ont 46 122 prémisses anglaises et 46 129 françaises distinctes.
L'exclusion de chaînes ne garantit pas l'absence de paraphrases ou
d'exposition dans des travaux hors de ce périmètre.

## Réglage et décision avant examen

[SML-Tutor](../crates/sml-core/src/posit/nli/progressive/relations/abstention.rs) examine
les marges entières 0, 2, 4, 8, 12, 16, 24, 32, 48, 64, 96 et 128.
Un seuil commun doit corriger au moins une indétermination par langue
et coûter au plus deux points de rappel dans chaque autre classe de
chaque langue, sur le développement regroupé. Parmi les seuils admissibles,
retenir celui qui corrige le plus de cas indéterminés puis le plus petit
en cas d'égalité. En l'absence de seuil admissible, la règle reste
désactivée. Le seuil est figé sur deux octets avant la première paire
d'examen. La valeur 65535 désigne la désactivation.

L'[examinateur](../crates/sml-tutor/src/bin/g25_campaign/abstention.rs)
vérifie 34 empreintes de traces historiques de A et B. Il fige les
19 sorties avant d'ouvrir la première vérité terrain d'examen. Les
354 848 lignes historiques servent uniquement à mesurer la rétention,
y compris HANS (implication ou non), les cas industriels de causalité
et de négation et les bancs de [#1298](SML-TUTOR-G25-RELATIONS.md).
Pour chaque classe réelle (0 implication, 1 indétermination, 2 contradiction)
et langue, compter les corrections et les succès perdus de A à B,
de B à C et de A à C. Une erreur remplacée par une autre reste une erreur.
Le champ lost_union compte les réponses justes de A ou B que C manque.
Ce contrôle ne certifie pas tous les acquis des versions plus anciennes.
Une seule perte face à A ou B suffit à écarter une adoption. Ni gain net,
ni réussite de la CI, ni absence de pertes sur ce lot ne promeuvent C.

Les appels directs CPU sont chronométrés indépendamment, hors lecture,
validation et enregistrement. L'ordre tourne sur quatre lignes. Un appel
d'observation sans effet sur la classe, `shadow`, contrôle A avec le même
travail que B et C. Les indices p50 et p95 sont n/2 et 95n/100 dans les
temps triés, origine zéro. Le pic RSS concerne le processus partagé.
Une seule passe. Aucun essai GPU.

## Reproduction autorisée

Utiliser RemoteOps avec les sources, la banque de la
[campagne initiale](https://github.com/Memorithm/RemoteOps/actions/runs/50909187289)
et le lecteur gelé de la [campagne des relations](https://github.com/Memorithm/RemoteOps/actions/runs/50925053091).
Après les quatre conversions précédentes, dans un répertoire privé neuf
avec les cinq paliers sous packs, trial.bin, relations.bin et history.log
(journal de #1298 hors latences et pics RSS), exécuter les commandes suivantes.
Les variables protocol et engine désignent le répertoire scripts/posit et
le binaire sml-g25-campaign de la même révision. SOURCES contient les
treize fichiers publics. Le lecteur de Thor remplace PyArrow et les
empreintes de sortie sont obligatoires pour les deux lecteurs.

```bash
set -euo pipefail
umask 077
python3 -I "$protocol/test_abstention.py"
python3 "$protocol/prepare_abstention.py" "$SOURCES"
sha256sum --quiet --strict --check "$protocol/abstention.sha256"
"$engine" study-abstention packs
```

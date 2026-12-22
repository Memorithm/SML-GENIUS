# Justifier une décision de SML-Genius par le texte

Memorithm, protocole du 22 décembre 2026 établi avant la mesure.
Base [#1299](https://github.com/Memorithm/SML-GENIUS/commit/2cc893c2c6b1e1cdbd458ee22d6585fbc0418460).
Une seule hypothèse expérimentale. Exiger une preuve localisable doit éviter
de confondre proximité des mots et preuve d'une conclusion. Mesurer aussi
les bonnes réponses perdues par excès d'abstention.

## Chemin dans le modèle

Le même modèle, le même routage initial et les mêmes entrées sont comparés.

- A est le mode complet de [#1297](SML-TUTOR-G25-CAMPAIGN.md).
  Un quatrième appel de contrôle donne A à travail comparable (`Observe`).
- B ajoute le lecteur de [#1298](SML-TUTOR-G25-RELATIONS.md) avec
  `Variant::Relations`, sans retenir le classement alternatif.
- C appelle [Inference::predict_justified](../crates/sml-core/src/posit/nli/progressive/relations/justification.rs)
  avec la prémisse, l'hypothèse, la banque et la politique gelées.
  Il lit réellement B après Delta-KV. Une assertion explicite alignée, sa négation
  locale ou une contrainte numérique explicite sur le même prédicat peuvent
  corriger B. Pour les projections de propositions coordonnées ou causales et
  les transformations actif/passif, une concordance avec B est nécessaire.
  Le même vote sans passage recevable donne indéterminé. Des preuves opposées
  reconnues sur la même hypothèse donnent également indéterminé.
  Les classes 0, 1, 2 indiquent implication, indétermination et contradiction.
  La réponse 1 reste dans le dénominateur.

Le résultat expose la décision brute de B et, pour 0 ou 2, une règle et
un intervalle [début, fin[ en octets UTF-8. `proof.passage(p)` extrait le
passage original. `proof.verify(p,h)` revérifie la règle dans le contexte,
`proof.compatible(raw.class)` vérifie la condition d'accord avec B.
Une vérification par le même lecteur garantit la cohérence interne. Seules
les annotations indépendantes permettent une mesure de localisation.
Les règles sont partielles. Les ellipses, anaphores, quantificateurs imbriqués,
abréviations, négations complexes et paraphrases peuvent rester non résolus
ou conduire à une mauvaise interprétation. L'inversion des participants ne
suffit pas à établir une contradiction. Une succession de faits ne prouve
pas un lien causal.

La désactivation consiste à rappeler B ou A. L'interface de conversation,
le journal D27, les ancrages et les 25 000 candidats POSIT sont inchangés.
Aucun entraînement et aucun appel au calibrage de [#1299](SML-TUTOR-G25-ABSTENTION.md).

## Examen figé

[Préparation](../scripts/posit/prepare_evidence.py) et
[18 empreintes](../scripts/posit/evidence.sha256). Les auteurs des
cas contrôlés ont formulé les verdicts et les passages sans accès aux
sorties du candidat. Les entrées ne contiennent ni verdict, ni catégorie,
ni intervalle cible. Les familles externes sont rapportées à part.

1. Les [scènes contrôlées](../scripts/posit/evidence_families.py) couvrent
   culture, faune, archives, sport et voyages. 10 000 paires par domaine
   et par langue. On compte par langue 50 000 prémisses et 16 670 hypothèses
   distinctes, 16 665 triplets avec hypothèse fixe et cinq cas supplémentaires.
   Il y a 16 667 implications, 16 667 indéterminations et 16 666 contradictions.
   Le témoin attendu est la phrase ou proposition pertinente. Les scénarios
   français et anglais sont alignés à la génération, puis triés par empreinte
   du texte de chaque langue pour le chronométrage. La variation de formulations
   et de rôles reste celle de gabarits contrôlés.
2. Les [96 contrastes](../scripts/posit/evidence-contrasts.tsv) rédigés
   séparément donnent 192 lignes. Dans chaque langue, 16 doubles cas par
   phénomène portent sur l'inversion sujet/objet, la portée de la négation
   ou la causalité. Une seule des deux colonnes de texte change. Le
   score strict exige deux réponses justes dans le même groupe.
3. Les [sources externes et révisions](../scripts/posit/evidence-sources.tsv)
   donnent 4 170 paires par langue, après exclusion des cas sans verdict, des
   doublons et des recoupements. Les cas bilingues partagent leur annotation.
   FraCaS, 322 cas, provient du travail d'[Amblard et al. (2020)](https://aclanthology.org/2020.lrec-1.721/)
   et de la [mise en forme bilingue](https://huggingface.co/datasets/maximoss/fracas).
   GQNLI, 299 cas, suit la [traduction manuelle de Skandalis et al. (2024)](https://aclanthology.org/2024.lrec-main.1065/).
   Les deux volets de validation de [LingNLI de Parrish et al. (2021)](https://aclanthology.org/2021.findings-emnlp.421/)
   ont respectivement 1 764 et 1 785 cas, avec
   [traduction automatique](https://huggingface.co/datasets/maximoss/lingnli-multi).
   LitL et LotS partagent certaines prémisses. Les jeux externes ne donnent
   pas d'annotation des passages. Observer les conditions de réutilisation
   de chaque source, dont la restriction non commerciale de FraCaS.
   Aucune redistribution du texte externe ou utilisation pour le réglage.

Le filtrage rejette toute collision de texte entier normalisé par NFKC, casse
et suites alphanumériques, dans les deux colonnes et langues, avec 1 927 017
textes distincts de l'historique inspecté, des exports d'entraînement et
du développement. Ce contrôle ne garantit pas l'absence de paraphrases.
Les traductions, triplets et formulations proches ne sont pas indépendants.

## Vérification et décision

Le [banc SML-Tutor](../crates/sml-tutor/src/bin/g25_campaign/evidence.rs)
exige les mêmes routes ordonnées, le même vote avant justification, les 34
traces de A/B de #1298 et les comptes de A/B sur le lot de #1299.
Il écrit et scelle les 25 sorties avant de consulter la première annotation.
Les fichiers privés `<panel>.proofs` ont une ligne par paire dans l'ordre
du fichier `.input`. Les six champs TSV donnent A, B, C, début, fin et règle.
Le marqueur `0 0 -` en fin de ligne désigne l'absence de citation.

Compter les corrections et succès perdus par transition, par classe réelle
et par langue. La colonne lost_union compte toutes les lignes réussies
par A ou B et ratées par C. Pour les citations, compter les décisions fermes,
les décisions fermes justes, puis la concordance exacte ou le recouvrement
avec le témoin annoté, uniquement si la classe est correcte. Les espaces
et la ponctuation finale de phrase sont ignorés dans cette comparaison.
Mesurer séparément la rétention sur 454 848 lignes incluant HANS binaire
et le diagnostic industriel. Aucun réglage sur ces contrôles.
La moindre perte d'un acquis de A ou B interdit l'adoption, de même qu'un
recul du français. Le bilan net ne déclenche jamais une promotion.

Une seule passe CPU sur Thor. Ordre des quatre appels équilibré par blocs
de quatre, chronométrage par appel hors vérification, lecture et journalisation.
Les p50 et p95 sont les valeurs triées aux indices entiers n/2 et 95n/100
en base zéro. Le pic mémoire concerne le processus partagé. Le futur banc GPU
est séparé. Aucun déploiement.

## Reproduction dans le répertoire privé de l'essai

Après la préparation des entrées de #1299 par RemoteOps, avec les mêmes
packs, ancrages, historique et politique de relations, ajouter les quatre TSV
externes vérifiés dans le répertoire SOURCES. Utiliser un répertoire neuf
et un exécutable de la même révision. Le lecteur PyArrow local et le lecteur
RemoteOps doivent donner les mêmes empreintes.

```bash
set -euo pipefail
umask 077
python3 -I "$protocol/test_evidence.py"
python3 -I -X utf8 "$protocol/prepare_evidence.py" "$SOURCES" "$reader"
sha256sum --quiet --strict --check "$protocol/evidence.sha256"
"$engine" study-evidence packs
```

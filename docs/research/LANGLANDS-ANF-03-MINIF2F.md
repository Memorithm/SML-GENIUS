# LANGLANDS-ANF-03 — miniF2F sur Lean 4

## Périmètre et provenance

[Zheng et al., ICLR 2022](https://arxiv.org/abs/2109.00110v2) décrivent miniF2F.
Le [dépôt original d'OpenAI, 2 juin 2022](https://github.com/openai/miniF2F/tree/4e433ff5cadff23f9911a2bb5bbab2d351ce5554/lean)
fournit les deux ensembles Lean 3 de 244 problèmes, sous Apache-2.0.
Le [port Lean 4 de Kaiyu Yang, 25 mars 2026](https://github.com/yangky11/miniF2F-lean4/tree/5746b7d6c47855ce1294bed87329618ff7f1bc31)
fournit les déclarations utilisées ici et une licence MIT.
Les deux avis sont copiés avec chaque extraction locale. Les données restent hors du dépôt.

La métrique est le nombre de preuves acceptées sur 244 pour une proposition par problème.
Les références de comparaison doivent employer les mêmes énoncés, imports et limites.
L'intersection des noms avec la distribution Lean 3 atteint 241 sur Valid et 242 sur Test.
Cette mesure ne prouve aucune équivalence des formalismes. Les résultats doivent porter le nom du port et sa révision.
Valid sert de DEV, Test reste réservé à l'évaluation finale. Aucun des deux ne sert à apprendre.
Les réponses textuelles de MATH-500 ont leur propre protocole.

## Préparer DEV sur Linux x86-64

Depuis le dépôt SML-GENIUS, avec Git, Python 3 et elan installés, utiliser des dossiers vierges.
La préparation de Mathlib exige plusieurs gigaoctets de stockage sur disque.

```bash
set -eu
work="$(mktemp -d)"
git init -q "$work/port"
git -C "$work/port" fetch --depth 1 https://github.com/yangky11/miniF2F-lean4.git 5746b7d6c47855ce1294bed87329618ff7f1bc31
git init -q "$work/original"
git -C "$work/original" fetch --depth 1 https://github.com/openai/miniF2F.git 4e433ff5cadff23f9911a2bb5bbab2d351ce5554
python3 scripts/langlands_minif2f/extract.py "$work/port" "$work/original" --split valid --out "$work/dev"
git clone --branch v4.24.0 --depth 1 https://github.com/leanprover-community/mathlib4.git "$work/mathlib4"
(cd "$work/mathlib4" && lake exe cache get)
export LEAN24="$(cd "$work/mathlib4" && elan which lean)"
python3 -m unittest discover -s scripts/langlands_minif2f -v
```

L'extracteur lit les objets Git aux révisions fixées, sans extraire les répertoires de travail du benchmark.
Il vérifie les licences, la configuration, les agrégats d'importation, les empreintes des fichiers et des flux JSONL.
Il retire uniquement le préambule commun et le trou de preuve final. Chaque champ `statement` contient le texte
UTF-8 de `theorem` jusqu'avant `:=`, espaces compris. Les identifiants et les corps sans nom normalisés par
suppression des commentaires de ligne et réduction des espaces doivent être uniques dans les deux ensembles.
Ce filtre lexical laisse passer les variantes par renommage et les équivalences sémantiques. Contrôler séparément
les recouvrements avec TRAIN et ses dépendances avant tout apprentissage. Sans `--split` et `--out`, seuls
les agrégats sont imprimés. La vérification automatique de l'intégrité des deux ensembles ne délivre aucun label.

## Vérifier les propositions de Rust

Produire quatre flux JSONL à partir de `$work/dev/tasks.jsonl` et les figer avant de lancer l'oracle.
Un flux donne exactement une ligne par identifiant, par exemple `{"id":"demo","action":"rfl"}` ou
`{"id":"demo","action":null}` pour l'abstention. Toute autre clef, répétition, omission ou action hors de la
liste `ACTIONS` de `check.py` invalide le flux complet. Les identifiants servent à relier les résultats aux
énoncés, sans fournir une caractéristique d'apprentissage.

```bash
python3 scripts/langlands_minif2f/check.py "$work/dev/tasks.jsonl" \
  baseline.jsonl "$work/baseline.json" \
  --also ablation1.jsonl "$work/ablation1.json" \
  --also ablation2.jsonl "$work/ablation2.json" \
  --also candidate.jsonl "$work/candidate.json" \
  --lean "$LEAN24" --mathlib "$work/mathlib4" --memory-mib 8192
```

L'oracle vérifie le binaire Lean 4.24.0, sa révision, le manifeste Mathlib et les révisions Git des dépendances.
Le compilateur, les bibliothèques et les objets compilés provenant de la construction ou du cache officiel
doivent venir d'un environnement de confiance. Les contrôles Git ne certifient pas les binaires générés.
Le vérificateur utilise un répertoire temporaire, une seule tâche Lean, un million de battements par commande
et le seuil mémoire Lean `-M` fixé à 4096 Mio par défaut, réglable jusqu'à 12288 Mio. Ce seuil ne garantit
pas une limite stricte du système. La présélection partage un import Mathlib et dispose de 30 secondes multipliées
par le nombre de propositions. Une sortie incomplète interrompt le calcul. Un succès requiert une seconde
exécution isolée en 30 secondes avec le seul énoncé original et l'action proposée, sans erreur, sans aveu et
avec `#print axioms` limité à `propext`, `Classical.choice` et `Quot.sound`. Un témoin vrai et un faux
contrôlent l'oracle. Un échec de présélection peut sous-estimer les réussites. Les contrôles synthétiques
ne comptent jamais dans le score.

Chaque rapport détaille les abstentions, échecs et réussites, les gains, pertes et acquis conservés par rapport
au premier flux. `--also` réutilise en mémoire uniquement les réussites isolées strictement identiques.
Le champ `cached` mesure cette réutilisation. Le pic mémoire des processus enfants est cumulatif sous Linux.
Pour comparer les temps et mémoires, lancer les quatre conditions séparément sans réutilisation, mesurer aussi
le moteur Rust, conserver les mêmes budgets et consigner le matériel et les versions.

## Verrouillage de TEST

Avant l'extraction de Test, archiver le protocole, les révisions, les budgets, les graines, le modèle, les
empreintes des conditions et les contrôles de contamination. Restreindre l'accès au poste d'évaluation.
Les deux scripts demandent `--frozen` avec le même reçu non vide et vérifient son empreinte. Ce contrôle
de cohérence ne garantit ni la date ni l'exhaustivité du gel. Ne jamais ajuster la méthode après consultation
de TEST. Conserver les rapports détaillés hors du circuit d'apprentissage.

# Rejouer LANGLANDS-ANF-04

Depuis la racine du dépôt, sous Linux x86-64, utiliser Rust 1.89.0 et Python 3.11
sans bibliothèque tierce. Le code d’apprentissage et d’évaluation est en Rust.
Les petits programmes Python manipulent les entrées, les appels Lean et les reçus.
Aucun serveur ni poids externe. Les vérifications locales complètes sont celles de
`bash .githooks/pre-push`. Les fichiers publiés ne contiennent ni énoncés ni solutions.

## 1. Entrées autorisées

Utiliser les copies authentifiées de `train/train.json`, `train/sources.jsonl` et
`dev/tasks.jsonl` de la livraison ANF-03. Les deux inventaires peuvent aussi être
reconstruits depuis des dépôts Git locaux contenant les commits indiqués. La
reconstruction ne parcourt que les objets gln requis et les objets Valid et
métadonnées du port. Ne pas lancer les générateurs globaux d’ANF-03.

- [constantterm, gln, 29 décembre 2026](https://github.com/constantterm/gln/tree/9924a353b78b2920c20fdf585ae0e302d6206451), licence Apache 2.0 contrôlée.
- [Kaiyu Yang, miniF2F Lean 4, 25 mars 2026](https://github.com/yangky11/miniF2F-lean4/tree/5746b7d6c47855ce1294bed87329618ff7f1bc31/MiniF2F/Valid), licence du port et inventaire Valid contrôlés.
- [Mathlib, révision f897ebc](https://github.com/leanprover-community/mathlib4/tree/f897ebcf72cd16f89ab4577d0c826cd14afaafc7) avec les .olean et les révisions exactes du manifeste.
- [Lean 4.24.0](https://github.com/leanprover/lean4/releases/tag/v4.24.0) pour les tactiques et [Lean 4.34.1](https://github.com/leanprover/lean4/releases/tag/v4.34.1) pour les traces originales gln. Les exécutables sont épinglés par empreinte.

Les variables `GLN`, `PORT` et `MATHLIB` désignent les chemins absolus des dépôts
locaux. `LEAN34` et `LEAN24` désignent les exécutables, hors lanceur elan.
Avec les données déjà disponibles, remplacer les deux appels à inputs04 et les
deux appels à core et train par la copie des trois fichiers dans les mêmes répertoires.
Le run publié réutilise le TRAIN certifié de #1427.

```bash
set -euo pipefail
w=$(mktemp -d)
s=scripts/langlands_lean
d=docs/research/langlands-anf04
python3 -B "$s/inputs04.py" gln "$GLN" "$w/train"
python3 -B "$s/inputs04.py" valid "$PORT" "$w/dev"
python3 -B "$s/core.py" "$w/train" "$LEAN34"
python3 -B "$s/train.py" "$w/train" "$LEAN24" "$MATHLIB"
python3 -B "$s/holdout04.py" "$w/train/sources.jsonl" "$w/gln"
```

## 2. Matrices DEV

Les fichiers `gln.json` et `valid.json` contiennent les contrats, les coûts,
une ligne de six codes par énoncé dans l’ordre du manifeste et les certificats
dans l’ordre ligne puis action. `s` désigne un échec au filtrage, `f` un échec
isolé et `v` un succès isolé. `F` et `V` sont des verdicts repris de #1427.
`x` et `t` signalent une erreur externe ou un délai dépassé. La restauration
recalcule les empreintes des scripts Lean, des matrices et des reçus. Elle n’établit
pas à elle seule la validité mathématique des preuves.

```bash
python3 -B "$s/archive04.py" replay "$w/gln/tasks.jsonl" "$d/gln.json" "$w/oracle-gln"
python3 -B "$s/archive04.py" replay "$w/dev/tasks.jsonl" "$d/valid.json" "$w/oracle-valid"
```

Pour une contre-vérification indépendante avec Lean, utiliser à la place des deux
commandes de restauration les commandes suivantes, avec un répertoire neuf.
Les répertoires de reprise sont supposés locaux et fiables. Le chemin froid
n’a besoin d’aucun reçu antérieur. Des erreurs ou délais différents changent
les empreintes et imposent de signaler la différence. Les résultats publiés
ne doivent jamais être réécrits à partir d’une telle exécution.

```bash
python3 -B - "$s" "$LEAN24" "$MATHLIB" "$w/gln/headers.lean" <<'PY'
from pathlib import Path
import subprocess, sys
sys.path.insert(0, sys.argv[1])
import coverage04
lean, mathlib, declarations = map(Path, sys.argv[2:])
env = coverage04.check.environment(lean, mathlib)
subprocess.run([lean, '-t0', '-j1', '-M8192', declarations], env=env, timeout=60, check=True)
PY
python3 -B "$s/coverage04.py" "$w/gln/tasks.jsonl" "$w/oracle-gln" --fresh --lean "$LEAN24" --mathlib "$MATHLIB"
python3 -B "$s/coverage04.py" "$w/dev/tasks.jsonl" "$w/oracle-valid" --lean "$LEAN24" --mathlib "$MATHLIB"
```

Le run publié a ajouté `--cache03` avec le répertoire des sept flux de prédictions
et reçus DEV d’ANF-03. L’oracle contrôle chaque empreinte avant de mutualiser les
verdicts. Les incidents sont retentés. Aucun cache de ce type sur gln.

## 3. Mesurer puis comparer sans réapprentissage

Le binaire refuse tout TRAIN ou inventaire différent des empreintes admises.
La commande coverage n’a aucun argument de modèle. La commande fit n’a aucun
argument d’évaluation. La commande compare ne modifie aucun poids ni classement.
Les empreintes doivent provenir de la livraison de confiance. Elles protègent
contre une confusion de fichiers, sans authentifier un producteur malveillant.

```bash
python3 -B -m unittest discover -s "$s" -p test_coverage04.py
cargo test --locked -p sml-tutor --lib langlands
cargo test --locked -p sml-tutor --example langlands_anf04
cargo build --locked -p sml-tutor --example langlands_anf04
bin="${CARGO_TARGET_DIR:-target}/debug/examples/langlands_anf04"
gln=41dc11f130a017f8757c4fea1bf6fad2b90c9e8273cbdf624c4e8443405cb063
valid=854f1b527f13add8fa96052e7f1a2179407789912601c52baabdb774c390d055
policy=b0c1eb2e013a04370419b5e5ce8093ff4b1365dff27d7afba3a94bcf5fe1a24d
"$bin" coverage "$w/gln/tasks.jsonl" "$w/oracle-gln/matrix.json" "$gln"
"$bin" coverage "$w/dev/tasks.jsonl" "$w/oracle-valid/matrix.json" "$valid"
"$bin" fit "$w/train/train.json" "$w/policy.json"
"$bin" compare "$w/policy.json" "$policy" "$w/gln/tasks.jsonl" "$w/oracle-gln/matrix.json" "$gln"
"$bin" compare "$w/policy.json" "$policy" "$w/dev/tasks.jsonl" "$w/oracle-valid/matrix.json" "$valid"
```

Comparer les comptes, les sélections et les empreintes. Le temps et le pic RSS
dépendent de la machine. Le profil de développement du workspace est optimisé
au niveau 1. La parité du lecteur compilé avec le lecteur de référence est
vérifiée bit à bit avant le chronométrage.

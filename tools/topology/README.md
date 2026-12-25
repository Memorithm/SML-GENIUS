# Analyse topologique vivante de SML-GENIUS

Outil sans dépendance (Python 3.11+, bibliothèque standard, plus `cargo
metadata`) qui relit tout le dépôt et produit une page autonome
`sml-genius-structure.html`, ouvrable hors ligne par double-clic.

```bash
python3 tools/topology/sml_topology.py build            # → target/topology/
python3 tools/topology/sml_topology.py build --history-weeks 0   # plus rapide, sans historique
python3 -m unittest discover -s tools/topology -p 'test_*.py'
```

Le workflow `.github/workflows/topology-report.yml` la régénère après chaque
fusion sur `main` : page en artefact du run (90 jours), bilan dans le résumé
du job, commentaire sur la PR fusionnée si elle introduit ou résout des
problèmes. Il ne bloque jamais une fusion.

## Ce que la page montre

| Vue | Contenu |
|---|---|
| Santé | indicateurs et tendance, bilan de la dernière fusion, fronts actifs, problèmes classés par gravité avec correction proposée |
| Liaisons à faire | pour chaque module ou couche isolé, les points d'entrée lancés où le brancher, regroupés en lots |
| Couches | toutes les couches repérées dans les noms (A27, R3, NIR-2, CSL-1, SMD-1, BCD-14…) et leur état |
| Évolution | indicateurs sur les N dernières semaines (une analyse complète par semaine) |
| Graphe du code | modules, crates, bins ; statut, activité récente, liaisons proposées en vert |
| Cartes vérifiées | cartes d'architecture déclarées, chaque affirmation relue dans le code |
| Activations | instantanés mesurés (aujourd'hui l'organe R3), signalés périmés si le code change |
| Prompt global | un prompt unique décrivant tout le travail de raccordement à faire |

## Comment c'est calculé

* **Statut d'un module** : chemin `use` depuis un point d'entrée produit
  (`config.json`), un bin ou exemple lancé par un workflow SML-GENIUS ou par
  RemoteOps/scirust (`data/external_launchers.json`), des tests seulement, ou
  rien.
* **Problèmes** : références de workflow cassées et filtres `cargo test` qui
  ne sélectionnent aucun test (critique) ; modules orphelins, travail récent non
  raccordé, cartes devenues fausses (élevé) ; îlots atteints seulement par des
  tests, couches non raccordées, cycles, dépendances utilisées seulement par
  les tests (moyen) ; bins jamais lancés, modules géants, docs citant des
  fichiers disparus, dépendances inutiles (faible).
* **Liaisons proposées** : points d'entrée lancés qui utilisent déjà les
  dépendances du module, ont été modifiés avec lui (co-modifications git) ou
  portent un nom proche. Les hôtes dont le module dépend déjà sont écartés
  (sinon le raccord créerait un cycle). C'est un point de départ, pas une preuve.
* **Couches** : jetons `préfixe + numéro` dans les noms de drapeaux, fichiers,
  documents et workflows. Une couche est « en service » si un point d'entrée
  lancé la porte. Aucune liste figée : A28 ou R4 apparaîtront seules.
* **Historique** : un commit de `main` par semaine, analysé depuis `git
  archive` (il faut l'historique complet : `fetch-depth: 0`). Les lanceurs
  externes utilisés sont ceux du relevé courant.

## Maintenir

* **Accepter un problème** (banc d'essai volontaire, archive) : ajouter sa clé
  (affichée sur la carte du problème) dans `accepted` de `config.json`, avec la
  raison : `"orphelin:sml-core::x": "archive HLE-0, décision du 2026-12-11"`.
* **Relever les lanceurs externes** (RemoteOps, scirust) :
  `build --external RemoteOps=../RemoteOps --external scirust=../scirust`
  réécrit `data/external_launchers.json`.
* **Carte vérifiée** : un fichier `overlays/<id>.json` (boîtes `nodes`, flèches
  `edges` de type `active`/`optional`/`missing`, `notes`). Chaque élément porte
  des preuves : `{"file", "pattern"}` (motif présent), `{"file", "absent"}`
  (motif absent, globs admis), `{"module", "status": [...]}` ou `{"flag"}`. Une
  preuve perdue lève « Carte périmée » ; une absence qui disparaît signale une
  liaison peut-être réalisée.
* **Instantané** : `snapshots/<id>.json.gz` avec `provenance.sources`
  (empreintes SHA-256 des fichiers mesurés) et `provenance.refresh` (comment le
  régénérer). Celui de R3 vient de `r3_activations.py` ; il lit TRAIN et DEV de
  SMD-1, jamais TEST.

Limites : analyse statique (un appel par macro, réflexion ou chaîne n'est pas
vu) ; les filtres `cargo test` sont rapprochés des noms de fonctions par
sous-chaîne.

`vendor/` : Cytoscape.js 3.30.2, layout-base 2.0.1, cose-base 2.2.0,
cytoscape-fcose 2.2.0 (MIT, voir `vendor/LICENSES.txt`), embarqués dans la page
pour qu'elle fonctionne hors ligne.

# CSL-1 — apprentissage compositionnel des fonctions booléennes (ANF)

Base : `main` @ `0951258` (2026-12-24). Branche : `research/claude-anf-composition`.
Crate nouveau : `crates/sml-compose`. Raccord : `crates/sml-tutor` (mode
`AnfLearnerMode::Compose`, OFF par défaut) et exécution native `sml-decision`.
Résultats bruts : [`CSL1_RESULTS_20261224.md`](CSL1_RESULTS_20261224.md).

Ce document ne revendique aucun gain linguistique. Toutes les mesures portent
sur des fonctions booléennes synthétiques à oracle exact ; un gain sur une
porte ou un circuit n'est pas un gain sur le texte.

## 1. Audit des chemins ANF au SHA `0951258`

| Module | Ce qu'il fait | Consommateurs hors tests | Statut |
|---|---|---|---|
| `train.rs` | relaxation latente des 16 tables à 2 entrées, inférence dure | `circuit.rs`, `forge_topology`, `candidate`, `task_loss`, `boolean_integral`, `semantic/rae_learned_route`, bins | utilisé |
| `circuit.rs` | circuit acyclique à **câblage fixe**, identités de portes apprises par gradient | `sml-cli` (démo XOR→AND), `sml-decision` (types `SignalRef`/`TruthTable2` seulement) | utilisé, câblage jamais appris |
| `anf_local.rs` | porte ANF locale k ≤ 8 en tranches de bits | ~20 modules de recherche A6, exemples Tutor | utilisé (recherche) |
| `anf_constructive.rs` | résidu XOR, recherche exhaustive de synergie k ≤ 4 | modules `anf_credit*`, 6 bins de banc, exemples `sml_tutor_parity3`, `native_cycle` | utilisé (recherche) |
| `anf_wide_sparse.rs` | exécuteur ANF large parcimonieux, DAG de préfixes partagés | `sml-qwl07`, `wide_anf_selected_pages`, modules A6/E5 | primitive d'exécution, pas d'apprenant |
| `anf_wide_active_learn.rs` | requêtes d'appartenance, grammaire ancrée | bin `sml-wide-active-learn-bench` seul | prototype non raccordé |
| `anf_wide_overlap_learn.rs` | requêtes actives, supports chevauchants | bin `sml-wide-overlap-learn-bench` seul | prototype non raccordé |
| `anf_sbg_unified.rs` | boucle ANF → SBG/MOR → Delta-KV | bin `sml-unified-loop-smoke` seul | smoke, non raccordé |
| `wide_anf_routed.rs` | experts ANF larges routés | `wide_anf_delta_kv` + bin smoke | non raccordé |
| `wide_anf_delta_kv.rs` | page ANF large + Delta-KV | bin `sml-wide-delta-kv-smoke` seul | non raccordé |
| `tutor/anf_lesson.rs` | **apprenant réellement utilisé** par `sml-tutor` / `sml-tutord` : élimination GF(2) dense sur tous les monômes de degré ≤ d | `sml-tutor::engine` | chemin de production de l'apprentissage Tutor |

Constats qui motivent CSL-1 :

1. Le seul apprenant ANF du chemin Tutor exige une ligne TRAIN par monôme de
   l'univers (`Σ C(n, ≤ d)`), donc croît en `n^d` ; il ne crée ni ne réutilise
   aucune sous-expression et ignore les prérequis.
2. Le circuit à portes binaires (`circuit.rs`) apprend des tables mais pas la
   topologie ; sur parité 6, produit de parités et junta aléatoire il reste au
   hasard ou à 87 % (§5.E).
3. Les apprenants larges (WL2/WL3) supposent des requêtes actives et des
   grammaires restreintes ; ils ne sont pas raccordés.

## 2. Conception

### 2.1 Représentation commune : DAG hash-consé (`net.rs`)

Nœuds `Zero`, `One`, `Var(i)`, `And(a,b)`, `Xor(a,b)`, `Lut{ins ≤ 8, table}`.
Toute sous-expression structurellement identique reçoit le même identifiant :
une sous-expression apprise une fois est stockée une fois et réutilisée par
tous ses consommateurs (y compris entre leçons, §2.4). La base `{AND, XOR, 1}`
est complète ; `two_input_gates` abaisse tout modèle (LUT comprises, par
transformée de Möbius) vers le format natif `GateSpec`/`TruthTable2`.

Coûts exacts mesurés par `Net::cost` sur le sous-DAG atteignable : portes,
`ops2` (portes à 2 entrées comptées sur le DAG réellement abaissé, partage et
simplifications compris), profondeur, support, **bits
logiques** (4 bits de table par porte binaire, `2^k` par LUT, plus le câblage
explicite `⌈log2 signaux⌉` par référence) et **octets réels** du checkpoint
sérialisé (`SMLCMP01`, décodage validé : magic, longueurs, acyclicité,
doublons). La latence est mesurée en ns par ligne (évaluation en tranches de
64 lignes).

### 2.2 Apprenant compositionnel (`learn/compose.rs`)

Sur chaque région (sous-ensemble de lignes TRAIN), dans l'ordre :

1. **Lecture linéaire exacte** : élimination GF(2) sur `{1, x_i, bibliothèque}`.
   Toute parité, de tout ordre, est résolue ici sans corrélation marginale ni
   d'ordre bas. Si elle échoue, **relèvement quadratique** : ajout des produits
   `x_i x_j` sur les entrées les plus interactives de la région, autant que les
   lignes peuvent en certifier.
2. **Facteurs affines certifiés** : les formes affines nulles sur toutes les
   lignes positives (enveloppe affine GF(2), `gf2::affine_hull_forms`) sont des
   facteurs exacts, `f = Π(1+L_i)·g` ; symétriquement pour les négatives,
   `f = 1 + Π(1+L_i)·(1+g)`. Le produit est construit une fois, `g` est appris
   sur l'enveloppe seule. Un produit de m parités, dont l'ANF plate a `w^m`
   monômes, devient m formes affines et m−1 ET.
3. **Découpage par pivot** : `f = f0 + p·(f0 + f1)` avec `p` une entrée, une
   forme affine de poids 2 (paires les plus corrélées à l'ordre 2) ou une
   sous-expression de bibliothèque, choisi par anticipation d'un pas (le pivot
   dont les deux enfants sont résolus par 1–2 gagne). Deux enfants identiques
   fusionnent par hash-consing.

**Garde-fou statistique** : chaque ajustement exact ou facteur exige
`lignes ≥ rang + marge`, la marge augmentant de `log2(nombre d'hypothèses
testées)` (correction de tests multiples). Preuve insuffisante ⇒ abstention.
**Bruit** : RANSAC GF(2) pour la lecture linéaire et pour l'enveloppe
(sous-ensembles aléatoires de positives, au plus `bruit × lignes` exceptions).

### 2.3 Choix appris sous budget (`learn/mod.rs::portfolio`)

Candidats : ANF dense d1..d3 (forme du témoin Tutor), ANF parcimonieuse d2..d4
sur support criblé (Walsh ordres 1–2), une LUT k = 8 (substitut minimal, voir
§3), l'apprenant compositionnel. Chaque candidat est ajusté sur 80 % de TRAIN,
noté sur les 20 % restants (TRAIN seulement), rejeté s'il dépasse le `Budget`
(bits logiques, `ops2`, profondeur, octets), puis on garde le plus exact et, à
exactitude égale, le moins coûteux ; réajustement sur tout TRAIN. DEV n'est que
rapporté ; TEST et hors domaine ne sont jamais vus.

### 2.4 Réutilisation entre tâches

`Library::from_models` importe la racine et les nœuds produits d'un modèle
antérieur ; ils deviennent colonnes de la lecture linéaire et pivots. Dans
Tutor, la bibliothèque est construite à partir des checkpoints des
**prérequis** de la leçon (déjà réexaminés par le moteur).

## 3. Interface commune avec ARITY-01 et l'exécuteur à préfixes partagés

CSL-1 ne réimplémente ni la sélection adaptative d'une porte locale 1..8 ni
l'exécuteur parcimonieux à préfixes partagés. `JuntaLut` n'est qu'un substitut
de comparaison (vote majoritaire sur un support criblé). Points de jonction :

- **Sélecteur de porte locale → portfolio** : implémenter
  `sml_compose::learn::StructureLearner { fn name(&self) -> String; fn fit(&self,
  data: &Dataset, ctx: &FitContext) -> Option<Model> }` et produire un nœud
  `Net::lut(ins, table)` (k ≤ 8, table `2^k` bits, bit `i` de l'index = entrée
  `i`). Le choix sous budget et les coûts s'appliquent alors sans changement.
- **Sélecteur de porte locale → apprenant compositionnel** : une porte locale
  apprise peut entrer comme feature de bibliothèque (`Library.features`) ; elle
  devient pivot et colonne de lecture.
- **Exécuteur à préfixes partagés** : `Net` est déjà un DAG de produits
  partagés. Contrat proposé : l'exécuteur consomme `Net::two_input_gates(root)`
  ou directement les nœuds `And` d'un modèle ; la sémantique de référence est
  `Net::eval` / `Net::eval_cols` (oracle bit-exact).
- **Checkpoint** : `SMLCMP01` (§2.1) ; décodeur strict `Net::decode`.

**État après fusion d'ARITY-01 (#1339, `32e051a`, fusionné dans cette branche
par `33882e9`).** L'API réelle est
`sml_core::anf_constructive::fit_validate_adaptive_arity(network, train,
validation, AdaptiveArityTarget, candidates, AdaptiveArityBudget)` : elle
raffine **une** porte récurrente nommée d'un `LocalAnfNetwork` (k = 1..8,
≤ 16 candidats, sous-ensembles exhaustifs, choix DEV, parent inchangé en cas de
refus) et rend un `AdaptiveArityDecision` (`trials[]` avec `fan_in`,
`coefficient_bits`, `nonzero_monomials`, `inputs`). CSL-1 ne l'appelle pas
encore et ne la duplique pas. L'adaptateur prévu, non écrit dans cette PR :
(1) réseau à un pas dont les entrées sont les colonnes du `Dataset` ;
(2) candidats = support criblé par `flat::screen` (≤ 16) ; (3) la porte retenue
est importée dans `Net` soit par sa table (`Net::lut`), soit par ses monômes
non nuls (`Net::monomial` + `Net::xor_many`), ce qui la rend coûtée par
`Net::cost` comme les autres candidats du portfolio. `JuntaLut` reste le
substitut de banc tant que cet adaptateur n'est pas mesuré.

## 4. Protocole

- n = 24 entrées, 5 graines, TRAIN ∈ {128, 256, 512, 1024, 2048, 4096} lignes
  uniformes ; DEV 512 ; TEST 4096 uniformes ; **hors domaine** 1024 lignes à
  bits biaisés p = 0,2 ; ensembles disjoints.
- Oracles indépendants (`tasks.rs`) : popcounts et tables, jamais un `Net`.
- « Exact » = 100 % TEST **et** 100 % hors domaine sur les 5 graines.
- Bruit : 3 % d'étiquettes TRAIN inversées, DEV/TEST propres, tolérance 6 %.
- Familles : parité 12 ; ANF parcimonieuse 6 termes deg ≤ 4 ; produit de 3
  parités de 3 et de 4 parités de 4 ; somme de 2 produits de parités ; produit
  scalaire sur 3 paires masqué par une parité de 8 (aucune corrélation d'ordre
  bas) ; majorité de 3 parités de 3 ; junta aléatoire de 6 entrées.
- Témoin binaire : `sml_core::circuit::LatentBooleanCircuit` (32 portes,
  câblage aléatoire fixe, gradient), n = 12.

## 5. Résultats (CPU conteneur 4 cœurs, `--release`)

### 5.A TRAIN minimal pour un modèle exact (5/5)

| tâche | dense d1 | dense d2 | dense d3 | parci. d2 | parci. d3 | parci. d4 | LUT-8 | **compose** | sans facteur | sans découpage | portfolio |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| parité 12 | 128 | 512 | 4096 | 512 | 4096 | — | — | **128** | 128 | 128 | 128 |
| ANF parci. 6t d4 | — | — | — | — | — | — | — | — | — | — | — |
| produit 3×3 | — | — | 4096 | — | 4096 | — | — | **512** | — | 512 | 512 |
| produit 4×4 | — | — | — | — | — | — | — | **512** | — | 512 | 1024 |
| somme 2 produits | — | — | 4096 | — | 1024 | 2048 | — | **512** | 512 | — | 512 |
| IP masqué 3+8 | — | 512 | 4096 | 512 | 4096 | — | — | **512** | 512 | 512 | 512 |
| majorité 3 parités | — | 512 | 4096 | 512 | 4096 | — | — | **512** | 512 | 512 | 512 |
| junta 6 aléatoire | — | — | — | — | — | — | 4096 | **1024** | 1024 | — | 4096 |

« — » : jamais exact jusqu'à 4096 lignes (abstention ou erreurs).

### 5.B Coût à exactitude égale

| tâche (TRAIN) | modèle | portes | bits logiques | octets | prof. | ns/ligne |
|---|---|---:|---:|---:|---:|---:|
| produit 3×3 (4096) | dense/parci. d3 | 95 | 1710 | 890 | 8 | 3,1–3,4 |
| | **compose** | **10** | **140** | **125** | 5 | **0,66** |
| produit 4×4 (512) | **compose** (seul exact) | 28 | 448 | 301 | 6 | 1,6 |
| somme 2 produits (1024) | parci. d3 | 29 | 464 | 298 | 6 | 1,08 |
| | **compose** | **20** | **286** | **221** | 7 | 1,07 |
| junta 6 (4096) | LUT-8 | 1 LUT (68 portes après abaissement) | 288 | 99 | 1 | 12,6 |
| | compose | 48 | 774 | 465 | 13 | 1,6 |
| parité 12, IP masqué, majorité | tous les exacts | identiques (11 / 13 / 53 portes) | | | | |

Bilan coût/exactitude : à **coût égal ou inférieur**, compose est exact là où
l'ANF plate s'abstient (produits, somme de produits, junta 6 dès 1024 lignes).
À **exactitude égale**, il réduit portes ×9,5, bits ×12 et octets ×7 sur le
produit 3×3, et −31 % de portes sur la somme de produits ; il retrouve le même
modèle que l'ANF dense quand celle-ci est déjà minimale (parité, IP masqué,
majorité). La LUT-8 est la plus compacte en octets sur la junta non structurée
(68 portes à 2 entrées une fois abaissée, contre 48 pour compose) mais exige
4× plus de lignes ; sa latence de 12,6 ns/ligne mesure l'évaluateur LUT de
référence (énumération des cellules), pas un exécuteur optimisé.

### 5.C Bruit (3 % TRAIN)

Exact 5/5 pour compose sur parité 12 (1024, 4096) et produit 3×3 (1024, 4096) ;
l'ANF dense d2 s'abstient, la LUT-8 plafonne à 85–87 %. **Échec** sur l'IP
masqué bruité : abstention ou ~50 %, et 15–48 s par ajustement.

### 5.D Budget

Plafond 256 bits : modèles exacts pour parité, produit 3×3, IP masqué ;
abstention ailleurs (aucun modèle sous le plafond). Plafond 1024 bits : compose
retenu pour les produits et la somme, ANF dense d2 pour IP masqué et majorité
(égalité de qualité, coût égal). Junta 6 : 4/5 exacts seulement — la sélection
sur 20 % de TRAIN a retenu une fois la LUT à 99,5 %.

### 5.E Relations nouvelles et réutilisation

A = produit 3×3 appris sur 1024 lignes, mis en bibliothèque.

| cible | compose à froid | compose + bibliothèque A | dense d3 |
|---|---|---|---|
| B = A ⊕ parité(x22, x23) | non exact ≤ 256 lignes | **exact dès 64** (12 portes) | ≥ 2325 lignes |
| C = A ∧ x21 | non exact ≤ 256 lignes | **exact dès 128** (11 portes) | ≥ 2325 lignes |

### 5.F Témoin à portes binaires (n = 12, 512 lignes)

`LatentBooleanCircuit` 32 portes : parité 6 → 50 %, produit 3×2 → 87 %,
junta 4 → 50 % (≈ 0,5 s d'entraînement). Compose : 100 % sur les trois
(5, 9, 14 portes).

## 6. Intégration démontrée

- **Tutor OFF/ON** (`crates/sml-tutor/tests/csl1_compose_off_on.rs`) : même
  curriculum compositionnel (n = 12, 5 familles, degrés 2..5), mêmes
  partitions, même plafond TRAIN 512 lignes, même examinateur (règle des
  100 %) :
  - leçons indépendantes : **OFF 3/5 consolidées, ON 5/5** ;
  - leçons chaînées (prérequis réexaminés + bibliothèque) : OFF 0/5 (le
    premier prérequis bloque la chaîne), **ON 5/5** ;
  - chaque checkpoint ON repasse un réexamen exhaustif (4096 points) depuis le
    seul store (`reexamine_math`).
  - curriculum historique dense : états identiques et **checkpoints octet pour
    octet identiques** OFF/ON (le témoin est toujours exécuté d'abord).
  - temps d'apprentissage : 92 → 161 ms (indépendant), 41 → 303 ms (chaîné).
- **Exécution native** (`crates/sml-compose/tests/native_decision_export.rs`) :
  un circuit appris est compilé en `sml_decision::DecisionProgram` et évalué sur
  2048 enregistrements : bit-exact avec `Net::eval` et avec l'oracle
  indépendant, zéro abstention.
- **Équivalence du témoin** (`tests/witness_equivalence.rs`) : `DenseAnf`
  reproduit `sml_core::tutor::anf_lesson::learn` sur tout le domaine et
  s'abstient dans les mêmes cas.
- Retour arrière : `AnfLearnerMode::Witness` (défaut) ; `AnfFamily::Dense`
  conserve l'encodage et l'identité historiques des leçons.

## 7. Régressions, limites et causes

1. **ANF parcimonieuse de degré 4 à spectre bas plat** (6 termes, n = 24) :
   aucun apprenant exact ≤ 4096 lignes. Cause : le XOR de termes à supports
   disjoints annule toutes les corrélations d'ordre ≤ 2, donc criblage et
   pivots sont aveugles ; l'ANF dense d4 demanderait 12 951 lignes.
2. **Bruit + IP masqué** : le RANSAC par région ne trouve pas de sous-ensemble
   propre assez grand ; coût de 15–48 s par ajustement.
3. **Temps d'apprentissage** : l'anticipation de pivot rend compose 10 à 60×
   plus lent que l'élimination plate sur somme de produits et junta (jusqu'à
   1,4 s à 4096 lignes).
4. **Faux positifs à très petit TRAIN** : compose seul a accepté 2 modèles
   faux sur 10 à 32 lignes (rang + marge ≈ lignes). Le portfolio (holdout) et
   Tutor (holdout + 100 % TRAIN + examen DEV/TEST/TESTTEST) les rejettent.
5. Fonctions non factorisables autrement qu'en degré 2 (majorité) : compose
   ne fait pas mieux que l'ANF dense d2 ; pas de pivot affine de poids > 2.
6. Aucun essai physique RemoteOps n'a été lancé ; il reste séparé et soumis à
   admission. Rien ici ne mesure une capacité linguistique.

## 8. Plan d'action

1. Revue + CI verte de cette PR ; fusion seulement après revue.
2. Réunion avec ARITY-01 via `StructureLearner` + nœud `Lut` ; brancher son
   exécuteur à préfixes partagés sur `Net` et comparer latence à modèle égal.
3. Spectre plat (limite 1) : pivots affines de poids ≤ 4 guidés par
   l'élimination quadratique, ou dérivées par paires de lignes voisines quand
   le Tutor peut proposer des requêtes appariées.
4. Bruit (limite 2) : enveloppe robuste par vote de formes plutôt que RANSAC
   pur ; budget de temps par région.
5. Coût d'apprentissage (limite 3) : cache des éliminations par région,
   parallélisation de l'anticipation (les régions sont indépendantes).
6. Banc physique RemoteOps (Dell/Thor) des latences d'évaluation et du Tutor
   OFF/ON, sur admission explicite.

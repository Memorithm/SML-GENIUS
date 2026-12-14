# ABP-01W — décisions entre mots de 64 coordonnées

Session [ABP #1244](https://github.com/Memorithm/SML-GENIUS/issues/1244),
14 décembre 2026. Candidat de recherche entier, sans promotion du modèle.

Les résultats et empreintes ci-dessous décrivent la source historique intégrée
au commit `355bdcf7664d6a1242492c317256d6d784f9c3e2`. L'extension ultérieure
[ABP-01C](ABP01_CADENCE_FRONTIERS.md) fait évoluer ce moteur avec des groupes de
mots et fournit un nouveau rejeu ; les preuves W restent conservées telles quelles.

## Question et contrat

ABP-01 attend la fin d'un plan entier avant de rejeter des candidats. ABP-01W
conserve l'ordre des plans mais autorise une décision après chaque mot d'un plan
inférieur. Le MSB complet, qui porte le signe en complément à deux, est toujours
lu avant la première décision. L'ordre des mots est croissant et commun à tous
les candidats actifs.

Le contrat conserve INT/UINT 2/4/8, les échelles unitaires, les offsets nuls,
0 à 4 096 coordonnées et 1 à 256 candidats. La requête est entièrement connue et
peut utiliser un autre format entier. Tous les candidats ont le même format.
Le classement final est exact, par score décroissant puis indice croissant.
Les formes invalides sont rejetées avant toute sélection. Un vecteur vide a un
score nul connu : le chemin Word retourne directement les K premiers indices.

Le nouveau test `crates/sml-core/tests/abp01_word.rs` importe le fichier ABP-01
inchangé comme module de contrôle. Ses huit tests d'origine sont donc aussi
exécutés dans cette nouvelle cible ; cette répétition ne constitue pas huit
nouvelles catégories de couverture. Un contrôle instrumenté par plan compare
ses résultats et ses consultations au vrai sélecteur ABP-01. L'oracle scalaire
des nouveaux tests reste indépendant de leurs deux implémentations de bornes.

## Bornes et rejet

Pour chaque bloc b de 64 coordonnées au plus, la requête fournit

\[
P_b=\sum_{t\in b}\max(q_t,0),\qquad
N_b=\sum_{t\in b}\min(q_t,0).
\]

Après le MSB complet, chaque bloc possède m_b bits positifs encore inconnus.
Pour un score partiel S,

\[
L=S+\sum_b(2^{m_b}-1)N_b,\qquad
U=S+\sum_b(2^{m_b}-1)P_b.
\]

Lorsqu'un mot du plan j est lu, son nombre de bits inconnus passe de j+1 à j.
Les offsets communs des candidats actifs sont mis à jour avec

\[
\Delta L\gets\Delta L-2^jN_b,\qquad
\Delta U\gets\Delta U-2^jP_b.
\]

La contribution lue d appartient à [2^j N_b, 2^j P_b]. Ainsi L ne diminue pas
et U n'augmente pas. Le seuil T est la K-ième borne inférieure décroissante.
Un rejet exige strictement U < T ; les égalités sont conservées. Les scores
des survivants sont entièrement raffinés avant leur classement final.

## Pourquoi les consultations candidates ne peuvent pas augmenter

Le K-ième lower hypothétique de l'ensemble des candidats ne diminue pas lorsque
leurs bornes se resserrent. Un candidat déjà rejeté reste sous ce seuil à toute
frontière ultérieure. Sa borne inférieure ne peut donc plus contribuer au Top-K
des bornes inférieures ; son retrait ne change pas le seuil.

Pour une largeur non nulle, à chaque fin de plan et après rejet, Word et ABP-01
possèdent exactement les mêmes survivants. À l'intérieur du plan suivant,
Word peut éliminer certains de
ces candidats plus tôt. Il ne consulte que des sous-ensembles de ceux lus par
ABP-01 pendant ce plan. Il en résulte

\[
\mathrm{mots\ candidats}_{Word}\leq\mathrm{mots\ candidats}_{ABP01}.
\]

Cette preuve dépend du maintien de l'ordre des plans. Elle ne s'applique pas à
un ordonnancement qui finirait tous les bits d'un bloc avant les blocs suivants.
Elle concerne les mots candidats utilisés pour les scores, pas les métadonnées
ni le temps d'exécution. La partition uniforme d'ABP-01 produit toujours le même
intervalle ; le changement étudié est la fréquence des décisions.

## Protocole retenu avant les mesures

- Reprendre exactement le panneau ABP-01 : graine `0x4142503031000001`, formats
  2/4/8 signés et non signés, largeurs 0/1/63/64/65/127/128/129/4096,
  12 candidats et K égal à 1/3/12.
- Comparer chaque résultat aux scores scalaires et au véritable ABP-01 importé.
  Auditer les frontières réelles, les bornes, le seuil, les identités actives et
  les rejets. Vérifier la non-augmentation des mots candidats sur chaque cas.
- Ajouter signes et formats mixtes, familles concentrées, signal déplacé dans
  un mot tardif, permutations, égalités, requête nulle, K=N, entrées invalides et
  capacité maximale. Les contrôles de capacité restent bornés ; un oracle dense
  à chaque frontière n'est pas requis pour 256 candidats à 4 096 coordonnées.
- Contrôle positif analytique : UINT2, q=[3×64,1×64], A=[3×64,0×64],
  B=[0×64,3×64], K=1. Les scores exacts sont 576 et 192. La cadence Word doit
  consulter 7 mots contre 8 par plan.
- Contrôle négatif : avec 8 bits et 64 mots, des candidats indiscernables
  imposent 449 décisions Word contre 8 décisions par plan, sans économie de
  mots. Le coût des décisions doit rester visible dans les résultats.
- Rejeu autonome avec Rust 1.89.0, optimisation 1, un CPU autorisé, un thread,
  limite de 60 s et de 256 Mio d'espace virtuel pour les tests. La compilation
  est séparée. Les gates du workspace et la CI restent obligatoires avant fusion.

## Comptes logiques et limites d'interprétation

| Compteur | Définition |
|---|---|
| `candidate_words` | Mots candidats consultés pour calculer les scores |
| `and_popcounts` | Couples AND + POPCOUNT de scoring, query.bits par mot |
| `frontier_checks` | Décisions de sélection, chacune construisant un tableau de seuil |
| `threshold_values` | Somme des nombres de bornes inférieures inscrites dans ces tableaux |
| `threshold_comparisons` | Comparaisons entières appelées par le tri de seuil |
| `rejection_comparisons` | Prédicats de conservation U >= T réellement appelés |
| `ranking_comparisons` | Comparaisons de scores dans le classement final |
| `ranking_tie_comparisons` | Comparaisons d'indices supplémentaires en cas d'égalité |
| `query_setup_and_popcounts` | Couples AND + POPCOUNT de préparation des sommes de requête |
| `query_summary_bytes` | Contenu logique des couples (P_b,N_b) gardés par Word |
| `residual_products` | Produits utilisés pour initialiser/calculer ou affiner les offsets |
| `residual_updates` | Soustractions supplémentaires des offsets après lecture d'un mot |

Les octets candidats valent 8×candidate_words. Un tableau de seuil représente
8 octets par valeur, hors en-tête et arrondi de l'allocateur. Le candidat crée un
nouveau tableau par décision ; le cumul de ces tailles n'est pas un pic mémoire.
Les résumés Word occupent 16×ceil(width/64) octets logiques par sélection.
Le contrôle par plan ne conserve pas ces résumés par mot.

Les comparaisons de tri dépendent de l'algorithme de tri standard de la version
de Rust utilisée. Ces compteurs ne sont pas des nombres d'instructions CPU et
ne doivent pas être additionnés comme des coûts interchangeables. Le packing,
les autres additions, la gestion des vecteurs et les accès physiques ne sont
pas convertis en temps fictif. La représentation candidate complète reste
allouée. Une économie de mots n'établit donc pas une accélération nette.

Posit, échelles et normalisation QWL, softmax, activation ANF/SBG et qualité du
modèle demandent des contrats séparés. Les oracles et le protocole peuvent être
repris par les partenaires de qualification après validation dans leur domaine.

## Résultats

Le [protocole a été consigné avant le premier rejeu](https://github.com/Memorithm/SML-GENIUS/issues/1244#issuecomment-7696069733).
Le rejeu autonome final avec Rust 1.89.0 réussit les 14 tests, dont six nouveaux
et les huit du contrôle importé. Le harnais affiche 0,34 s, avec un CPU autorisé
pour le processus, un thread et les limites annoncées. Cette durée inclut les
oracles et ne constitue pas un benchmark des sélecteurs.

Les nouveaux essais couvrent les 162 sélections du panneau, 32 768 sélections
exhaustives à deux coordonnées réparties sur deux mots et 324 sélections de
formats mixtes. Les témoins concentrés/tardifs, les permutations, les égalités,
les queues, les entrées invalides et la capacité 256×4096 sont également vérifiés.
Aucun écart de classement, de borne ou de comptage n'a été observé. Les survivants
après chaque plan complet sont identiques pour les vecteurs non vides.

| Mesure sur les 162 sélections | Contrôle par plan | Word |
|---|---:|---:|
| Mots candidats | 73 370 | 71 637 |
| Octets candidats | 586 960 | 573 096 |
| Couples AND + POPCOUNT de scoring | 434 656 | 423 248 |
| Décisions | 756 | 5 160 |
| Valeurs des tableaux de seuil, cumul | 7 885 | 56 949 |
| Comparaisons de seuil | 23 072 | 201 183 |
| Prédicats de conservation | 7 885 | 56 949 |
| Produits des offsets | 1 512 | 10 320 |
| Soustractions supplémentaires des offsets | 0 | 10 032 |
| AND + POPCOUNT de préparation de requête | 12 768 | 12 768 |

Word évite 13 864 octets candidats, soit 2,36 % supplémentaires par rapport à
ABP-01. Par rapport aux 612 864 octets du parcours exhaustif, sa réduction est
de 6,49 %. Il effectue 2,62 % de couples AND + POPCOUNT de scoring en moins que
le contrôle par plan. En parallèle, il multiplie les comparaisons de seuil par
8,72 et produit 392 512 octets supplémentaires de valeurs de seuil cumulées.
Ces deux catégories d'octets ne représentent pas le même événement mémoire.

À 4 096 coordonnées, Word consulte 493 192 octets candidats contre 504 320,
soit 2,21 % de moins que le contrôle. Les comparaisons de seuil passent de
3 541 à 172 867, un facteur 48,82. Les résumés par mot représentent jusqu'à
1 024 octets logiques supplémentaires par sélection. Ce panneau n'apporte donc
aucune preuve d'accélération nette.

Le témoin UINT2 construit consulte bien 7 mots contre 8. Déplacer le signal
discriminant dans le dernier mot annule ce gain : les deux cadences lisent 8
mots. Les cas K=N lisent l'intégralité des mots. Les requêtes nulles et les
candidats égaux non vides conservent aussi toutes les consultations.

Le classement final compte 2 314 comparaisons de scores et 276 comparaisons
d'indices par plan, contre 2 116 et 78 pour Word. Les deux économies de 198
proviennent exclusivement du retour direct à largeur nulle. Pour les vecteurs
non vides, les coûts du classement final sont identiques.

Quatre copies altérées, compilables, sont rejetées par le test ciblé
`qualification::frozen_panel_every_frontier_and_control_cost` : signe erroné
de l'offset haut, signe erroné de l'offset bas, suppression erronée d'une égalité
et faux compteur de mots. Les erreurs sont introduites uniquement dans des
copies de qualification ; le contrôle ABP-01 conserve son SHA-256 initial.

Les [données structurées](evidence/ABP01W-results.json) contiennent les compteurs
par largeur et par K, les empreintes des trois sources et les résultats des
mutations. Le [journal complet](evidence/ABP01W-replay.txt) a le SHA-256
`c53ec07e8076735e5d42790e91f54c90a18577fba1d1288d22bcbfd67866e6cd`.

Le candidat qualifie une réduction des consultations avec un surcoût de
décision observé. Il reste un banc de recherche. Une éventuelle cadence moins
fréquente devra conserver les fins de plans, compter ses propres décisions et
faire l'objet d'une comparaison prospective ; aucun gain net n'est présumé.

## Reproduction

Depuis la racine du dépôt avec Rust 1.89.0 :

```bash
cargo test --locked -p sml-core --test abp01_word -- --test-threads=1 --nocapture
```

La compilation directe utilise les trois fichiers Rust du candidat, de son
support et de la référence ABP-01. Pour reproduire les limites Linux :

```bash
(
  set -euo pipefail
  ABP_WORD_BIN=$(mktemp /tmp/abp01w-tests.XXXXXX)
  trap 'rm -f -- "$ABP_WORD_BIN"' EXIT
  ABP_WORD_CPU=$(awk '/^Cpus_allowed_list:/ { split($2, a, /[,-]/); print a[1] }' /proc/self/status)
  rustc --edition 2021 -D warnings --test -C opt-level=1 \
    crates/sml-core/tests/abp01_word.rs -o "$ABP_WORD_BIN"
  ulimit -v 262144
  taskset -c "$ABP_WORD_CPU" timeout --kill-after=5s 60s \
    "$ABP_WORD_BIN" --test-threads=1 --nocapture
)
```

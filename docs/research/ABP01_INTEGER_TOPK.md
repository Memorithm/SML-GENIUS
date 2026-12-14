# ABP-01 — sélection entière exacte par plans booléens

Note de recherche du 14 décembre 2026. Session [#1244](https://github.com/Memorithm/SML-GENIUS/issues/1244).

## Objet

Le fichier `crates/sml-core/tests/abp01.rs` est un test d’intégration autonome.
Cargo le découvre automatiquement dans les tests de `sml-core`. Il se compile
aussi directement avec Rust 1.89.0 et ne dépend d’aucune bibliothèque externe.
Il évalue une sélection Top-K entière par lecture progressive des plans de bits.
Il ne raccorde aucun nouveau mécanisme au routage du modèle.

Le contrat couvre les codes INT et UINT de 2, 4 et 8 bits, des vecteurs de
0 à 4 096 coordonnées et de 1 à 256 candidats. Tous les candidats ont le même
format. La requête peut avoir un autre format entier. Les échelles sont unitaires
et les décalages nuls. Les sommes utilisent `i64`. La valeur absolue d’un produit
scalaire est majorée par 4 096 × 255² = 266 342 400.

## Certificat de rejet

La requête est entièrement connue et les plans candidats sont lus du plus
significatif au moins significatif. Après le plan j, chaque coordonnée candidate
est son préfixe pondéré plus un entier compris entre 0 et 2^j − 1. Cette propriété
vaut en complément à deux lorsque le plan de signe a déjà été lu.

Si S est le score partiel, P la somme des coordonnées positives de la requête et
N la somme de ses coordonnées négatives, le score exact appartient à

\[
[L,U]=[S+(2^j-1)N,\ S+(2^j-1)P].
\]

On retire uniquement les candidats dont U est strictement inférieur à la K-ième
borne inférieure dans l’ordre décroissant. Au moins K autres candidats ont alors
un score exact strictement supérieur. Les égalités sont conservées. Les scores
des survivants sont raffinés jusqu’au dernier bit, puis ordonnés par score
décroissant et indice d’origine croissant.

L’observateur de test examine les décisions réellement prises par ce même
sélecteur. Une référence dense indépendante complète les bits inconnus à zéro
et à un et calcule les deux produits extrêmes pour chaque coordonnée. Elle
vérifie les bornes, le seuil, les identités actives avant chaque élimination,
les effectifs survivants après chaque étape et le Top-K final. À chaque étape,
les survivants prédits par la référence contiennent les indices du Top-K exhaustif.

## Essais reproductibles

La graine du panneau vectoriel est `0x4142503031000001`. Les six formats sont
croisés avec les longueurs 0, 1, 63, 64, 65, 127, 128, 129 et 4 096. Chaque
panneau a 12 candidats et utilise K égal à 1, 3 et 12.

| Contrôle | Couverture |
|---|---:|
| Couples scalaires exhaustifs | 131 616 |
| Bornes de préfixe scalaires | 1 050 688 |
| Panneaux vectoriels | 54 |
| Produits scalaires vectoriels | 648 |
| Sélections du panneau | 162 |
| Sélections exhaustives supplémentaires à 2 bits | 3 072 |
| Tests Rust | 8 |

Les tests couvrent aussi les queues de mots, les formats invalides, les bornes de
capacité, le produit maximal, les signes distincts, les candidats identiques et
les égalités révélées uniquement au dernier bit. Les tests de rejet comparent
les indices et les scores à un oracle dense.

## Comptes logiques

| Mesure | Progressif | Exhaustif | Réduction |
|---|---:|---:|---:|
| Visites de plans candidats | 7 885 | 9 072 | 13,08 % |
| Octets logiques candidats | 586 960 | 612 864 | 4,23 % |
| Couples AND + POPCOUNT sur u64 | 434 656 | 459 648 | 5,44 % |
| Octets candidats à 4 096 coordonnées | 504 320 | 516 096 | 2,28 % |

Sur les 162 sélections, 101 lisent tous les plans. Ce total comprend les 54 cas
K = 12. Sur les 18 sélections à 4 096 coordonnées, 14 lisent tous les plans.
Le témoin très séparé utilise 23 plans sur 128 et le témoin identique 128 sur 128.

Un plan de longueur d représente `8 × ceil(d / 64)` octets candidats et
`bits_requête × ceil(d / 64)` couples AND + POPCOUNT. Une visite d’un vecteur
vide compte pour zéro octet. Les pourcentages utilisent le parcours exhaustif
de ce banc comme dénominateur. Les longueurs visent notamment les limites des
mots et ne décrivent aucune distribution de données du modèle.

Le calcul exclut les coûts de préparation, le tri, la requête, les métadonnées
et les accès physiques au cache ou à la DRAM. La représentation complète reste
allouée. Ces chiffres ne mesurent aucune réduction de mémoire allouée ou de
temps d’exécution.

## Statut de qualification

La [qualification locale initiale](https://github.com/Memorithm/SML-GENIUS/issues/1244#issuecomment-7683117987)
a exécuté Rust 1.89.0 sur x86_64, avec un CPU autorisé pour le processus de test,
un thread de test, une échéance de 60 s et un plafond de 256 Mio d’espace virtuel
pour le binaire, compilation exclue. Les huit tests, rustfmt et Clippy ont réussi.
Les cinq copies comportant chacune une erreur volontaire ont été rejetées par
les tests.

Le [retour de Tarek](https://github.com/Memorithm/SML-GENIUS/issues/1244#issuecomment-7692855056)
confirme une seconde compilation avec Rust 1.89.0, les huit réussites, les
treize lignes de compteurs identiques et le marqueur de fin. Le harnais affiche
0,07 s pour l’ensemble des tests. La commande applique les mêmes limites de
temps et d’espace virtuel. Elle n’affiche ni architecture ni pic mémoire.

Le source reproduit a le SHA-256
`e19f6d6abf26dbfbb1735163ad20d70aae732582ad753d042e188e27d8c2d40a`.
Son [commit de préparation](https://github.com/Memorithm/SML-GENIUS/commit/6ad49fd6eeb595617a7760e1fe46babbcecdfaa7)
sert de provenance. Le source est conservé à l’identique pour cette intégration.
La validation de la PR doit porter sur l’ensemble du workspace et sur son SHA
avant fusion, conformément à `AGENTS.md` et `CONTRIBUTING.md`.

## Reproduction

Depuis la racine du dépôt avec Rust 1.89.0, exécuter le test Cargo avec

```bash
cargo test --locked -p sml-core --test abp01 -- --test-threads=1 --nocapture
```

Le test autonome peut être exécuté avec

```bash
(
  set -euo pipefail
  ABP_BIN=$(mktemp /tmp/abp01-tests.XXXXXX)
  trap 'rm -f -- "$ABP_BIN"' EXIT
  rustc --edition 2021 -D warnings --test -C opt-level=1 \
    crates/sml-core/tests/abp01.rs -o "$ABP_BIN"
  ulimit -v 262144
  timeout --kill-after=5s 60s "$ABP_BIN" --test-threads=1 --nocapture
)
```

## Limites et question suivante

La qualification concerne les entiers du contrat. Posit, NaR, échelles et
décalages externes, activation native ANF/SBG, performance matérielle et qualité
d’un modèle entraîné restent à étudier séparément.

Une simple partition en blocs à profondeur de lecture uniforme n’améliore pas
les bornes. Pour chaque bloc b, calculer S_b, N_b et P_b puis additionner les
intervalles donne exactement les L et U ci-dessus, car S, N et P sont additifs.
Les extrêmes sont déjà atteignables avec les bits encore inconnus.

Une extension à examiner consiste à autoriser une décision entre deux lectures
de mots. Dans le cas signé, le plan de signe est préalablement lu dans chaque bloc.
Le nombre m_b
de bits de poids faible consécutifs encore inconnus peut alors varier entre
les blocs, avec

\[
L=S+\sum_b(2^{m_b}-1)N_b,\qquad
U=S+\sum_b(2^{m_b}-1)P_b.
\]

Cette extension impose de compter les contrôles de seuil et leurs tris
supplémentaires. Elle n’est pas implémentée dans ce candidat. L’exactitude du
Top-K et un gain net doivent être vérifiés avant de l’utiliser dans le modèle.

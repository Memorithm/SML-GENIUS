# Note sur les ablations

L’ablation historique `blind` coupe les bits 8 et 9 du contexte, soit les deux
traits de la prémisse classée première. Le détecteur des domaines ℕ, ℤ, ℝ, ℚ
lit encore le texte des déclarations. Le contrôle complémentaire `conclusion`,
ajouté après relecture du code pendant le calcul du plafond et avant toute
comparaison des politiques, calcule **tous** ses traits sur le but après le
séparateur de niveau zéro. Il réapprend ses portes sur les mêmes lignes TRAIN.
Il participe à la recherche du meilleur témoin au même titre que les autres.
La grammaire, le candidat, les verdicts et les budgets restent inchangés.
Lean reçoit toujours l’énoncé entier.

Les tableaux distinguent le critère sur les succès certifiés du critère plus
strict qui exige aussi des verdicts complets. Une incertitude sur un énoncé
non résolu ne peut jamais fonder une promotion, même en cas de gain apparent.

## Localiser la collision

Dans [le routeur accepté](https://github.com/Memorithm/SML-GENIUS/blob/361f0bb4161e3bf79fefb08903ab64a4213ef507/crates/sml-tutor/src/langlands/routing.rs),
`address(s,a) = (s << 6) | (1 << a)`. L’entrée est injective. Les bits 0 à 5
codent respectivement assumption, omega, ring, linarith, nlinarith et simp_all.
Les dix autres bits décrivent la forme du problème et la première prémisse
retrouvée. Le filtrage de propositions n’est pas une procédure de preuve.

Le premier endroit où l’identité devient irrécupérable est la liste des
produits retenus par [la sélection gloutonne de Gates](https://github.com/Memorithm/SML-GENIUS/blob/361f0bb4161e3bf79fefb08903ab64a4213ef507/crates/sml-tutor/src/langlands/gates.rs).
Sur 136 candidats, la perte de prédiction du succès après retrait de chaque
observation ne garantit aucune séparation entre actions. L’ancien modèle retient
`[1088, 1040, 2112, 1032, 66, 32768, 576, 16384]`. Seuls trois masques
dépendent de l’action.

| Masque | Produit actif |
|---:|---|
| 1040 | ordre du but × nlinarith |
| 1032 | ordre du but × linarith |
| 66 | présence de ℕ ou Nat × omega |

Les bits 0, 2 et 5 n’apparaissent jamais. La projection SBG matérialise les
mêmes huit valeurs pour les trois actions dans chaque contexte. Le lecteur
compilé reproduit fidèlement le score commun. L’ordre de la grammaire place
assumption en tête de ce groupe en cas d’égalité.

Selon les deux indicateurs « ordre du but » et « présence de ℕ ou Nat »,
0, 1, 2 ou 3 actions peuvent être distinguées du groupe commun. Chacune
des quatre situations compte 256 signatures, car huit autres bits sont libres.
On obtient 256 × (15 + 10 + 6 + 3) = 8 704 paires confondues sur
1 024 × 15 = 15 360. Il s’agit d’un dénombrement d’adresses et non d’une
fréquence empirique des problèmes DEV.

## Conserver l’identité dans le même octet

Le [nouveau routeur](../../../crates/sml-tutor/src/langlands/routing04.rs)
rejette les signatures hors domaine ou dépourvues d’une action unique.
Trois bits sont nécessaires et suffisants pour six identités. Avec les entrées
à un seul bit actif, les trois sorties ANF sont les XOR des bits d’indice
{1, 3, 5}, {2, 3} et {4, 5}. Les cinq autres bits sont réservés au contexte.
L’adresse finale est `(contexte_projeté << 3) | action`.

Compose évalue les dix variables de contexte et les 45 produits de deux
variables distinctes. Tutor minimise la somme des pertes en microbits
avec retrait d’une ligne, séparément par racine d’action, en conservant
un seul ensemble de portes commun. Il s’arrête si aucun nouveau partage
n’améliore la perte. Les six arbres de préfixes ne mélangent jamais les
actions lors du repli vers une racine. Le repli sans contexte est testé.

- La banque SBG à densité bornée est comparée à l’évaluateur ANF scalaire
  sur 65 536 entrées. Le code de l’action et l’indépendance des bits de
  contexte sont vérifiés sur les 6 144 entrées valides. Deux actions distinctes
  ne partagent plus d’adresse, même dans deux contextes différents.
- À largeur maximale inchangée, 6 × 32 = 192 adresses valides, contre une
  limite antérieure de 256. Au plus 6 × 63 = 378 nœuds, contre 511.
  Des contextes peuvent partager une projection. Des adresses distinctes
  peuvent aussi avoir des scores égaux.
- Le lecteur compilé [#1426](https://github.com/Memorithm/SML-GENIUS/pull/1426)
  doit donner les mêmes bits de probabilité que le lecteur de référence.
  Neuf passages alternés par méthode portent sur les 6 144 mêmes requêtes.
  Les médianes excluent apprentissage, construction SBG, parsing et Lean.

## Ce que les portes ont appris

Les masques `[1088, 2112, 384, 64, 8256]` correspondent à Nat × ordre,
Nat × produit ou puissance, entier × réel ou rationnel, Nat, et Nat ×
connecteur logique. Les tests de domaine sont des indicateurs de présence
textuelle. Aucun des cinq masques n’emploie les bits 14 et 15. Les deux
premiers choix sont donc identiques à ceux de `blind` sur 1 024 signatures.
Ce résultat concerne ces traits et ce TRAIN. Il ne permet pas de conclure
que les hypothèses sont inutiles pour démontrer les théorèmes.

Le premier choix passe de 416 assumption, 224 omega, 128 linarith et
256 nlinarith dans l’ancien routeur à 640 omega, 256 nlinarith et
128 simp_all. Cette distribution sur les signatures ne mesure pas pass@1.

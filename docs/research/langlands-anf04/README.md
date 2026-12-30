# LANGLANDS-ANF-04 | Correction du routage mathématique

**Décision du 30 décembre 2026 — corriger l’alias dans l’expérience, rejeter la promotion du sélecteur.**
La sélection apprise perd dix preuves acquises par la meilleure référence au
premier essai et cinq à deux essais libres. Aucune modification du modèle
en production, de son routage par défaut ou de ses poids. Aucune qualification
officielle. Ces mesures portent exclusivement sur DEV.

Base [SML-GENIUS #1427, 361f0bb](https://github.com/Memorithm/SML-GENIUS/commit/361f0bb4161e3bf79fefb08903ab64a4213ef507).
Voir le [protocole](protocol.md), la [dérivation des collisions et les ablations](notes.md),
les [commandes de reproduction](reproduction.md), les [mesures Rust](metrics.json), les [gains et pertes par identifiant Valid](paired.json)
et les reçus Lean [gln](gln.json) et [Valid](valid.json).

## Couverture avant comparaison

Chaque action commence par `norm_num at * <;>`. L’oracle est la réunion des
succès des six actions. Ce plafond suppose de connaître le bon choix pour
chaque problème. Il ne prédit pas la réussite d’un routeur réel.

| DEV | assumption | omega | ring | linarith | nlinarith | simp_all | Réunion vérifiée | Borne haute |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| gln inédit, 24 | 0 | 0 | 0 | 0 | 0 | 0 | **0** | 0 |
| miniF2F Valid, 244 | 23 | 37 | 29 | 34 | 37 | 25 | **56** | 57 |

Les 24 déclarations gln ont été élaborées sans variables implicites automatiques,
avant les 144 tentatives. Chaque fichier est distinct et absent des 150 fichiers
du préfixe de découverte de 160 déclarations. Aucun des 34 originaux admissibles
pour la trace ne se trouve hors de ce préfixe. Cette petite sélection déterministe
ne représente pas tout gln. **La grammaire y bloque tout progrès**, quel que
soit le classement. Un échec tactique ne réfute pas un théorème.

Valid est une réplication sur le DEV déjà utilisé dans #1427. Sur 1 464 couples,
185 preuves certifiées portent sur 56 énoncés distincts. Il y a 23 énoncés résolus
par les six actions, 3 par trois, 8 par deux et 22 par une seule. Les 6 erreurs
de l’oracle concernent toutes `mathd_numbertheory_543`. La cause précise reste
indéterminée. Il reste dans les 244 avec zéro crédit. Le plafond certifié vaut
22,95 %, au plus 23,36 % si ce seul énoncé s’avérait accessible. Les 15 paires
constantes sont recensées à titre descriptif. La paire prédéfinie nlinarith,
omega en résout 49 et laisse donc sept succès certifiés accessibles à un
choix dépendant du contexte.

## Résultats à budget identique

Les dix bras ont **0/24** à chacun des trois budgets ou modes sur gln.
Voici les résultats sur les **244** énoncés de réplication. Un essai compte
une composition complète. À deux essais, arrêt au premier succès. La colonne
ancrée reproduit la règle #1427, nlinarith puis premier choix, ou omega si
le premier choix était nlinarith. Les deux choix libres sont distincts.

| Politique | pass@1 | Deux ancrés | Deux libres |
|---|---:|---:|---:|
| Constante nlinarith, omega | 37 | 49 | 49 |
| #1427 portes fixes | 37 | 49 | 38 |
| #1427 linéaire | 35 | 47 | 43 |
| #1427 sans traits de la prémisse | 35 | 47 | 37 |
| #1427 apprise | 35 | 47 | 37 |
| ANF-04 portes fixes | **45** | **49** | 48 |
| ANF-04 linéaire | 37 | **49** | 49 |
| ANF-04 sans traits de la prémisse | 37 | **49** | 49 |
| ANF-04 conclusion seule | 37 | 48 | **52** |
| **ANF-04 apprise** | **37** | **49** | **49** |

Les portes fixes de la nouvelle architecture gardent les cinq premiers bits
de contexte. Leur lecture des succès reste apprise sur TRAIN. La référence
constante ne dépend d’aucun trait. Les deux ne sont donc pas interchangeables.

| Comparaison appariée du candidat | Preuves du candidat | Meilleur témoin | Gagnées | Perdues | Solde |
|---|---:|---:|---:|---:|---:|
| Un essai | 37 (15,16 %) | 45 (18,44 %) | 2 | 10 | −8 |
| Deux ancrés | 49 (20,08 %) | 49 (20,08 %) | 0 | 0 | 0 |
| Deux libres | 49 (20,08 %) | 52 (21,31 %) | 2 | 5 | −3 |

Face à la politique apprise de #1427, ANF-04 gagne respectivement 2, 2 et
12 preuves, sans perte. Ce comparateur historique est insuffisant.
À un essai, le candidat choisit omega 221 fois, nlinarith 15 fois et simp_all
8 fois. Il conserve les mêmes deux premiers choix que l’ablation des deux
traits de prémisse sur 1 024 contextes. À deux essais ancrés, il retrouve
exactement les mêmes succès que chacun des cinq meilleurs témoins. Aucun
des trois modes ne démontre de gain strict sans régression. L’incident
sur un unique énoncé ne peut pas renverser les déficits de huit ou trois.

Les deux gains à un essai face aux portes fixes concernent
`mathd_numbertheory_198` et `mathd_numbertheory_236`. Les dix pertes incluent
huit exercices mathd_algebra. Le fichier des identifiants a été contrôlé
par différence d’ensembles sur les scripts vérifiés de chaque politique.
Les meilleures valeurs de chaque colonne sont des diagnostics. Aucun assemblage
a posteriori, aucune sélection sur TEST ou MATH-500 et aucun élargissement de
TRAIN. L’expérience est close avec un résultat négatif sur la promotion.
La comparaison suggère deux problèmes distincts à soumettre à Iris, la faible
couverture des actions sur gln et le choix des portes sur Valid.

## Contrôles et coûts

- Tutor apprend exclusivement sur les 39 groupes du TRAIN autorisé ANF-03
  comportant un succès, soit 234 labels d’action dont 116 positifs, et
  379 observations de prémisses dont 135 inutilisées. Ce filtrage TRAIN
  ne permet pas d’apprendre quand toutes les tactiques échouent. Aucune
  exclusion sur DEV. La sélection des portes optimise une perte de prédiction
  binaire par ligne et ne garantit pas la conservation des preuves à rang 1.
- La politique #1427 est reproduite à l’octet près, y compris les 4 096 premiers
  choix des quatre bras ajustés. La nouvelle politique est figée avant la
  comparaison. Sur 15 360 paires d’actions à contexte identique, la projection
  passe de 8 704 collisions à zéro, dans le même octet. La vérification
  porte sur les adresses. L’égalité de deux scores reste possible.
- Oracle local Lean 4.24.0, un processus à la fois, un fil, 1 000 000 de
  battements, 30 s par essai isolé, paramètre mémoire 8 192 Mio. Le filtrage
  par lots ne valide aucune preuve. Chaque succès requiert un rejeu isolé
  sans erreur ni `sorry`, avec contrôle des axiomes transitifs limités à
  `propext`, `Quot.sound` et `Classical.choice`. Contrôles positif et négatif
  au début et à la fin. Les 757 couples Valid réutilisés comprennent 98
  succès isolés antérieurs. Les 707 vérifications supplémentaires apportent
  87 succès isolés. Les reçus sont communs aux bras. Temps d’oracle cumulés
  sur gln et Valid, contrôles inclus, respectivement 239,10 et 1 697,02 s,
  pics RSS enfants de 5 451 788 et 5 566 432 Kio. Les sept anciens flux
  complets avaient coûté 1 697,92 s, hors coût incrémental. Ni installation
  ni élaboration préalable des en-têtes dans les temps d’oracle.
- Sur la machine locale Linux x86-64, Rust 1.89.0, profil dev optimisé niveau 1,
  l’ajustement des neuf bras entraînés et les contrôles prennent 930,606 ms
  pour un pic RSS de 2 656 Kio. Le fichier multi-bras fait 68 633 octets.
  La comparaison de tous les bras avec lecture et validation des matrices prend
  12,857 ms sur gln et 36,134 ms sur Valid. Les nombres d’essais consommés
  par le candidat sur Valid sont 244, 451 et 451. Les temps de comparaison
  excluent les appels Lean. Les coûts muraux par bras ne sont pas estimés à
  partir des appels mutualisés.
- Pour le routeur d’action appris, la table de routage passe de 65 536 à 6 144
  octets et les nœuds compilés de 2 048 à 2 400 octets. Ces tailles excluent
  le lecteur de référence et les allocations temporaires. Sur 6 144 requêtes
  ANF-04, le lecteur compilé prend 141 469 ns contre 877 572 ns pour la
  référence exacte, soit 6,20× sur cette lecture. L’ancien lecteur compilé
  prend 90 783 ns. Le nouveau routage est donc plus lent que l’ancien sur
  cette mesure. Aucun gain de raisonnement n’est attribué à #1426.

## Raccord et retour arrière

L’entrée optionnelle est `sml_tutor::langlands::routing04::fit` puis
`Policy::choices`, utilisée par l’exemple Rust `langlands_anf04`.
Le bras `learned03` conserve le chemin de référence. Le bras `learned` active
la projection corrigée. Le routeur historique `langlands::routing::fit`
reste disponible. Ne pas activer ce candidat en production. Pour retirer
l’expérience, revenir à l’exemple `langlands_anf03` au commit de base, sans
migration de données ni de poids.

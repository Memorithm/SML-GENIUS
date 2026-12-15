# ABP-02-P5 — protocole prospectif : deltas par décalages signés

Date : 15 décembre 2026, Europe/Paris. Suite demandée par « Continue ».
Base : `a686e6ce146da49822cf64a6ceb87c131754f31e`, intégration de P4 (#1272).
Feuille de route hors main lue : blob `9caecf798e05e12ca27de580724577bf4c1336bf`.

Ce protocole est enregistré dans le suivi #1244 avant la première capture P5.
Les sources et leur SHA256 sont figés avant cette capture. Tout incident ou
changement ultérieur exige un addendum et la conservation de l'essai initial.

## 1. Question et contrat

P5 étudie le remplacement de chaque produit requête × delta par une somme
exacte de décalages signés. Trois bras sont mesurés dans les mêmes processus :
A=`compact_branch` (P4), B=`shift_branch` (P5), C=`dense` (P2). Le bras A
conserve la même mise à jour conditionnelle d'une seule borne que B. Cette
comparaison ne sélectionne aucun aiguillage adaptatif à partir des sous-groupes
observés dans P4. Les anciennes durées ne servent pas de contrôles actuels.

Contrat conservé : Posit8/2022, es=2 ; L=0..4096, N=1..256, K=1..N ; NaR et
padding invalides rejetés à l'ingestion ; scores exacts i128 de facteur 2^-48,
ordre décroissant de score puis croissant d'indice. Décodage de la requête,
ordre des plans, seuils et rejet strict `borne_haute < seuil` restent ceux de
P3/P4. Le dense conserve son décodage, ses produits et son classement exacts.

Les corps historiques P1/P2/P3/P4 sont conservés. Trois fichiers P4 reçoivent
uniquement un module enfant et, pour le harnais, un commentaire ; leurs préfixes
historiques sont vérifiés octet pour octet. Corpus, oracle signé et contrôle
dense sont réutilisés. Les manifestes des scripts P2/P3/P4 comprennent les
nouveaux descendants compilés. Les preuves historiques restent liées à leurs
commits ; le rejeu de la campagne P4 utilise son commit d'intégration.

P5 est une cible privée de recherche. Aucun raccord au modèle, débit 25B,
qualité d'attention, consommation énergétique ou déploiement n'est évalué.
La capture est locale ; toute opération distante Memorithm relève de RemoteOps.

## 2. Décomposition et représentation

L'[analyse arithmétique préparatoire](https://github.com/Memorithm/SML-GENIUS/issues/1244#issuecomment-7718904068),
enregistrée le 15 décembre 2026 à 00:37:03 UTC, énumère les complétions de
l'oracle indépendant des champs signés. Les 509 arêtes finies ont les poids
minimaux suivants en puissances de deux à coefficients +1 ou -1 :

| Nombre de termes | Nombre d'arêtes |
|---:|---:|
| 0 | 1 |
| 1 | 401 |
| 2 | 87 |
| 3 | 15 |
| 4 | 5 |

Il existe 166 deltas distincts ; l'exposant maximal est 48. La forme binaire
signée sans chiffres non nuls adjacents (NAF) est reconstruite exactement. Son
poids est confronté séparément à la récurrence optimale
`w(0)=0`, `w(1)=1`, `w(2m)=w(m)` et
`w(2m+1)=1+min(w(m),w(m+1))`. Trois termes ne suffisent pas pour cinq arêtes.
Ce résultat arithmétique n'est pas une mesure de vitesse.

Chaque descripteur P5 occupe un u32 : quatre champs de sept bits, chacun avec
six bits d'exposant et un bit de signe, puis trois bits de nombre de termes.
Le bit 31 réservé marque l'arête vide. Le nombre de termes est compris entre
zéro et quatre, les exposants entre zéro et 48, dans l'ordre croissant NAF.
La valeur entièrement nulle encode l'arête finie inchangée vers 0x81 au
huitième plan ; le marqueur vide encode NaR 0x80 et reste distinct.
L'entrée racine n'est pas une arête et `step(0, ...)` est refusé.

`ShiftTable` contient 511 descripteurs et un rayon i64. Son constructeur
repart directement de PrefixTable, valide racine, inclusion et extrémité
commune parent/enfant, puis calcule chaque NAF en vérifiant les limites du
nombre de termes et des exposants. Il ne convertit pas
une CompactTable préparée gratuitement. Cette construction est entièrement
comprise dans les scénarios lifecycle. La table d'intervalles temporaire est
détruite avant le retour du constructeur. Les tailles ABI réelles des tables,
structures de coût et enum de sorties sont enregistrées par `size_of`.

## 3. Arithmétique et coûts logiques

La racine reste `[-B,B]`, avec `B=(somme_i |q_i|)<<48`. Chaque étape consulte
son descripteur, saute `q_i=0` en priorité puis le delta nul. Pour les autres
coordonnées, le noyau élargit q en i128 avant chaque décalage. Il additionne
ou soustrait les termes pour reconstruire l'ajustement complet, puis ajoute
cet ajustement à la borne basse s'il est positif, à la borne haute sinon.
Appliquer chaque terme séparément à une borne choisie par son propre signe
ne préserverait pas ce contrat.

Avec `|q|<=2^48`, `e<=48` et au plus quatre termes, chaque terme a un module
au plus `2^96`, et toute somme partielle est bornée par `2^98`. La borne
racine ne dépasse pas `2^108`. Ces bornes garantissent la capacité i128 sur
le domaine admis. La qualification vérifie en plus toutes les 255×509 paires
finies et les cas extrêmes, sans utiliser `checked_shl` seul comme détection
de débordement : ce dernier vérifie la distance de décalage, pas tous les bits
de valeur perdus.

Soit A le nombre d'ajustements non nuls effectivement exécutés et T le nombre
total de termes de leurs descripteurs. Le constructeur est distinct de ces
compteurs de sélection. Le noyau P5 compte :

| Opération logique | Compte P5 |
|---|---:|
| Produits généraux de borne | 0 |
| Additions de borne | A |
| Termes de descripteur | T |
| Décalages de descripteur | A+T |
| AND de descripteur | A+2T |
| Décalages de q en i128 | T |
| Additions + soustractions de termes | T |

La lecture du nombre de termes exécute un décalage et un AND. Chaque terme
exécute deux AND et un décalage d'avancement de sept bits, y compris le dernier.
Le premier terme est combiné avec zéro et compte comme une addition ou une
soustraction. La visite des plans, le décodage, les consultations, les sauts,
seuils, rejets et classements conservent leurs définitions P3/P4.
Pour L=0, aucune arithmétique de borne n'est exécutée.

Les compteurs sont des opérations logiques des sources, pas des instructions
machine, accès DRAM, mesures d'énergie ou allocations physiques. B/A compare
deux implémentations instrumentées : stockage, décomposition, constructeur,
parcours des termes et structure de coût diffèrent. Aucune soustraction de
médianes ne permet d'isoler le coût causal d'une multiplication.

## 4. Qualification préalable

- Chaque descripteur fini est décodé et confronté aux complétions indépendantes ;
  vide, zéro, représentation, ordre et poids minimal sont distingués.
- Les 129 795 paires requête/arête finies sont comparées à des produits i128
  indépendants, avec signes et intermédiaires extrêmes.
- Chaque état avant/après rejet, seuil, ensemble retenu et classement est
  comparé à P4 conditionnel et aux complétions indépendantes. Les contrôles
  P1/P3/dense demeurent présents dans la qualification réemployée.
- Banque fixe des 255 codes finis et 255 requêtes, K=1,3,255 : 765 configurations
  par mode Full/Pruned. Les 54 configurations des panneaux figés couvrent neuf
  largeurs et trois K dans les deux modes. Ce n'est pas l'énumération de toutes
  les banques possibles.
- Signes, zéros, annulation, égalités et permutations, queues de mots et dernière
  coordonnée, admission par codes/mots, erreurs de forme/K/NaR/padding et domaine
  maximal N=256/L=4096 jusqu'aux scores +/-2^108 sont exercés.
- Le harnais est testé sans horloge : calendrier, positions, ordre relatif et
  adjacences dans les triplets, schémas/indices, cellules/scénarios/bras,
  sorties manquantes, mauvais bras, oracle manquant, dernier score corrompu et
  compteurs des requêtes R16.

Quatre mutations temporaires sont prévues, uniquement dans des copies :
(1) soustraction d'un terme négatif remplacée par une addition ; (2) nombre
de termes limité à trois dans l'auxiliaire, sans modifier l'inspection des
descripteurs ; (3) arête finie nulle 0x81 remplacée par le descripteur de 1 ;
(4) arête vide NaR remplacée par zéro. Chacune doit compiler puis être détectée
par la qualification P5. Substitutions, empreintes et diagnostics sont
conservés, y compris un éventuel contrôle qui ne détecterait pas sa mutation.

## 5. Corpus et scénarios fixés

Corpus P2 inchangé : graines `0x4142503032000001` et `0x4142503032000002`,
LCG u64 modulaire `s=s*6364136223846793005+1`, octet de poids fort, nouveau tirage
pour NaR 0x80. Générer chaque panneau dans l'ordre des largeurs
0,1,63,64,65,127,128,129,4096, requête puis 12 candidats, avant de retenir
64,129,4096. N=12, K=1,3,12 : 18 cellules.

R16 garde q0 historique et quinze requêtes supplémentaires, avec le même LCG
initialisé par `seed XOR 0x5032000000000000 XOR L`, indépendamment de K.
La génération et les classements complets de l'oracle sont hors chronomètre.

Les scénarios sont parcourus dans cet ordre :

1. `prepared_r1` : une sélection ; plans et tables préparés hors chronomètre ;
   décodage de requête, allocations internes et classement restent inclus.
2. `lifecycle_r1` : construction de la table propre au bras, admission/packing
   banque et requête, sélection, destruction des entrées dans le chronomètre.
3. `lifecycle_r16` : une table et une banque par session, seize requêtes admises
   et sélectionnées, destruction des entrées dans le chronomètre.

Les sorties complètes, avec tous leurs compteurs, restent vivantes après
l'arrêt de l'horloge. Les trois bras utilisent le même Vec<Captured5>, dont
l'allocation est hors chronomètre. Les allocations des sélections restent
dans leur appel chronométré ; vérification et destruction de ces résultats
sont hors chronomètre. Aucun contrôle ne convertit les conteneurs historiques.
Les seules tables préparées sont CompactTable, ShiftTable et DecodeTable.
R16 mesure une session complète, pas seize latences indépendantes.

## 6. Capture locale prospective

Les six ordres fixés sont ABC, ACB, BAC, BCA, CAB, CBA. L'indice est
`(process+cell+scenario+sample) mod 6`, à partir de zéro. Deux triplets de
chauffe puis douze mesurés ; sample repart de zéro entre les deux phases.
Les douze mesures font deux cycles complets : chaque bras occupe chaque
position quatre fois, chaque paire précède l'autre six fois, chaque adjacence
dirigée interne apparaît quatre fois. Les transitions entre triplets ne sont
pas garanties équilibrées par ce calendrier.

Trois processus frais séquentiels, indices 0,1,2. Pour chacun :
18 cellules x 3 scénarios x 3 bras x (2 chauffes + 12 mesures) = 2 268 observations,
soit 1 944 mesures, 324 chauffes et 13 608 classements complets vérifiés.
Total attendu : 6 804 observations, 5 832 mesures, 972 chauffes et
40 824 classements vérifiés.

Un binaire Rust 1.89.0, std uniquement, `--edition 2021 --test -D warnings
-C opt-level=3 -C overflow-checks=yes`, sans target-cpu=native. La capture
ignorée `dense::timing::delta_timing::compact_timing::shift_timing::capture`
est activée explicitement avec `ABP02_P5_PROCESS_INDEX`. Les compteurs sont
présents dans chaque résultat ; black_box protège références d'entrée et
sélections complètes, sans garantie contre toute optimisation du compilateur.

Qualification préalable et chaque processus : un thread, 256 Mio de mémoire
virtuelle, délai de 60 s puis arrêt forcé après 5 s. Affinité sur le premier
CPU autorisé. Aucun autre build de cette tâche pendant la capture ; exclusivité
physique de l'hôte non vérifiée. Aucun changement de service ou gouverneur.
Instant et checked_duration_since mesurent la durée murale ; zéro ou retour
en arrière font échouer l'essai, avec conservation du diagnostic.

Chaque résultat complet, chauffe comprise, est comparé après mesure aux indices
et scores i128 de l'oracle. Le FNV64 journalisé est seulement une trace non
cryptographique. Le script exige un dossier nouveau hors dépôt et enregistre
OS/CPU visibles, compilateur, affinité, commandes, dates, codes de sortie,
sources/binaire et SHA256. Fermeture : quinze fichiers Rust (racine, treize
supports P1/P2/P3/P4/P5 et oracle signé), protocole et script P5, soit dix-sept
fichiers. L'identité des sources est revérifiée après capture.

Un enregistrement `ABP02_P5_COST` par processus/cellule/scénario/bras est émis
après les quatorze observations correspondantes : 162 par processus, 486 au
total. Les opérations logiques de la première chauffe, sommées sur toutes les
requêtes de la session, sont confrontées aux treize répétitions suivantes.
Les capacités ne sont pas supposées constantes : sept maxima de payload par
requête sont conservés sur toutes les observations. Ces maxima ne sont pas
des pics mémoire du processus. Les visites de préfixe sont le nombre de mots
candidats divisés par `ceil(L/64)` pour A/B et zéro pour le dense ; les additions
de score et consultations de décodage dense ont leurs champs propres.
L'agrégation et la sérialisation des coûts restent hors chronomètre.

Aucun calibrage adaptatif, filtre de valeurs lentes, remplacement de processus
ou répétition choisie après observation. Tout timeout ou échec reste conservé.

## 7. Analyse et décision

Sur douze mesures par bras, calculer médiane et min/max par processus/cellule/
scénario : 162 groupes de trois médianes. Rapports prévus : B/A, B/C, A/C.
Un rapport >1 indique que le numérateur est plus lent dans cette capture.
Conserver aussi les 1 944 triplets mesurés, soit 1 944 paires pour chacune des
trois comparaisons. Ne pas agréger les durées des largeurs en un débit.

Recalculer clés, ordre, comptes, coûts et statistiques depuis les journaux.
Régénérer indépendamment les classements attendus depuis les graines, puis
comparer leurs FNV aux traces. Les journaux n'enregistrent pas les listes
id+score complètes : la comparaison intégrale des sorties observées à l'oracle
est celle du harnais Rust, effectuée avant chaque observation.

Panneaux synthétiques connus, hôte local partagé et douze mesures descriptives
par processus : aucun test de supériorité statistique ni seuil de promotion.
Le dense n'est pas déclaré optimal. Une différence mesure ces implémentations
instrumentées avec leurs décodages, allocations et compteurs ; elle n'établit
pas une cause microarchitecturale. Les payloads ne sont ni RSS ni trafic mémoire.
Tout résultat, favorable ou défavorable, est publié avec ses limites.

## Sources primaires et réemploi

- Memorithm/SML-GENIUS, [contrat P1](ABP02_POSIT8_PREFIXES.md),
  [protocole P2](ABP02_DENSE_PROTOCOL.md), [résultats P4](ABP02_COMPACT_RESULTS.md),
  [analyse exacte préparatoire P5](https://github.com/Memorithm/SML-GENIUS/issues/1244#issuecomment-7718904068)
  du 15 décembre 2026.
- Posit Working Group, 2 mars 2022,
  [Standard for Posit Arithmetic](https://posithub.org/docs/posit_standard-2.pdf).
- Rust Reference, [opérateurs entiers](https://doc.rust-lang.org/reference/expressions/operator-expr.html),
  et Rust std, [checked_shl](https://doc.rust-lang.org/std/primitive.i128.html#method.checked_shl),
  [black_box](https://doc.rust-lang.org/std/hint/fn.black_box.html),
  [Instant](https://doc.rust-lang.org/std/time/struct.Instant.html), consultés
  le 15 décembre 2026 (Europe/Paris) ; exécution figée avec Rust 1.89.0.

Le réemploi effectif concerne corpus, oracle, contrôles et qualification des
frontières P3/P4. Des consommateurs compatibles de SciRust/FLAT-ATTENTION/NNIS
pourraient reprendre le principe sous le même contrat de score exact, avec
leur propre qualification. Les noyaux Posit arrondis historiques ne sont pas
équivalents à ce score i128 ; aucun raccord externe n'est annoncé ici.

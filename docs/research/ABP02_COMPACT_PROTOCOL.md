# ABP-02-P4 — protocole prospectif : table compacte et masques exacts

Date : 15 décembre 2026, Europe/Paris. Suite demandée par « Continue ».
Base : `62f77fc02b622528da8ecc7ac86c0964219190d7`, intégration de P3 (#1271).
Feuille de route hors main lue : blob `9caecf798e05e12ca27de580724577bf4c1336bf`.

Ce protocole est enregistré dans le suivi #1244 avant la première capture P4.
Les sources et leur SHA256 sont figés avant cette capture. Tout incident ou
changement ultérieur exige un addendum et la conservation de l'essai initial.

## 1. Question et contrat

P3 a réduit le nombre de produits sans améliorer globalement les temps de sa
campagne. P4 compare deux modifications : une représentation compacte de la
table, puis une sélection de l'extrémité par masques entiers. Quatre bras sont
mesurés ensemble : A=`delta` (P3), B=`compact_branch`, C=`compact_mask`,
D=`dense` (P2). Les anciennes durées ne servent pas de contrôles actuels.

Contrat conservé : Posit8/2022, es=2 ; L=0..4096, N=1..256, K=1..N ; NaR et
padding invalides rejetés à l'ingestion ; scores exacts i128 de facteur 2^-48,
ordre décroissant de score puis croissant d'indice. Décodage de la requête,
ordre des plans, seuils et rejet strict `borne_haute < seuil` restent ceux de
P3. Le dense conserve son propre décodage et classement exacts.

Les corps historiques P1/P2/P3 sont conservés. Trois fichiers P3 reçoivent
uniquement une déclaration de module enfant ; leurs préfixes historiques sont
vérifiés octet pour octet. Corpus, oracle signé et contrôle dense sont réutilisés.
Les manifestes des scripts P2 et P3 incluent les nouveaux descendants compilés.
Les preuves des campagnes antérieures restent liées à leurs commits originaux.

P4 est une cible privée de recherche. Aucun raccord au modèle, débit 25B,
qualité d'attention, consommation énergétique ou déploiement n'est évalué.
La capture est locale ; toute opération distante Memorithm relève de RemoteOps.

## 2. Représentation et exactitude

Chaque entier décodé X=x*2^24 appartient à [-M,M], M=2^48. Un enfant fini du
préfixe conserve une extrémité de son parent. Son delta signé déplace la borne
basse s'il est positif, la haute s'il est négatif. Les 509 arêtes finies
comprennent une arête nulle vers 0x81 au huitième plan ; NaR reste distinct.

`CompactTable` contient 511 i64 et le rayon i64. `i64::MIN` marque une arête
vide : aucun delta fini ne peut prendre cette valeur, puisque les intervalles
restent contenus dans [-M,M], donc |delta|<=2^49. Le constructeur vérifie
directement les intervalles de PrefixTable, leur inclusion, leur extrémité
commune et la séparation du marqueur. Il ne construit pas DeltaTable pour la
convertir ensuite. La table d'intervalles temporaire est détruite à la fin.
La taille réelle de chaque type est enregistrée par `size_of` sans supposer
une taille portable pour Option<i64>, une structure ou un enum de résultats.

Les deux variantes compactes partagent le même sélecteur monomorphisé. La
racine de score est [-B,B], B=(somme_i |q_i|)<<48. Chaque étape consulte son
delta, saute q_i=0 en priorité, puis delta=0. Pour les autres coordonnées :

```rust
let adjustment = i128::from(q) * i128::from(delta);
```

La variante B ajoute adjustment à low si positif, à high sinon, comme P3.
La variante C appelle le même auxiliaire avec un paramètre const différent :

```rust
let mask = adjustment >> 127;
row.low += adjustment & !mask;
row.high += adjustment & mask;
```

Le décalage signé produit 0 pour un ajustement positif et -1 pour un négatif.
Les deux contributions sont donc respectivement (p,0) ou (0,p). Aucune
réduction vers i64 n'est admise avant le masque. Le produit extrême vaut en
module 2^96+2^48, et la borne racine au plus 2^108 : les opérations admises
tiennent dans i128. Cette écriture n'affirme pas l'absence de branches dans
le code machine ; les sauts de zéros et le compilateur restent présents.

Les produits, consultations, visites et sauts de B/C doivent égaler ceux de
P3. B compte une addition de borne par produit. C en compte deux, y compris
l'addition de zéro, plus un décalage signé, deux AND et un NOT. Tous les autres
compteurs P3 sont conservés, avec taille et capacité observée de sortie.
Pour L=0, aucune arithmétique de borne n'est exécutée.

Les compteurs sont des opérations logiques de ces sources, pas des instructions
machine, accès DRAM, mesures d'énergie ou allocations physiques. Les trois
champs de masques agrandissent le coût/résultat compact ; le bras B garde ces
champs à zéro. B/A ne sépare donc pas causalement le seul effet de la table :
représentation, auxiliaire générique, vérification supplémentaire du constructeur
et structure instrumentée changent aussi.
C/B compare les deux variantes du même moteur compact, avec leurs compteurs.

## 3. Qualification avant capture

- Tous les préfixes finis et vides, les 509 deltas, le marqueur NaR, l'arête
  nulle, les profondeurs et préfixes invalides sont vérifiés par complétions
  de l'oracle des champs signés, indépendamment du constructeur de table.
- Les 255 valeurs de requête finies et les 509 deltas finis donnent 129 795
  paires pour l'auxiliaire effectivement appelé par les sélecteurs. Les deux
  variantes vérifient les mises à jour i128 et les compteurs ; les tests du
  sélecteur vérifient séparément la priorité des sauts de zéros.
- Chaque borne avant/après rejet, seuil, ensemble retenu et classement final
  des deux variantes est comparé à P3 et aux complétions indépendantes ; P1 et
  dense restent des références qualifiées dans le même parcours.
- Banque fixe des 255 codes finis, 255 requêtes finies, K=1,3,255 : 765
  configurations par mode Full/Pruned et par variante. Ce n'est pas une
  énumération de toutes les banques possibles.
- Les 54 configurations des deux panneaux figés (neuf largeurs, trois K)
  sont contrôlées dans les deux modes et les deux variantes, avec coûts exacts.
- Signes, zéros, annulation, égalités et permutations, queues de mots et dernière
  coordonnée, admission par codes/mots, erreurs de forme/K/NaR/padding et domaine
  maximum N=256/L=4096 jusqu'aux scores +/-2^108 sont exercés.
- Le harnais est testé sans horloge : calendrier, positions, ordre relatif et
  adjacences dans les quadruplets, schéma/indices, cellules/scénarios/bras,
  sorties manquantes, mauvais bras, oracle manquant, dernier score corrompu.

Quatre mutations temporaires sont prévues, uniquement dans des copies :
(1) masque calculé après troncature de adjustment en i64 ; (2) destinations des
deux masques inversées ; (3) delta valide nul de 0x81 remplacé par 1 ; (4) arête
vide NaR stockée à zéro au lieu du marqueur. Chacune doit compiler puis être
détectée par la qualification P4. Définitions, empreintes et diagnostics sont
conservés, y compris un éventuel contrôle qui ne détecterait pas sa mutation.

## 4. Corpus et scénarios fixés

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
l'arrêt de l'horloge. Les quatre bras utilisent le même Vec<Captured4>
préalloué, créé, vérifié et détruit hors chronomètre. Aucun contrôle ne passe
par une conversion des conteneurs historiques. Les tables préparées sont
DeltaTable, CompactTable et DecodeTable ; aucune table P1 inutilisée n'est
retenue. R16 mesure une session complète, pas seize latences indépendantes.

## 5. Capture locale prospective

Les quatre ordres fixés sont ABDC, BCAD, CDBA, DACB. L'indice est
`(process+cell+scenario+sample) mod 4`, à partir de zéro. Deux quadruplets de
chauffe puis huit mesurés ; sample repart de zéro entre les deux phases.
Les huit mesures font deux cycles complets : chaque bras occupe chaque
position deux fois, chaque paire précède l'autre quatre fois, chaque adjacence
dirigée interne apparaît deux fois. Les transitions entre quadruplets et les
24 permutations possibles ne sont pas toutes équilibrées par ce calendrier.

Trois processus frais séquentiels, indices 0,1,2. Pour chacun :
18 cellules x 3 scénarios x 4 bras x (2 chauffes + 8 mesures) = 2 160 observations,
soit 1 728 mesures, 432 chauffes et 12 960 classements complets vérifiés.
Total attendu : 6 480 observations, 5 184 mesures, 1 296 chauffes,
38 880 classements vérifiés.

Un binaire Rust 1.89.0, std uniquement, `--edition 2021 --test -D warnings
-C opt-level=3 -C overflow-checks=yes`, sans target-cpu=native. La capture
ignorée `dense::timing::delta_timing::compact_timing::capture` est activée
explicitement avec `ABP02_P4_PROCESS_INDEX`. Les compteurs sont présents dans
chaque résultat ; black_box protège références d'entrée et sélections
complètes, sans garantie contre toute optimisation du compilateur.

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
sources/binaire et SHA256. Fermeture : douze fichiers Rust (racine, dix supports
P1/P2/P3/P4 et oracle signé), protocole et script P4, soit quatorze fichiers.
L'identité des sources est revérifiée après capture.

Aucun calibrage adaptatif, filtre de valeurs lentes, remplacement de processus
ou répétition choisie après observation. Tout timeout ou échec reste conservé.

## 6. Analyse et décision

Sur huit mesures par bras, calculer médiane et min/max par processus/cellule/
scénario : 162 groupes de quatre médianes. Rapports prévus : B/A, C/B, C/A,
C/D, B/D, A/D. Un rapport >1 indique que le numérateur est plus lent dans cette
capture. Conserver aussi les 1 296 quadruplets mesurés, soit 1 296 paires pour
chacune des six comparaisons. Ne pas agréger les durées des largeurs en un débit,
ni soustraire des médianes pour attribuer un coût isolé.

Recalculer clés, ordre, comptes et statistiques depuis les journaux. Régénérer
indépendamment les classements attendus depuis les graines, puis comparer leurs
FNV aux traces. Les journaux n'enregistrent pas les listes id+score complètes :
la comparaison intégrale des sorties observées à l'oracle est celle du harnais
Rust, effectuée avant chaque observation.

Panneaux synthétiques connus, hôte local partagé et huit mesures descriptives
par processus : aucun test de supériorité statistique ni seuil de promotion.
Le dense n'est pas déclaré optimal. Une différence mesure ces implémentations
instrumentées avec leurs décodages, allocations et compteurs ; elle n'établit
pas une cause microarchitecturale. Les payloads ne sont ni RSS ni trafic mémoire.
Tout résultat, favorable ou défavorable, est publié avec ses limites.

## Sources primaires et réemploi

- Memorithm/SML-GENIUS, [contrat P1](ABP02_POSIT8_PREFIXES.md),
  [protocole P2](ABP02_DENSE_PROTOCOL.md), [résultats P3](ABP02_DELTA_RESULTS.md).
- Posit Working Group, 2 mars 2022,
  [Standard for Posit Arithmetic](https://posithub.org/docs/posit_standard-2.pdf).
- Rust Reference, [opérateurs entiers](https://doc.rust-lang.org/reference/expressions/operator-expr.html),
  et Rust std, [black_box](https://doc.rust-lang.org/std/hint/fn.black_box.html),
  [Instant](https://doc.rust-lang.org/std/time/struct.Instant.html), consultés
  le 15 décembre 2026 (Europe/Paris) ; exécution figée avec Rust 1.89.0.

Le réemploi effectif concerne corpus, oracle, contrôles et qualification des
frontières P3. Une extension vers SciRust/FLAT-ATTENTION/NNIS exige le même
contrat de score exact et sa propre qualification ; les noyaux Posit arrondis
historiques ne sont pas équivalents à ce score i128.

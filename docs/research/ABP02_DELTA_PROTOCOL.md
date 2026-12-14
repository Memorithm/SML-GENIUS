# ABP-02-P3 — protocole prospectif : bornes différentielles exactes

Date : 14 décembre 2026. Suite autorisée par la demande utilisateur « Continue ».
Base de développement : `d5b3b539b4e2fbedf4b53505fe9b1b57eb861984`.
P2 intégré : PR #1267, commit `8bd37b2bce57ba688701bfff72aa4832908a9233`.
Feuille de route hors main lue : blob `9caecf798e05e12ca27de580724577bf4c1336bf`.

Ce protocole est rédigé et enregistré dans le suivi #1244 avant la première
capture P3. Les sources finales et leur SHA256 sont figés avant cette capture.
Tout incident ou correction postérieur doit être conservé avec un addendum.

## 1. Question et contrat

P2 a fourni un contrôle dense exact et motivé une réduction du coût des bornes.
P3 conserve les intervalles et décisions de P1, mais met à jour une seule
extrémité par coordonnée au lieu de recalculer deux produits et deux sommes à
chaque plan. Le diagnostic confronte simultanément P1 Pruned, dense P2 et P3.
Les anciens temps P2 ne servent pas de mesures de contrôle pour cette campagne.

Contrat inchangé : Posit8/2022, es=2, L=0..4096, N=1..256, K=1..N ; NaR et
padding invalides rejetés à l'ingestion ; scores exacts i128, facteur 2^-48,
ordre décroissant de score puis croissant d'indice. Les entrées sont les mêmes
plans booléens validés. La requête de P3 utilise le décodeur P1 : cette étape
n'est pas remplacée par la table de décodage dense.

Les corps de P1, du dense P2 et du harnais P2 sont conservés. Deux déclarations
de modules enfants sont ajoutées aux fichiers P2 ; leurs préfixes historiques
doivent rester identiques octet pour octet. Le nouveau harnais réutilise le
corpus, les scénarios, le packing et l'oracle complet de P2. Son orchestration
à trois bras et son conteneur commun `Captured3` sont nouveaux. Le manifeste
du script P2 est complété pour couvrir les nouveaux descendants compilés.

P3 reste une cible privée de recherche. Aucun raccord au modèle, aucun débit
25B, aucune qualité d'attention ou efficacité énergétique n'est évalué ici.
Les opérations distantes Memorithm passent exclusivement par RemoteOps ; la
présente capture est locale et ne lance aucun service distant.

## 2. Mise à jour exacte et comptes logiques

Le décodeur produit X=x*2^24, avec |X|<=M=2^48. L'intervalle racine est
[-M,M]. Chaque enfant fini partage au moins une extrémité avec son parent.
La table contient un delta signé par nœud : positif pour le déplacement de
la borne basse, négatif pour celui de la borne haute. Une absence d'intervalle
(NaR) reste distincte d'un delta nul. Sur les 509 arêtes finies : 254 déplacent
seulement la borne basse, 254 seulement la haute, une est inchangée (0x81 au
dernier plan). La racine n'est pas une étape admissible de sélection.

La construction vérifie ces propriétés depuis les 511 intervalles P1. Pour
chaque requête, B=(somme_i |q_i|)<<48 initialise tous les candidats à [-B,B].
À chaque préfixe, p=i128(q_i)*i128(delta) ; p>0 modifie la borne basse du
score, p<0 sa borne haute. La conversion i128 précède la multiplication.
Les coordonnées q_i=0 sont sautées en priorité, puis les deltas nuls.
Les préfixes et consultations restent effectués, y compris pour q_i=0.

Le passage de la racine à la branche négative déplace M vers -1 : son delta
vaut -(M+1). Le produit extrême a donc pour module 2^96+2^48, et non 2^96.
La borne racine reste au plus 2^108 pour L=4096. Le rejet strict
`borne_haute < seuil` et le traitement des égalités sont ceux de P1.

Compteurs conservés : lectures de mots, décodages, préfixes, consultations,
produits/sommes de bornes, frontières, seuils, rejets et classements. Compteurs
P3 ajoutés : valeurs absolues et additions de la somme racine (L chacune),
un décalage racine, 2N affectations de bornes, sauts pour requête nulle et pour
delta nul, taille et capacité observée de sortie. L=0 ne fait aucun de ces
calculs de bornes et retourne les K premiers indices à score nul.

Pour D coordonnées de requête non nulles, A_d candidats avant le plan d, et E
occurrences candidates 0x81 visitées au dernier plan dont le coefficient de
requête q_i est non nul :

    produits_delta = D * somme_d A_d - E
    sauts_requete_nulle = (L-D) * somme_d A_d
    sauts_delta_nul = E

P3 garde au moins K candidats après chaque rejet. Il en découle
`produits_delta >= D*(N+6K)` pour L>0 ; le cas q_i=0 est compté explicitement.
Le plancher est atteint par q=[0xc0;L], K lignes [0x81;L] et N-K lignes
positives rejetées au premier plan. Pour D=L et N=12, le quotient minimal
contre NL produits denses est 1,5, 2,5 et 7 pour K=1,3,12. Ce constat porte
sur le compteur de cette implémentation utilisant une multiplication pour
chaque delta non nul ; il n'est pas une borne de latence ni un théorème sur
tous les algorithmes possibles. Pour L=0, le quotient n'est pas défini.

La mémoire est décrite par `size_of` et capacités observées. `Option<i64>` ne
garantit pas huit octets : aucune division par deux de la table n'est supposée.
La table de deltas garde aussi un rayon et utilise temporairement PrefixTable
pendant sa construction. Taille logique, capacité et allocations simultanées
ne sont pas confondues avec RSS, pic physique ou trafic DRAM. La sortie et sa
capacité décrivent le même Vec ; elles ne sont pas additionnées.

## 3. Qualification avant capture

- 511 préfixes par complétions indépendantes via l'oracle des champs signés ;
  509 arêtes finies, NaR, delta zéro, orientation et produit extrême.
- Chaque borne avant/après rejet, seuil, ensemble retenu et classement final
  comparés à P1 et à l'oracle ; résultat également comparé au dense.
- 255 requêtes finies face à une banque fixe des 255 codes finis, K=1,3,255 :
  765 configurations dans chacun des modes Full et Pruned. Cela ne couvre pas
  toutes les banques possibles.
- Les 54 configurations des deux panneaux figés (neuf largeurs, trois K)
  dans chacun des deux modes, avec comptes logiques complets.
- Zéros, signes, annulation, égalités et permutations, dernière coordonnée,
  queues de mots, admission par codes et mots, erreurs de forme/K/NaR/padding,
  domaine N=256/L=4096, scores +/-2^108, formules et plancher atteint.
- Tests ordinaires sans chronomètre du harnais : six permutations, positions
  et ordre relatif de chaque paire, indices de processus et schéma, toutes les
  cellules/scénarios/bras, sortie manquante, mauvais bras, oracle manquant et
  corruption du dernier score de la dernière requête.

Quatre mutations temporaires sont prévues, dans des copies seulement :
(1) décalage racine 47 au lieu de 48 ; (2) destination de l'ajustement signée
inversée ; (3) dernière coordonnée de chaque bloc candidat omise ; (4) delta
racine négatif -M au lieu de -(M+1). Chacune doit compiler puis être détectée
par la qualification. Définitions, empreintes et diagnostics sont conservés.

## 4. Corpus et scénarios fixés

Corpus P2 inchangé : graines `0x4142503032000001` et `0x4142503032000002`,
LCG u64 avec débordement modulaire `s=s*6364136223846793005+1`, octet de poids
fort et nouveau tirage pour NaR 0x80. Générer chaque panneau dans l'ordre des
largeurs 0,1,63,64,65,127,128,129,4096, requête puis 12 candidats, avant de
retenir les largeurs chronométrées 64,129,4096. K=1,3,12 : 18 cellules.

Pour R16, q0 est la requête historique ; les quinze autres utilisent le même
LCG, initialisé par `seed XOR 0x5032000000000000 XOR L`, indépendamment de K.
La génération et les classements complets de l'oracle sont hors chronomètre.

Trois scénarios dans cet ordre fixe :

1. `prepared_r1` : une sélection ; plans et tables préparés hors chronomètre.
   Décodage de requête, allocations internes et classement restent inclus.
2. `lifecycle_r1` : construction de table, admission/packing banque et requête,
   une sélection et destruction des entrées locales dans le chronomètre.
3. `lifecycle_r16` : une table et une banque par session, puis seize requêtes
   admises et sélectionnées ; destruction des entrées dans le chronomètre.

Toutes les sorties complètes, avec leurs compteurs, restent vivantes après
l'arrêt du chronomètre. Un Vec<Captured3> préalloué est commun aux trois bras,
avec allocation, vérification et destruction hors chronomètre. Aucune sortie
de contrôle ne passe par une conversion du conteneur P2 à deux bras. Le temps
R16 est celui d'une session complète, pas une latence de requête indépendante.

## 5. Capture locale prospective

A=P1 Pruned, B=dense P2, C=Delta P3. Les six ordres sont ABC, ACB, BAC, BCA,
CAB, CBA. Ordre du trio : `(process+cell+scenario+sample) mod 6`, indices à
partir de zéro. Deux trios de chauffe puis six trios mesurés ; sample repart
de zéro entre chauffe et mesure. Chaque bras occupe chaque position deux fois
dans les six mesures et chaque paire est équilibrée dans son ordre relatif.

Trois processus frais séquentiels, indices 0,1,2. Pour chacun : 18 cellules x
3 scénarios x 3 bras x (2 chauffes + 6 mesures) = 1296 observations, dont 972
mesurées et 324 chauffes ; 7776 classements complets vérifiés. Total attendu :
3888 observations (2916 mesures, 972 chauffes), 23328 classements vérifiés.

Un binaire Rust 1.89.0, std uniquement, `--edition 2021 --test -D warnings
-C opt-level=3 -C overflow-checks=yes`, sans target-cpu=native. La capture est
le test ignoré `dense::timing::delta_timing::capture`, activé explicitement
avec `ABP02_P3_PROCESS_INDEX`. Les compteurs des trois implémentations restent
présents ; black_box protège les références d'entrée et les sélections
complètes, sans prétendre empêcher toute optimisation du compilateur.

Chaque processus et la qualification préalable utilisent un thread, 256 Mio
de mémoire virtuelle et une limite de 60 s puis arrêt forcé après 5 s.
Affinité sur le premier CPU de la liste autorisée, enregistré dans les
métadonnées. Aucun autre build de cette tâche pendant la capture ; exclusivité
de l'hôte non vérifiée. Aucun changement de gouverneur ou arrêt de service.

Instant et checked_duration_since fournissent la durée murale ; zéro ou
retour en arrière provoquent un échec conservé. Chaque résultat complet,
chauffes comprises, est comparé après mesure aux indices et scores i128 de
l'oracle indépendant. Le FNV64 n'est qu'une trace non cryptographique.

Le script accepte uniquement un dossier nouveau hors du dépôt et enregistre
OS/CPU visibles, compilateur, affinité, commandes, sources/binaire et SHA256,
journaux complets, dates et codes de sortie. Fermeture de sources : la racine
abp02_posit.rs, ses sept supports P1/P2/P3, l'oracle signé externe (neuf sources
Rust), le présent protocole et le script P3, soit onze fichiers. L'identité
des sources est revérifiée après la capture.

Aucun calibrage adaptatif, filtre de valeurs lentes, remplacement de processus
ou répétition choisie après observation. Tout timeout ou échec reste dans les
preuves ; toute correction exige un addendum et conserve l'essai invalidé.

## 6. Analyse et décision

Sur six mesures par bras, calculer médiane et min/max pour chaque processus,
cellule et scénario : 162 triplets de médianes. Rapports Delta/P1, Delta/dense
et P1/dense contemporain ; un rapport >1 indique que le numérateur est plus
lent dans cette capture. Conserver aussi les 972 trios mesurés, donc 972 paires
pour chaque comparaison. Ne pas agréger les durées des largeurs en un débit ni
soustraire des médianes pour attribuer un coût isolé. Recalculer clés, ordre
et statistiques à partir des journaux ; régénérer indépendamment les
classements attendus depuis les graines et paramètres, puis comparer leurs
FNV aux journaux. Les journaux n'enregistrent pas les listes id+score complètes :
la comparaison complète des sorties observées à l'oracle reste effectuée dans
le harnais, avant l'émission de chaque observation.

Panneaux synthétiques connus, hôte local partagé et six mesures descriptives
par processus : aucun test de supériorité statistique ou seuil de promotion.
Le contrôle dense n'est pas déclaré optimal. La comparaison porte sur ces
implémentations instrumentées, avec leurs décodages et allocations, et non sur
l'effet isolé d'une instruction. Les comptes logiques et payloads sont analysés
séparément des temps. Le résultat, favorable ou défavorable, détermine la
prochaine optimisation ; il ne valide pas un modèle d'attention 25B.

## Sources primaires et réemploi

- Memorithm/SML-GENIUS, [contrat P1](ABP02_POSIT8_PREFIXES.md),
  [protocole P2](ABP02_DENSE_PROTOCOL.md) et [résultats P2](ABP02_DENSE_RESULTS.md).
- Posit Working Group, 2 mars 2022,
  [Standard for Posit Arithmetic](https://posithub.org/docs/posit_standard-2.pdf).
- Rust std, documentation [i128](https://doc.rust-lang.org/std/primitive.i128.html),
  [black_box](https://doc.rust-lang.org/std/hint/fn.black_box.html) et
  [Instant](https://doc.rust-lang.org/std/time/struct.Instant.html).

Le corpus, l'oracle et le contrôle dense sont réutilisés effectivement dans
P3. Les autres projets Memorithm pourront reprendre ce contrôle exact si leur
contrat de score et d'admission coïncide ; aucun raccord externe n'est annoncé
sans qualification correspondante.

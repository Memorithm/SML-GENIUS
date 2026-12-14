# ABP-02-P2 — protocole prospectif : contrôle dense exact et diagnostic CPU local

Date : 14 décembre 2026. Suite autorisée par la demande utilisateur « continue ».
Référence intégrée : PR #1264, main `56504766f7a54b58bb7bf6a55b9328e83bd8e5b3`.
Feuille de route hors main lue : blob `9caecf798e05e12ca27de580724577bf4c1336bf`.

## Question et périmètre

Comparer le sélecteur Posit8/2022 par préfixes à un calcul dense exact à partir des mêmes plans booléens validés. Le contrôle `Full` de P1 reste un dénominateur de lectures, pas le contrôle dense. Pas de modification de l'attention du modèle, pas de promotion de qualité, pas de nouvelle dépendance. Aucune opération sur les machines de l'utilisateur ; toute future exécution distante passera par RemoteOps.

Le corps du moteur P1 et les tests de son support de qualification seront conservés. Une déclaration de module enfant sera ajoutée pour partager les types privés sans copier le moteur ; le digest du fichier complet changera, et l'identité de son préfixe historique sera contrôlée. Le module de l'oracle dans le support P1 aura la visibilité privée élargie à son parent, pour être partagé sans triple inclusion (addendum avant mesure). Les preuves P1 resteront inchangées.

## Contrôle dense

Contrat P1 inchangé : codes Posit8/2022 es=2, L=0..4096, N=1..256, K=1..N, NaR rejeté à l'ingestion, score i128 de facteur 2^-48, score décroissant puis indice croissant. Le contrôle dense utilise une table de 256 i64 (2048 octets), construite par le décodeur P1 et vérifiée contre l'oracle des champs signés bruts. L'entrée NaR de cette table est une sentinelle ; seuls les objets Planes déjà validés peuvent être sélectionnés.

La requête est décodée par consultation de table à chaque appel. Pour chaque bloc, les huit mots de plans sont chargés une fois, les codes sont reconstruits, et chaque candidat contribue L produits/additions i128, soit NL pour la banque. La conversion en i128 précède la multiplication. Le vecteur de N scores est trié puis tronqué à K ; sa capacité N est conservée et déclarée. L=0 rend K scores nuls sans calcul ni buffer de travail.

Compteurs : mots requête/candidats, consultations de table requête/candidats, produits/additions, comparaisons de classement/égalités, payload de requête, scores et sortie, capacité de scores retenue. Hors sélection : préparation de table, admission/packing, stockage des plans. Ce sont des comptes logiques, pas du trafic DRAM ni des instructions machine. P1 utilise son parseur pour la requête ; dense utilise sa table. La comparaison porte sur ces deux implémentations complètes, pas sur l'effet isolé du rejet.

## Qualification avant chronométrage

- 256 entrées de table face à l'oracle brut ; NaR/admission et padding.
- Chaque requête finie contre une banque fixe contenant les 255 codes finis, K=1,3,255 : 765 cas scalaires, sans prétendre couvrir toutes les banques.
- Panneaux P1 inchangés : graines 0x4142503032000001 et 0x4142503032000002, LCG u64 `state = state * 6364136223846793005 + 1`, octet de poids fort, nouveau tirage pour 0x80. Initialiser une fois par panneau ; largeurs 0,1,63,64,65,127,128,129,4096 ; requête puis 12 candidats ; K=1,3,12. Comparaison exacte dense, P1 Pruned et Full, avec oracle indépendant.
- Signes, annulation, zéro, égalités et permutations, dernier bit/dernière coordonnée, largeurs partielles, capacités, erreurs de forme et K, extrema +/-2^108.
- Compteurs vérifiés par formules et scores indépendants ; le nombre exact de comparaisons du tri peut être rejoué avec le même tri standard et sera déclaré comme validation d'instrumentation.
- Quatre mutations temporaires prévues : signe d'un produit perdu, ordre des indices inversé, dernière coordonnée omise, entrée négative de table empoisonnée. Les sources livrées ne sont pas mutées.

## Capture locale fixée avant mesure

Un seul binaire Rust 1.89.0, std uniquement, `--test --edition 2021 -D warnings -C opt-level=3 -C overflow-checks=yes`, cible portable, sans target-cpu=native. La capture est un test ignoré dans la suite courante, invoqué explicitement. Les deux algorithmes conservent leurs compteurs ; black_box protège références d'entrée et résultat complet. Cette protection est best-effort selon Rust, pas une preuve d'absence de toute optimisation.

Trois processus frais séquentiels, chacun borné à 60 s puis arrêt forcé après 5 s, mémoire virtuelle 256 Mio, un thread et affinité sur le premier CPU autorisé. Aucun autre build de cette tâche pendant la capture. L'absence de concurrence sur l'hôte n'est pas affirmée. Conserver métadonnées OS/CPU visibles, affinité, compilateur, commandes, sources/binaire et SHA256, sorties et codes de retour de chaque processus. Aucun arrêt de service ou changement de gouverneur.

Pour les chronomètres : largeurs 64,129,4096 seulement, extraites des panneaux P1 sans changer leur génération ; deux panneaux, K=1,3,12, soit 18 cellules. Chaque banque reste N=12. Pour les sessions de seize requêtes, q0 est la requête P1 ; q1..q15 sont générées avec le même LCG, initialisé par `seed XOR 0x5032000000000000 XOR L`, indépendamment de K. Génération et oracle hors chronomètre.

Trois scénarios par cellule, ordre fixe :
1. `prepared_r1` : une sélection ; plans requête/banque et table préparés hors chronomètre. Le décodage numérique de requête, allocations de sélection et classement restent inclus.
2. `lifecycle_r1` : table, packing/admission banque et requête, puis une sélection, dans le chronomètre.
3. `lifecycle_r16` : table et banque préparées une fois, puis les seize requêtes packées et sélectionnées successivement dans le chronomètre.

Les allocations/destructions des entrées locales sont incluses dans les deux scénarios lifecycle ; les sorties de sélection restent vivantes jusqu'après le chronomètre. Un conteneur de sortie préalloué identiquement pour les deux bras peut être exclu, et ce choix sera déclaré. Le scénario prepared inclut également les allocations internes du sélecteur et exclut la destruction de sa sortie.

Deux paires de chauffe et six paires mesurées par cellule/scénario/processus. Ordre alterné AB/BA ; premier bras de la paire déterminé par la parité de `process_index + cell_index + scenario_index + sample_index`, indices à partir de zéro, sample réinitialisé entre chauffe et mesure. Chaque bras occupe trois fois chaque position dans les six paires mesurées. A=Pruned P1, B=dense avec table. Aucun calibrage adaptatif.

Le temps mural utilise Instant, avec checked_duration_since ; temps nul ou retour en arrière = échec conservé. Chaque sortie complète est comparée à l'oracle indépendant après arrêt du chronomètre, chauffe comprise ; une erreur interrompt le processus et reste dans les preuves. Capturer durée brute en ns, processus, panneau/L/K, scénario/R, phase, numéro de paire, ordre et bras, nombre de sorties vérifiées et empreinte de sorties.

Attendus si tous les processus terminent : 54 cellules-scénarios par processus, 648 observations mesurées et 216 de chauffe, soit 1944 mesures et 648 chauffes sur les trois processus. Tous les résultats, y compris défavorables, sont conservés. Un timeout/échec n'est pas remplacé par un quatrième processus ni par un réglage des répétitions. Une correction de code après démarrage demande un addendum et conserve l'essai invalidé.

## Analyse et limites

Calculer les médianes par processus/cellule/scénario/bras sur six échantillons, le rapport Pruned/dense et la dispersion min/max. Rapports >1 : Pruned plus lent dans cette capture. Ne pas agréger les durées des largeurs comme une mesure de débit, ne pas soustraire des médianes pour inventer un coût isolé, ne pas transformer une session R16 en latence de requête indépendante. Comparer les coûts logiques et payloads séparément.

Les panneaux sont synthétiques, ceux de P1 sont déjà connus ; six répétitions par processus sont descriptives. Aucun test de supériorité statistique, seuil de promotion, extrapolation 25B, débit modèle, consommation énergétique, GPU, mémoire RSS ou exclusivité physique. Ne pas qualifier cette implémentation dense de meilleur noyau possible. Le résultat servira à décider quelle partie du sélecteur mérite une optimisation ultérieure.

Sources techniques : Posit Working Group, 2 mars 2022, https://posithub.org/docs/posit_standard-2.pdf ; Rust std, https://doc.rust-lang.org/std/hint/fn.black_box.html et https://doc.rust-lang.org/std/time/struct.Instant.html.


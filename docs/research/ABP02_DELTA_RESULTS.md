# ABP-02-P3 — bornes exactes différentielles : moins de produits, pas de gain général de temps

Capture du 14 décembre 2026, 23:51:21 à 23:51:56 Europe/Paris
(22:51:21 à 22:51:56 UTC). Base : `d5b3b539b4e2fbedf4b53505fe9b1b57eb861984`.

## 1. Résultat et décision

**Le moteur P3 conserve les bornes, rejets et classements exacts de P1 dans la
qualification exécutée, mais ne fournit pas une amélioration générale de temps
dans cette capture locale.** Sur les panneaux figés en mode Pruned, son compteur
de produits de bornes diminue de **50,1938 %**. Sur les 162 comparaisons de
médianes chronométrées, P3 est plus lent que P1 dans **120 cas** et plus rapide
dans **42 cas**. Il est plus lent que le contrôle dense dans les **162 cas**.

Les 54 comparaisons de sessions à seize requêtes sont toutes défavorables à P3
face à P1. La diminution d'un compteur arithmétique ne prédit donc pas à elle
seule le temps de ces implémentations instrumentées. Le dense demeure le
contrôle le plus rapide sur les médianes de cette campagne ; ce constat ne le
déclare pas optimal parmi tous les noyaux possibles.

**Décision : conserver P3 et ses preuves comme variante de recherche ; ne pas
le promouvoir comme accélération de l'attention du modèle.** Aucun résultat
de qualité, débit 25B, consommation énergétique ou déploiement n'est revendiqué.
Le code ajouté est privé à la cible de tests `abp02_posit`.

## 2. Ce que change le moteur

Le [moteur différentiel](../../crates/sml-core/tests/support/abp02_delta.rs)
travaille sur les mêmes huit plans booléens Posit8/2022, es=2, avec le même
contrat d'admission : L=0..4096, N=1..256 et K=1..N. Les scores i128 sont les
numérateurs exacts d'une valeur de facteur 2^-48. NaR et les bits de padding
invalides sont rejetés avant sélection ; les égalités sont départagées par
l'indice croissant.

P1 recalcule les contributions des deux bornes à chaque plan. P3 conserve les
bornes de l'étape précédente et applique un delta à l'unique extrémité qui
change. Pour les entiers décodés X=x*2^24, M=2^48 et la racine est [-M,M].
Les 509 arêtes finies de l'arbre de préfixes comprennent 254 déplacements de
la borne basse, 254 de la haute et une arête inchangée, vers 0x81 au huitième
plan. L'arête NaR reste distincte d'un delta nul.

La requête est décodée comme dans P1. Une somme B=(somme_i |q_i|)<<48 initialise
les candidats à [-B,B]. Pour chaque coordonnée visitée, P3 calcule
`i128(q_i) * i128(delta)` et ajoute le résultat à la borne basse s'il est
positif, à la haute s'il est négatif. Les zéros de requête sont sautés en
priorité, puis les deltas nuls. Préfixes et consultations restent effectués.

Le déplacement vers la branche négative de la racine vaut -(2^48+1), car
la borne haute passe de +2^48 à -1. Le produit intermédiaire maximal en module
est ainsi 2^96+2^48 ; la conversion vers i128 a lieu avant multiplication.
La somme racine reste au plus 2^108. Seuils, ordre de visite et rejet strict
`borne_haute < seuil` conservent ceux de P1.

Les moteurs témoins, leur corpus et l'oracle n'ont pas été réécrits. La
[vérification de conservation](evidence/abp02-p3/source-preservation.json)
confirme quatre fichiers identiques et deux préfixes historiques intégralement
conservés, complétés uniquement par les déclarations des modules P3. Le script
P2 empreinte désormais les descendants P3 qu'il compile ; son
[rapport historique](ABP02_DENSE_RESULTS.md#7-preuves-et-rejeu) précise le
commit à utiliser pour retrouver les sources de l'ancienne capture.

## 3. Protocole, environnement et observations

Le [protocole prospectif](ABP02_DELTA_PROTOCOL.md) a été
[enregistré à 22:48:39 UTC](https://github.com/Memorithm/SML-GENIUS/issues/1244#issuecomment-7716507675),
avant la capture. Son SHA256 est
`b50f4771d88c7b391bac6ac588d7737ab6b78073b93def421646c60983bcbab3`.
Les [dates et empreintes](evidence/abp02-p3/protocol-registration.json)
consignent ce lien temporel. Les onze fichiers de la fermeture de sources sont
identiques avant et après l'essai.

Une seule campagne de trois processus frais a été exécutée. Aucun processus
n'a été remplacé, aucun échantillon supprimé, aucune répétition ajustée après
lecture des résultats. Les quatre contrôles négatifs et la qualification ont
précédé la capture. Les compilations de cette tâche étaient arrêtées pendant
les mesures.

Environnement observé dans les [métadonnées](evidence/abp02-p3/metadata.txt) :
Linux 6.18.64 x86_64 ; processeur exposé AMD EPYC 9V74 80-Core Processor ;
Rust 1.89.0 et LLVM 20.1.7 ; affinité CPU 0, premier CPU autorisé. Chaque
processus a un thread, 256 Mio de mémoire virtuelle et un délai de 60 s puis
5 s avant arrêt forcé. L'exclusivité physique de l'hôte n'est pas vérifiée.
Compilation portable : `--edition 2021 --test -D warnings -C opt-level=3
-C overflow-checks=yes`, sans `target-cpu=native`.

Les deux panneaux et la génération P2 sont conservés : N=12, largeurs
chronométrées 64,129,4096 et K=1,3,12, soit 18 cellules. Les neuf largeurs
historiques sont générées avant filtrage, afin de préserver le flux aléatoire.
Chaque cellule utilise les mêmes données pour les trois bras : A=P1 Pruned,
B=dense P2, C=Delta P3. Les six permutations sont utilisées une fois chacune
dans les six trios mesurés ; chaque bras occupe chaque position deux fois.

| Scénario | Travail inclus dans la durée |
|---|---|
| `prepared_r1` | Une sélection, avec décodage de requête et allocations internes ; plans et tables préparés auparavant |
| `lifecycle_r1` | Construction de table, admission et packing de banque/requête, une sélection, destruction des entrées locales |
| `lifecycle_r16` | Une table et une banque par session, seize requêtes successives, avec admission et destruction des entrées |

Le nouveau harnais à trois bras utilise le même conteneur préalloué
`Vec<Captured3>` pour tous les bras, hors chronomètre. Les sélections complètes,
compteurs inclus, restent vivantes jusqu'après mesure et vérification. La
durée R16 est celle de la session entière. Les anciens temps P2 ne sont pas
réemployés comme contrôles : les trois implémentations sont mesurées ici.

| Périmètre | Mesures | Chauffes | Observations | Classements vérifiés |
|---|---:|---:|---:|---:|
| Chacun des trois processus | 972 | 324 | 1 296 | 7 776 |
| Total observé | 2 916 | 972 | 3 888 | 23 328 |

Les trois codes de sortie valent 0. Le harnais compare chaque indice et chaque
score de chaque sortie à l'oracle indépendant avant d'émettre l'observation.
Les journaux contiennent ensuite un FNV64 non cryptographique ; ils ne
contiennent pas les listes complètes id+score observées. La régénération
externe des classements attendus contrôle ces digests et la provenance du
corpus, tandis que la comparaison des sorties complètes est faite par Rust.

## 4. Temps mesurés : résultat défavorable à P3

Chaque rapport ci-dessous divise deux médianes de six durées appartenant au
même processus, à la même cellule et au même scénario. Les intervalles sont
les minimums et maximums de ces rapports sur deux panneaux, trois valeurs de K
et trois processus, soit 18 rapports par ligne. **Un rapport supérieur à 1
signifie que P3 est plus lent.** Les durées brutes et les groupes détaillés
sont conservés ; les intervalles ne sont pas des intervalles de confiance.

| Scénario | L | Delta / P1, rapports des médianes | Delta / dense, rapports des médianes |
|---|---:|---:|---:|
| Préparé, R1 | 64 | 0,7921–1,2182 | 4,8805–11,5991 |
| Préparé, R1 | 129 | 0,7933–1,4234 | 3,7968–13,7196 |
| Préparé, R1 | 4096 | 1,1936–2,2794 | 11,5622–40,7122 |
| Cycle complet, R1 | 64 | 0,8269–1,2109 | 2,7972–5,3656 |
| Cycle complet, R1 | 129 | 0,8411–1,1477 | 2,3081–5,6307 |
| Cycle complet, R1 | 4096 | 1,3271–3,2652 | 5,7968–13,5723 |
| Cycle complet, R16 | 64 | 1,3452–2,0913 | 6,7031–18,8591 |
| Cycle complet, R16 | 129 | 1,4137–4,5465 | 7,4701–28,1237 |
| Cycle complet, R16 | 4096 | 1,4197–2,4373 | 9,6364–23,8531 |

Le détail par scénario est de 21 rapports Delta/P1 favorables et 33
défavorables en prepared R1, de même en lifecycle R1, et de 54 défavorables
en lifecycle R16. Toutes les 54 comparaisons de médianes à L=4096 sont
défavorables à P3 face à P1.

Le contrôle P1/dense contemporain donne des rapports de médianes entre
2,6524 et 21,6732, tous supérieurs à 1. Il sert à situer P3 dans le même essai,
sans conclure à une différence de machine ou de performance par comparaison
avec les temps de l'ancien binaire P2.

### Dispersion conservée

Les 972 trios mesurés fournissent aussi 972 paires pour chaque comparaison.
Ces observations individuelles ne sont pas interchangeables avec les rapports
de médianes :

| Rapport des durées appariées | Numérateur plus rapide | Numérateur plus lent | Min–max |
|---|---:|---:|---:|
| Delta / P1 | 259 | 713 | 0,1418–52,9848 |
| Delta / dense | 4 | 968 | 0,4404–334,7345 |
| P1 / dense | 7 | 965 | 0,2263–88,5472 |

Ces fortes dispersions et les inversions ponctuelles restent dans les preuves.
Elles interdisent de présenter les rapports extrêmes comme des accélérations
reproductibles ou une loi générale. Aucun échantillon lent n'est filtré, aucun
test de supériorité statistique n'est ajouté après observation.

## 5. Coûts logiques et mémoire

Les compteurs ci-dessous concernent les **54 configurations des panneaux de
qualification**, avec leur requête initiale, les neuf largeurs historiques et
K=1,3,12. Ils ne sont pas une agrégation des seize requêtes chronométrées.
Le contrôle dense est le même pour les deux modes.

| Mode | Produits P1 | Produits dense | Produits P3 | Sauts q=0 | Sauts delta=0 |
|---|---:|---:|---:|---:|---:|
| Full | 5 383 296 | 336 456 | 2 680 764 | 9 504 | 1 380 |
| Pruned | 5 023 218 | 336 456 | 2 501 872 | 8 891 | 846 |

En Pruned, `1 - 2501872/5023218 = 0,5019383989`, soit 50,1938 % de produits
de bornes en moins. Les additions différentielles ont le même compte que les
produits. P3 effectue encore 7,4360 fois les NL produits denses sur cet ensemble
de configurations. Ces comptes ne sont ni des instructions machine ni du
trafic mémoire.

L'initialisation racine est comptée séparément : L valeurs absolues, L
additions, un décalage et 2N affectations de bornes pour L>0. Les lectures,
préfixes, consultations, seuils, rejets et comparaisons de classement restent
ceux de P1. Leur égalité est contrôlée à toutes les frontières et en sortie.

Pour D coefficients de requête non nuls, A_d candidats avant le plan d et E
occurrences candidates 0x81 au dernier plan associées à q_i non nul :

    produits_P3 = D * somme_d A_d - E >= D * (N + 6K)

Le test construit une banque qui atteint cette borne : requête [0xc0;L], K
lignes [0x81;L], autres lignes [0x40;L] rejetées après le signe. Pour D=L et
N=12, le minimum relatif au compteur NL du dense est 1,5, 2,5 et 7 pour
K=1,3,12. La formule décrit cette variante et ses produits non nuls ; elle
n'est pas une borne sur le temps ni sur un autre algorithme utilisant, par
exemple, des décalages ou des précalculs. Pour L=0, le quotient est indéfini.

Sur l'ABI observée, la table P3 occupe **8 184 octets**, contre **8 176** pour
P1 et **2 048** pour le dense. `Option<i64>` conserve ici un discriminant ;
la représentation ne divise donc pas la table par deux. La construction P3
crée temporairement la table P1 avant de produire les deltas. Cela n'est pas
une mesure de pic physique de pile ou de RSS.

Pour L=4096 et N=12 :

| Composante de données | Dense | P1 | P3 |
|---|---:|---:|---:|
| Table préparée | 2 048 | 8 176 | 8 184 |
| Valeurs de requête par sélection | 32 768 | 32 768 | 32 768 |
| États de préfixes | 0 | 49 152 | 49 152 |
| Scores / candidats actifs initiaux | 384 | 576 | 576 |
| Maximum nominal du tableau de seuil | 0 | 192 | 192 |

Toutes les valeurs du tableau sont des octets de payload. La sortie P3 contient
K couples et sa capacité observée est consignée ; taille et capacité décrivent
le même Vec. Le dense conserve la capacité de N scores après troncature. Le
conteneur de capture commun occupe ici 224 octets par emplacement ; il est
alloué hors chronomètre. Plans d'entrée, métadonnées des Vec, pile et allocateur
restent des composantes distinctes. Aucun gain de RSS n'est établi.

## 6. Qualification et contrôles négatifs

Le [journal préalable](evidence/abp02-p3/qualification.txt) du binaire mesuré
rapporte **25 tests réussis, aucun échec et deux captures ignorées**. Il inclut
les quinze tests ordinaires P1/P2, huit nouveaux groupes P3 et deux tests du
harnais P3 sans chronomètre.

La qualification P3 confronte les 511 préfixes et 509 arêtes finies à un oracle
par complétions, contrôle chaque frontière avant/après rejet, compare tous les
classements à P1, au dense et à l'oracle signé, et vérifie les comptes exacts.
Elle comprend 765 configurations scalaires dans chacun des deux modes, les
54 configurations figées dans chacun des modes, signes et annulations, zéros,
égalités tardives et permutations, les deux voies d'admission, les queues de
mots, NaR/padding et erreurs de forme/K. Le domaine N=256/L=4096 et les bornes
jusqu'à +/-2^108 sont exercés. Les 765 configurations utilisent une banque fixe
contenant chaque code fini une fois, pas toutes les banques possibles.

Les tests du harnais vérifient les six permutations et l'équilibre des
positions, les indices de processus et la sérialisation, ainsi que toutes les
cellules/scénarios/bras. Ils détectent un mauvais bras, une sortie manquante,
un oracle manquant et la corruption du dernier score de la dernière requête.

Chacune des quatre mutations prévues compile, puis échoue dans sept des huit
tests P3. Le test d'erreurs d'admission reste réussi ; les mutations touchent
le calcul après admission.

| Mutation | Compilation | Qualification |
|---|---|---|
| Décalage racine 47 au lieu de 48 | Réussie | 7 échecs, sortie 101 |
| Destinations des ajustements inversées | Réussie | 7 échecs, sortie 101 |
| Dernière coordonnée de chaque bloc candidat omise | Réussie | 7 échecs, sortie 101 |
| Delta racine négatif -M au lieu de -(M+1) | Réussie | 7 échecs, sortie 101 |

Les [substitutions, commandes et empreintes](evidence/abp02-p3/mutations.json),
le [bilan](evidence/abp02-p3/mutations.txt) et les quatre diagnostics complets
`mutation-*.txt` sont conservés. Les mutations ont été effectuées uniquement
dans des copies temporaires, sans modifier les sources mesurées.

Les contrôles complets de publication sont consignés dans
[validation.json](evidence/abp02-p3/validation.json) avec le journal du hook.
Le hook réellement exécuté le 14 décembre à 22:52:10 UTC s'est terminé le
14 décembre à 23:04:13 UTC (15 décembre, 00:04:13 Europe/Paris) avec code 0 :
formatage, Clippy workspace et tests workspace réussis. Les 370 cibles Cargo
rapportent 3 335 tests réussis, aucun échec et 18 tests ignorés. Quatre rejeux
internes supplémentaires sont consignés séparément, sans double comptage.
Les captures de performance restent opt-in et ignorées en CI ordinaire.

## 7. Preuves, recalcul et rejeu

- [process-0.txt](evidence/abp02-p3/process-0.txt)
- [process-1.txt](evidence/abp02-p3/process-1.txt)
- [process-2.txt](evidence/abp02-p3/process-2.txt)
- [Empreintes des sources](evidence/abp02-p3/source-SHA256SUMS)
- [Empreintes des preuves](evidence/abp02-p3/SHA256SUMS)

Le SHA256 du binaire mesuré est
`4dfb435f0acd18f297027d5696565fc226faeeeac08775523ea632f6b11a209a`.
Le binaire peut être reconstruit ; cette empreinte identifie celui exécuté,
sans promettre une reproduction binaire sur un autre environnement.

L'analyse externe régénère les classements attendus et leurs FNV depuis les
graines, vérifie les clés et l'ordre du calendrier, puis recalcule les médianes,
rapports et paires. Un recalcul distinct confirme les 162 triplets de médianes.
Les scripts d'analyse de session ne sont pas une dépendance du moteur Rust.
Les résultats détaillés comprennent le [bilan d'analyse](evidence/abp02-p3/summary.json),
les [162 groupes comparés](evidence/abp02-p3/comparison-groups.csv),
les [durées par groupe et bras](evidence/abp02-p3/duration-groups.csv),
les [rapports appariés](evidence/abp02-p3/paired-ratios.csv) et
l'[oracle régénéré](evidence/abp02-p3/oracle.json). Ce dernier contient
96 classements attendus complets, soit 1 152 scores exacts ; les 3 888 digests
journalisés couvrent 23 328 sorties répétées sur ces mêmes données.

La capture historique P3 correspond au commit intégré
`62f77fc02b622528da8ecc7ac86c0964219190d7`. Les descendants P4 ajoutés ensuite
sont inclus dans le manifeste du script actuel, car le même binaire les
compile. Pour reconstruire la fermeture de sources originale à onze fichiers,
utiliser ce commit historique. Les preuves P3 conservées ici restent celles
de cette capture originale.

Pour un nouveau diagnostic local, depuis ce checkout avec Rust 1.89.0 :

```bash
bash scripts/research/abp02-delta-capture.sh --local-diagnostic \
  "$(rustup which --toolchain 1.89.0 rustc)" \
  "/tmp/abp02-p3-$(date +%Y%m%d-%H%M%S)-$$"
```

Le script exige un dossier nouveau hors du dépôt. Le nouveau diagnostic ne
remplace pas les présents journaux. Toute exécution distante sur les machines
Memorithm doit passer par RemoteOps.

## 8. Réemploi et suite utile

Le réemploi effectif porte sur le corpus P2, l'oracle signé et le contrôle
dense. La qualification des frontières et le harnais à trois bras fournissent
désormais des contrôles pour une variante suivante. La fermeture de sources
du script P2 a aussi été corrigée pour garder une provenance complète.

L'exactitude du score i128 diffère du contrat des noyaux historiques
`posit8_bitplane64.rs` et `posit8_bitplane_generic.rs`, qui produisent des
opérations Posit arrondies. Aucun raccord à SciRust, FLAT-ATTENTION, NNIS ou à
l'attention native du modèle n'est annoncé sous prétexte d'un format partagé.

La prochaine question utile est de réduire le coût de la mise à jour elle-même
sans changer les frontières : représentation de table, dépendances entre
instructions et choix de l'extrémité. Une branche dépendant du signe de
`q*delta` et les consultations de table sont des hypothèses à examiner, pas des
causes établies par ces chronomètres. Aucun compteur matériel ou profil causal
n'a été recueilli. Une nouvelle variante exigera une qualification et un
protocole prospectif propres ; P3 ne sera pas retouché après coup pour améliorer
les mesures rapportées ici.

## Sources primaires

- Memorithm/SML-GENIUS, 14 décembre 2026 : [protocole P3](ABP02_DELTA_PROTOCOL.md),
  moteurs, qualifications et journaux liés ci-dessus ; [P1](ABP02_POSIT8_PREFIXES.md)
  et [P2](ABP02_DENSE_RESULTS.md) pour les contrats et contrôles conservés.
- Posit Working Group, 2 mars 2022,
  [Standard for Posit Arithmetic](https://posithub.org/docs/posit_standard-2.pdf).
- Rust std : [i128](https://doc.rust-lang.org/std/primitive.i128.html),
  [black_box](https://doc.rust-lang.org/std/hint/fn.black_box.html),
  [Instant](https://doc.rust-lang.org/std/time/struct.Instant.html).

# SCALE-1 — la capacité froide paie-t-elle à calcul actif constant ? (préenregistrement)

Date : 3 décembre 2026. Statut : **SEUILS ET RÈGLES DE DÉCISION GELÉS le 3 décembre 2026** par le propriétaire, avant toute ligne de code d'évaluation et avant la préparation d'EVAL7. Seule la taille du TRAIN reste à trancher, par le pilote de débit et selon la règle figée ci-dessous. Aucun échantillon n'est ouvert par ce document. Plan d'ensemble : `PUB-1-PLAN-PUBLICATION-ET-ECHELLE.md`.

## Question

La thèse centrale de SML est que la capacité apprise peut être séparée du calcul actif par octet. SCALE-1 la teste directement :

> À calcul actif par octet fixé, la perte sur un échantillon jamais lu baisse-t-elle quand la capacité froide (pages sur disque) passe de 4 M à 16 M puis 64 M poids adressables ? Et le routage par l'état récurrent (SML) fait-il mieux que le routage par hachage du contexte (témoin de type Engram) à capacité égale ?

## Point de départ existant

- Moteur paginé `MorAnfRecurrent` + RTLR-V2 : pages de 1 024 poids f32 sur disque, cache LRU borné, routeur MOR appris, récurrence RTRL, point de reprise vérifié (#1117, `SML-RTLR-V2-INTEGRATED-PAGED-CHECKPOINT-V1.md`).
- Limite connue : les deux pages candidates par bit sont choisies **par hachage des deux octets précédents**. Le routeur apprend seulement leur pondération. C'est donc aujourd'hui un témoin de type Engram, pas encore le routage SML.
- Le pilote 50 M n'a vu que 64 Kio de TRAIN et touché ≈ 0,5 M poids. Il ne dit rien de l'échelle.

## Travaux de code nécessaires (avant gel)

1. **Routage par état (bras S).** Sélection des pages par une fonction booléenne (ANF/GF(2)) de l'état récurrent binarisé et du contexte, apprise puis gelée en routeur O(1) (`routing_train`), au lieu du seul hachage des octets. Même nombre de pages lues par octet que le bras H.
2. **Compteurs de calcul actif.** Par octet : pages lues, poids lus, opérations, octets de disque lus, µs/octet en inférence. Ces compteurs définissent le « calcul actif » de façon mesurée, pas déclarée.
3. **Corpus.** Un TRAIN peS2o (licence ODC-By) de **1 Gio visé, 512 Mio au minimum**, épinglé par manifeste SHA-256, disjoint au niveau article de EVAL3/4/5/6. Un DEV de 8 Mio pour les choix de réglage. Un échantillon scellé **EVAL7** de 32 Mio comptant **au moins 200 articles, chacun tronqué à 256 Kio au plus**, préparé et lu une seule fois au verdict.
4. **Pilote de débit** (sur DEV seulement) : mesurer les octets d'entraînement par seconde sur le Dell pour chaque taille. Règle figée : prendre le plus grand TRAIN parmi {1 Gio, 512 Mio} qui tient dans le budget machine pour 3 tailles × 2 bras natifs × 3 graines. Si même 512 Mio ne tient pas, la plus grande taille passe de 64 M à 32 M. **Les seuils ne sont jamais abaissés.** Le choix est consigné avant la préparation d'EVAL7.

## Bras (même TRAIN, même nombre d'octets vus, mêmes graines)

| Bras | Description | Tailles |
|---|---|---|
| H | Pages choisies par hachage d'**au moins 4 octets** de contexte (témoin type Engram), routeur MOR appris. Avec 2 octets, il n'y aurait que 65 536 adresses et les grandes tailles ne serviraient à rien : le témoin serait truqué | 4 M, 16 M, 64 M |
| S | Pages choisies par le routeur booléen sur l'état récurrent (SML) | 4 M, 16 M, 64 M |
| D-actif | Transformer dense dont le calcul par octet ≈ celui de S | 1 taille |
| D-total | Transformer dense de taille ≈ capacité de S à 16 M (borne de qualité) | 1 taille |

Les témoins denses sont entraînés hors du moteur natif (PyTorch, CPU Dell), sur les mêmes octets, avec une recette standard réglée sur DEV seulement.

## Hypothèses et règles de décision (gelées)

Mesure : bits/octet sur EVAL7, moyenne de **3 graines**, intervalle bootstrap 95 % par article (rééchantillonnage des articles avec remise, appariés entre bras). « Écart entre graines » = max − min des 3 graines.

- **Validité du calcul actif (condition préalable).** Les pages et poids lus par octet sont **strictement égaux** entre tailles d'un même bras et entre les bras H et S. Le temps d'inférence de chaque taille reste ≤ 1,5 × celui de la taille 4 M du même bras. Sinon : verdict `INVALID_COMPUTE`, aucune hypothèse n'est jugée.
- **H1 — l'échelle paie (bras S).** Gain total BPC(S,4M) − BPC(S,64M) ≥ **0,05**, et chaque palier (4 M → 16 M, 16 M → 64 M) gagne ≥ **0,01** avec une borne bootstrap basse > 0 et un gain > 2 × l'écart entre graines.
- **H2 — le routage SML apporte quelque chose.** BPC(H,64M) − BPC(S,64M) ≥ **0,01**, différence appariée par article avec borne bootstrap basse > 0, et pente de S ≥ pente de H, où pente = BPC(4M) − BPC(64M).
- **H3 — non-infériorité au dense à calcul égal.** BPC(S,64M) ≤ BPC(D-actif) × **1,03** (marge relative de 3 %), jugé sur la borne bootstrap haute de la différence. Un résultat non concluant n'est **pas** une équivalence.

Si la règle du pilote a ramené la plus grande taille à 32 M, lire « 32M » à la place de « 64M » partout, avec les mêmes seuils.

## Verdicts (table exhaustive)

| H1 | H2 | H3 | Verdict | Suite |
|---|---|---|---|---|
| oui | oui | oui | `GO_SCALE` | Article B en conférence principale, puis montée à 256 M |
| oui | oui | non | `GO_ROUTING_NO_PARITY` | Article B : la capacité froide paie et le routage par état bat le hachage, sans parité au dense |
| oui | non | oui | `GO_CAPACITY_PARITY` | Article B : la capacité froide atteint la parité, mais le routage par état n'apporte rien de plus qu'un hachage |
| oui | non | non | `GO_CAPACITY_ONLY` | Article B : la capacité froide paie, rien de plus (résultat utile face à Engram) |
| non | — | — | `NO_GO_SCALE` | Publié comme résultat négatif ; repositionner SML vers l'inférence entière déterministe (article A). H2 et H3 sont rapportés à titre exploratoire, sans revendication |
| — | — | — | `INVALID_COMPUTE` | Condition de calcul actif violée : corriger le moteur et refaire le préenregistrement avec un nouvel échantillon scellé |

Pronostic consigné avant tout run, pour mémoire : H1 probable, H2 incertain (H-2 avait échoué sur le routage), H3 improbable à ce stade.

## Hors périmètre

Aucune revendication 25 B, aucune revendication d'énergie sans mesure RAPL qualifiée (GB-7), aucune revendication sur des tâches autres que la prédiction d'octets de textes scientifiques anglais.

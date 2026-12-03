# SCALE-1 — la capacité froide paie-t-elle à calcul actif constant ? (préenregistrement proposé)

Date : 3 décembre 2026. Statut : **PROPOSÉ, NON GELÉ.** Les seuils marqués « à geler » doivent être confirmés par le propriétaire avant la première ligne de code d'évaluation. Aucun échantillon n'est ouvert par ce document. Plan d'ensemble : `PUB-1-PLAN-PUBLICATION-ET-ECHELLE.md`.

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
3. **Corpus.** Un TRAIN peS2o (licence ODC-By) de 256 Mio, épinglé par manifeste SHA-256, disjoint au niveau article de EVAL3/4/5/6. Un DEV de 8 Mio pour les choix de réglage. Un échantillon scellé **EVAL7** de 32 Mio, préparé et lu une seule fois au verdict.
4. **Pilote de débit** (sur DEV seulement) : mesurer les octets d'entraînement par seconde sur le Dell pour chaque taille, et en déduire si 256 Mio × 3 tailles × 4 bras × 3 graines tient dans le budget machine. Si non, réduire le TRAIN **avant** gel, jamais après.

## Bras (même TRAIN, même nombre d'octets vus, mêmes graines)

| Bras | Description | Tailles |
|---|---|---|
| H | Pages choisies par hachage du contexte (témoin type Engram), routeur MOR appris | 4 M, 16 M, 64 M |
| S | Pages choisies par le routeur booléen sur l'état récurrent (SML) | 4 M, 16 M, 64 M |
| D-actif | Transformer dense dont le calcul par octet ≈ celui de S | 1 taille |
| D-total | Transformer dense de taille ≈ capacité de S à 16 M (borne de qualité) | 1 taille |

Les témoins denses sont entraînés hors du moteur natif (PyTorch, CPU Dell), sur les mêmes octets, avec une recette standard réglée sur DEV seulement.

## Hypothèses et règles de décision (seuils à geler)

Mesure : bits/octet sur EVAL7, moyenne de 3 graines (à geler), intervalle bootstrap 95 % par article.

- **H1 — l'échelle paie (bras S).** BPC(S,16M) ≤ BPC(S,4M) − δ₁ et BPC(S,64M) ≤ BPC(S,16M) − δ₁, avec δ₁ = 0,02 BPC (à geler) et borne bootstrap basse du gain > 0. Le calcul actif mesuré doit rester dans ± 10 % entre tailles (sinon H1 est invalide, pas réussie).
- **H2 — le routage SML apporte quelque chose.** BPC(S,64M) ≤ BPC(H,64M) − δ₂, δ₂ = 0,02 BPC (à geler), et pente de S ≥ pente de H.
- **H3 — non-infériorité au dense à calcul égal.** BPC(S,64M) ≤ BPC(D-actif) + m, marge m = 0,05 BPC (à geler). Un résultat non concluant n'est **pas** une équivalence.

## Verdicts

- H1 et H2 et H3 : `GO_SCALE` → article B en conférence principale, puis montée à 256 M.
- H1 seule : `GO_CAPACITY_ONLY` → la capacité froide paie mais le routage SML n'apporte rien de plus qu'un hachage. Article B publié comme tel (résultat utile face à Engram).
- H1 échoue : `NO_GO_SCALE` → publié comme résultat négatif ; repositionner SML vers l'inférence entière déterministe (article A).

## Hors périmètre

Aucune revendication 25 B, aucune revendication d'énergie sans mesure RAPL qualifiée (GB-7), aucune revendication sur des tâches autres que la prédiction d'octets de textes scientifiques anglais.

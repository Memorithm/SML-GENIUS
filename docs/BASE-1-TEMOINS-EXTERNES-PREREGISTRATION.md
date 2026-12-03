# BASE-1 — témoins externes pour l'article A (préenregistrement)

Date : 3 décembre 2026. Statut : **GELÉ le 3 décembre 2026 par le propriétaire**, avant tout run de témoin. Plan d'ensemble : `PUB-1-PLAN-PUBLICATION-ET-ECHELLE.md`.

## But

Donner un repère externe aux résultats SML déjà mesurés (H-3 sur EVAL5, H-2c sur EVAL4), pour l'article A. BASE-1 ne rend **aucun verdict GO/NO_GO** : l'article rapporte la position de SML sur le front qualité × coût, quelle qu'elle soit.

## Échantillons

- **EVAL5** (peS2o-0005, 40 articles, 33 609 917 octets, manifeste `2513645d…`) pour comparer au moteur natif H-3.
- **EVAL4** (peS2o-0004, 37 articles, 33 559 221 octets) pour comparer à l'expert de recopie H-2c.
- Les deux ont déjà été lus par SML. Aucun témoin n'y est réglé : ils y sont seulement évalués, une fois. Aucun choix (taux d'apprentissage, époque, niveau de compression) ne dépend d'EVAL4 ou d'EVAL5.
- **Mode par article** : chaque article est compressé ou évalué séparément, état remis à zéro, comme le moteur SML ; les tailles sont additionnées. Le mode « fichier concaténé » est rapporté à titre d'information seulement.

## Témoins sans entraînement (compresseurs)

Versions et SHA-256 des binaires ou sources épinglés dans le manifeste du run.

| Témoin | Réglage | Rôle |
|---|---|---|
| gzip | `-9` | Référence universelle |
| bzip2 | `-9` | Référence BWT |
| xz | `-9e` | Référence LZMA |
| zstd | `-19 --long=27` | Référence rapide moderne |
| zstd + dictionnaire | dictionnaire de 112 Kio appris par `zstd --train` sur le TRAIN S5h, puis `-19` | Corrige l'avantage de P1, qui a vu le TRAIN |
| PPMd | 7-Zip, `-m0=PPMd:o=8:mem=256m` | Référence PPM |
| **lpaq1** | niveau 9 | Mélange de contextes (famille PAQ) dans une classe de vitesse proche de P1 (quelques µs/octet) : le pair le plus direct de SML |

paq8px et cmix sont **exclus** : plusieurs heures par échantillon pour une borne haute que la littérature fournit déjà ; ils sont cités, non mesurés.

## Témoins neuronaux

Sauf GRU-v1, tous sont entraînés sur le **TRAIN S5h** (manifeste `966eb65f…`), même nombre d'octets vus, réglés sur **DEV S5h seulement**.

| Témoin | Taille | Rôle |
|---|---|---|
| GRU-S5h | 1 035 520 paramètres, architecture de GRU-v1 | GRU réentraîné sur le TRAIN S5h avec la même recette que les autres réseaux : témoin récurrent apparié |
| GRU-v1 existant | 1 035 520 paramètres | **Référence historique non appariée**, simplement évaluée (checkpoint `b570f6a8…`). Son corpus d'entraînement (Dell MMD + stdlib + crates) n'a pas de manifeste complet et sa recette diffère : il est rapporté à part, jamais comparé comme un témoin à données égales |
| Transformer octets T-S | ≈ 1 M paramètres | Même ordre de taille que le GRU |
| Transformer octets T-M | ≈ 6 M paramètres | Même mémoire que P1 `bytes_q4` (table de 25 Mo, soit ≈ 6 M poids f32) |
| BitNet b1.58 B-M | architecture de T-M, poids ternaires | Concurrent « frugal » direct |

- Recette : vocabulaire de 256 octets, contexte 512, AdamW, échauffement puis décroissance cosinus, 3 taux d'apprentissage {3e-4, 1e-3, 3e-3} essayés sur DEV, le meilleur retenu par modèle.
- **3 graines** {11, 23, 37} pour chaque réseau entraîné. Rapport : moyenne et écart entre graines (max − min).
- PyTorch sur le CPU du Dell, hors du moteur natif. Aucun GPU.
- Le modèle linéaire à gradient de S5h (3,655 BPC sur DEV, 15 M paramètres) est rapporté **tel quel et nommé comme tel** : ce n'est pas un réseau neuronal.

## Mesures

- **Qualité** : bits/octet. Compresseurs et SML : taille réelle du conteneur, aller-retour vérifié. Réseaux : entropie croisée (longueur de code idéale ; l'écart d'un codeur arithmétique est ≈ 0,0001 BPC d'après H-3), déclarée comme telle.
- **Coût** : µs/octet en décompression ou inférence sur **un cœur**, réseaux en flux, lot de 1 ; mémoire résidente maximale ; taille du modèle sur disque. Chaque mesure de temps est la médiane de 3 répétitions.
- **Sortie** : tableau et front qualité × coût (µs/octet en abscisse logarithmique), sur EVAL5 et sur EVAL4.

## Règles

- Publié quel que soit le classement de SML. Aucune revendication de supériorité hors du front mesuré.
- Un témoin qui échoue à s'exécuter est rapporté comme tel, sans substitution silencieuse.
- Aucune donnée ne quitte le Dell ; seuls les tableaux de résultats et les empreintes sont publiés.

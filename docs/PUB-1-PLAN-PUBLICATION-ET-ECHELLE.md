# PUB-1 — Plan : dater l'apport de SML et atteindre la courbe d'échelle

Date : 3 décembre 2026. Statut : **plan proposé ; stratégie en deux articles (A puis B) choisie par le propriétaire le 3 décembre 2026.** BASE-1 et les seuils de SCALE-1 restent à geler. Ce document n'ouvre aucun échantillon, ne lance aucun run et ne modifie aucun verdict existant.

## Objectif

1. **Dater publiquement l'apport de SML** face à Engram (DeepSeek, arXiv 2601.07372) et Mixture-of-Recursions (arXiv 2507.10524), par une note arXiv citable, puis un article d'atelier relu par des pairs.
2. **Atteindre l'étape 3** : une courbe d'échelle où la perte baisse quand la capacité froide grandit, à calcul actif par octet constant, contre un témoin de type Engram (routage haché) et des témoins denses loyaux.

Le savoir-faire (moteur natif, outillage RemoteOps, chaîne de preuve) reste protégé par la licence PolyForm Noncommercial et n'a pas à être entièrement décrit pour dater les idées.

## Ce que l'on peut publier dès maintenant (démontré)

| Résultat | Source | Chiffre |
|---|---|---|
| Moteur natif entier P1 + tête ternaire H-1d + codeur, Dell = Thor | `RESULTS-HYB-H3-NATIVE-ENGINE.md` | 2,592 → 2,432 / 2,440 BPC sur EVAL5 (33,6 Mo, lu une fois), ≈ 1,08 µs/octet |
| Expert de recopie H-2c, jugé une fois | `RESULTS-HYB-H2C-COPY-EVAL4.md` | 2,430 → 1,927 / 1,906 BPC sur EVAL4 (traces, coût non mesuré) |
| Routage MOR entre experts neuronaux | `RESULTS-HYB-H2-S5H-MOR-EXPERTS.md` | NO_GO (résultat négatif publié) |
| Audit UORO contre RTRL exact | SML #1119 (`sml-rtrl3-uoro-audit`) | cosinus 0,21 (H=4, K=1) → 0,09 (H=16, K=1) |
| Discipline : préenregistrements, échantillons scellés lus une fois, reproductibilité au bit près | 78 rapports `RESULTS-*` | dont plusieurs STOP / NO_GO |

**Ce qui manque pour un article crédible : des témoins externes sur le même texte.** Sans eux, 1,9 ou 2,4 BPC n'ont aucun repère.

## Deux articles, pas un

La courbe d'échelle ne peut pas être prête pour les ateliers ICLR 2027 : aucun modèle SML intégré n'est aujourd'hui entraînable à plusieurs tailles sur un corpus de plusieurs centaines de Mo (le pilote paginé 50 M n'a vu que 64 Kio de TRAIN et touché moins de 1 % de ses poids, `SML-RTRL3-PAGED-MOR-SHARED-50M-V1.md`). D'où deux articles :

- **Article A (dater, vite).** « SML : un modèle d'octets sans attention, entier et reproductible au bit près, avec capacité froide paginée » : architecture complète (pour la datation), résultats natifs démontrés, résultats négatifs, front qualité/coût contre témoins externes. Cible : arXiv mi-janvier 2027, puis un atelier ICLR 2027 (date conseillée par ICLR pour les articles d'atelier : 1er février 2027 ; chaque atelier fixe la sienne).
- **Article B (contribution).** La courbe d'échelle SCALE-1 (`SCALE-1-CAPACITE-FROIDE-PREREGISTRATION.md`). Cible : ateliers NeurIPS 2027 (échéances habituelles fin août – septembre), ou conférence principale si la parité est atteinte.

## Calendrier proposé (heure de Paris)

| Quand | Quoi | Bloquant |
|---|---|---|
| 3 – 12 déc. 2026 | Geler `BASE-1` (témoins externes) ; trouver un parrain arXiv cs.LG | Parrainage : une adresse institutionnelle ne suffit plus, il faut un vrai parrain |
| 7 déc. 2026 | ICLR publie la liste des ateliers acceptés : choisir 1 à 2 cibles (efficacité, compression, résultats négatifs) | — |
| 8 – 22 déc. | Runs `BASE-1` sur le Dell, sur EVAL5 déjà ouvert (pas de nouvel échantillon) | File RemoteOps après l'endurance 72 h (fin ≈ 6 déc. 10 h) |
| 22 déc. – 12 janv. 2027 | Rédiger l'article A (`paper/sml-a/`), relecture | Résultats `BASE-1` |
| ≈ 15 janv. 2027 | Dépôt arXiv de l'article A | Parrain arXiv, version anglaise complète |
| ≤ 1er févr. 2027 | Soumission atelier ICLR 2027 (format court) | Échéance propre à l'atelier |
| déc. 2026 – mars 2027 | Implémenter SCALE-1 (routage par état, corpus 256 Mio, mesure du calcul actif), pilote de débit | Voir le préenregistrement |
| mars – juin 2027 | Runs SCALE-1, 3 tailles × 3 graines × 4 bras | Débit d'entraînement mesuré au pilote |
| juil. – sept. 2027 | Article B, ateliers NeurIPS 2027 | Verdict SCALE-1 |

## BASE-1 — témoins externes pour l'article A (à geler)

Même texte (EVAL5, déjà ouvert par H-3, aucune décision de réglage n'y est prise), même machine (Dell), un seul cœur, mesure en bits/octet de conteneur réel et en µs/octet :

1. **Compresseurs classiques** : `gzip -9`, `zstd -19 --long`, `xz -9e`, `bzip2 -9`, et si disponibles `ppmd` (7-Zip, ordre 8) et `cmix` ou `paq8px` comme borne haute de qualité très lente.
2. **Petits réseaux entraînés sur le même TRAIN S5h** : le GRU natif existant (1,04 M paramètres), un petit Transformer et un modèle BitNet b1.58 de même taille, au même budget d'octets vus. Le témoin 15 M de S5h (3,655 BPC sur DEV) est rapporté tel quel, avec la mention qu'il semble sous-entraîné.
3. **Sortie** : un front qualité (BPC) × coût (µs/octet, mémoire résidente) où chaque point est un moteur complet et décodable. Aucune revendication de supériorité hors de ce front.

Critère de publication de l'article A : il est publié **quel que soit** le classement de SML sur ce front. Sa valeur est la datation de l'architecture, la reproductibilité au bit près et les résultats négatifs.

## Propriété intellectuelle et publication

- Le dépôt est public depuis le 20 septembre 2026 : en Europe, ce qui y figure n'est plus brevetable (nouveauté absolue). Aux États-Unis, un délai de grâce d'un an pour la divulgation par l'inventeur courrait jusqu'au 20 septembre 2027 : **à vérifier avec un conseil en PI avant tout dépôt**, ce document n'est pas un avis juridique.
- arXiv exige une version anglaise complète et, en informatique, refuse les articles de position ou de synthèse non relus : l'article A doit être un article de **résultats**.
- Conflit de sigle : MOR (Mixture-of-Routers, SML) contre MoR (Mixture-of-Recursions). Dans les articles, écrire « routeur MOR (Mixture-of-Routers) » à la première occurrence et citer 2507.10524 explicitement.
- Ne pas publier : poids, corpus non admis (G0 `NOT_ADMITTED` pour SEC), détails d'exploitation RemoteOps.

## Décisions du propriétaire attendues

1. Geler `BASE-1` tel quel ou l'amender.
2. Geler les seuils de `SCALE-1` (marge de non-infériorité, taille du corpus, nombre de graines).
3. Choisir les ateliers cibles après le 7 décembre 2026.
4. Identité d'auteur et affiliation à mettre sur l'article.

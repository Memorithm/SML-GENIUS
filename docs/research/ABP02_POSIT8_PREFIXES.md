# ABP-02-P1 — Préfixes Posit8 et Top-K exact

**Session du 14 décembre 2026 — recherche bornée, issue [#1244](https://github.com/Memorithm/SML-GENIUS/issues/1244).**

Ce jalon étend la recherche par plans booléens à des codes **Posit8 du standard
2022, avec deux bits d'exposant**. Il fournit un décodeur exact, les intervalles
de tous les préfixes et une sélection Top-K avec rejet certifié par ces
intervalles. Le score reste une somme exacte : aucune conversion en flottant,
aucun arrondi Posit intermédiaire.

Le protocole a été publié avant toute mesure : [commentaire 7703483844](https://github.com/Memorithm/SML-GENIUS/issues/1244#issuecomment-7703483844).
Le [complément 7703645935](https://github.com/Memorithm/SML-GENIUS/issues/1244#issuecomment-7703645935)
enregistre, également avant exécution, le partage du nouvel oracle avec les
deux décodeurs historiques des circuits booléens.

Le périmètre est celui d'un banc de recherche. Le modèle SML, ses mécanismes
d'attention ou de mémoire et ses formats de production ne sont pas modifiés.
Le banc ne fournit ni conversion depuis les réels, ni opérations arithmétiques
Posit arrondies, ni implémentation complète d'un quire. La qualification de
décodage ne constitue pas une certification complète du standard.

## 1. Contrat et sources

| Propriété | Contrat du banc |
|---|---|
| Format de chaque coordonnée | Posit8/2022, `es=2`, codes déjà encodés |
| Requête et candidats | Même format ; aucun paramètre de format variable |
| Largeur `L` | 0 à 4 096 |
| Nombre de candidats `N` | 1 à 256 |
| Résultats `K` | 1 à `N` |
| Valeur exacte interne | `X = x * 2^24`, dans `i64` |
| Score exact | Numérateur `i128`, facteur commun `2^-48` |
| Classement | Score décroissant, puis indice croissant |
| Zéro | Admis, code `00` |
| NaR | Code `80`, rejeté à l'ingestion |
| Plans | Huit plans de mots `u64`, coordonnées groupées par 64 |
| Décisions | Après chaque plan entier, du signe au bit de poids faible |
| Vecteurs vides | Premiers `K` indices, scores zéro, sans lecture ni décision |

Sources primaires : **Posit Working Group, 2 mars 2022**,
[Standard for Posit Arithmetic](https://posithub.org/docs/posit_standard-2.pdf),
§§2, 3.2, 3.3 et 5.2 ; [catalogue officiel](https://posithub.org/khub_doc), qui
précise que `es=2` pour toutes les précisions du standard 2022 ; documentation
[Rust, `i128`](https://doc.rust-lang.org/std/primitive.i128.html) pour les limites
du type entier. Les anciens formats Posit8 à `es=0` ne sont pas interchangeables
avec ce contrat.

## 2. Deux voies de décodage

Le décodeur du sélecteur traite zéro et NaR, prend le complément à deux d'un
code négatif, puis décode sa magnitude positive. Avec le régime `r`, l'exposant
`e`, les `m` bits explicites de fraction représentant l'entier `F` :

\[
X=\pm(2^m+F)2^{24+4r+e-m}.
\]

Les deux positions de l'exposant existent conceptuellement même si le régime
consomme presque tout le code. Une position manquante vaut zéro à droite : un
unique bit explicite `1` représente ici l'exposant binaire `10`.

L'oracle de qualification lit directement le code original, sans normaliser
le signe et sans appeler le parseur précédent. La formule du §3.3 donne :

\[
X=\left((1-3s)2^m+F\right)
2^{24+(1-2s)(4r+e+s)-m}.
\]

Un exposant négatif de cette dernière puissance exige une division exacte.
Pour `FF`, le coefficient est `-2` et le décalage `-1`, donc `X=-1`. Le banc
vérifie la divisibilité et ne fait aucun arrondi.

Le même bit brut n'a pas un coefficient numérique constant d'un code Posit à
l'autre. Par exemple, `41 - 40` vaut `2^21` unités `X`, tandis que `51 - 50`
en vaut `2^23`. Le décodeur et les bornes INT/UINT d'ABP-01 ne suffisent donc pas
à qualifier ce format.

### Capacité arithmétique

Pour Posit8/2022, `minPos=2^-24` et `maxPos=2^24`. Chaque valeur finie est un
multiple entier de `minPos`. On obtient, par calcul :

\[
|X|\le2^{48},\quad |Q_iX_i|\le2^{96},\quad
|S|,|L_{\mathrm{score}}|,|U_{\mathrm{score}}|\le4096\,2^{96}=2^{108}.
\]

Ces quantités tiennent dans `i128`, de maximum `2^127-1`. Les deux facteurs sont
convertis en `i128` **avant** leur multiplication. Le nombre de candidats ne
multiplie pas cette borne : chaque candidat a son propre accumulateur.

## 3. Intervalles et règle de rejet

La table contient les **511 préfixes**, racine incluse. Ses 256 feuilles sont
construites par décodage, puis 255 unions remontent l'arbre. Une seule entrée
est vide : la feuille NaR. La table est construite une fois et passée au
sélecteur par référence immuable.

Pour un préfixe `p`, l'intervalle `[a_p,b_p]` donne les extrema des complétions
finies compatibles. La finitude est une condition d'ingestion déjà vérifiée.
Le préfixe de sept bits `1000000` a donc l'intervalle singleton
`[-2^48,-2^48]` : ses deux complétions sont `80` (interdite) et `81`.

Après un plan complet, les bornes de chaque candidat sont recalculées à partir
des préfixes courants de toutes ses coordonnées :

\[
L_j=\sum_i\min(Q_i a_{p_{ji}},Q_i b_{p_{ji}}),\qquad
U_j=\sum_i\max(Q_i a_{p_{ji}},Q_i b_{p_{ji}}).
\]

La lecture d'un bit réduit l'ensemble des complétions possibles. La borne
basse ne peut donc que monter et la borne haute descendre. Les bornes des
coordonnées sont indépendantes : leur somme contient le score réel, y compris
avec une requête de signes mélangés.

Soit `T` la K-ième plus grande borne basse des candidats actifs. Si `U_j<T`,
au moins K candidats ont un score strictement supérieur à celui de `j`.
Le rejet est sûr. Une égalité est conservée ; le classement final départage
les scores égaux par l'indice. Même lorsque seuls K candidats restent actifs,
le sélecteur termine les huit plans pour restituer leurs scores exacts.

Les observateurs empruntent les listes réellement actives **avant et après**
chaque rejet, dernier plan compris. L'oracle contrôle ces états, pas seulement
la sortie Top-K.

Le mode de contrôle `Full` utilise le même parcours et les mêmes calculs de
bornes et de seuils, en conservant tous les candidats. Son rôle est de fournir
un dénominateur de consultations logiques. Ce contrôle n'est pas présenté
comme une implémentation dense optimisée ; les scores sont aussi comparés à
une somme dense indépendante. `Full` effectue `16NL` produits de bornes sur
les huit plans, contre `NL` produits pour un dot dense dont les valeurs sont
déjà décodées : une économie de consultations ne suffit donc pas à établir
un gain de temps face à cette autre méthode.

## 4. Ce que les compteurs couvrent

L'ingestion est séparée de la sélection. `from_codes` examine chaque octet,
rejette NaR et écrit ses huit bits dans les plans. `from_words` vérifie la
forme, les bits de padding et l'absence de NaR sur toutes les coordonnées ;
son masque NaR est le plan de signe ET le complément de l'OU des sept autres
plans. Aucun candidat n'échappe à cette validation parce qu'il sera rejeté
plus tard.

Pour `W=ceil(L/64)` et un vecteur non vide :

| Étape | Compteurs ou tailles de données |
|---|---|
| Ingestion depuis codes | `L` codes vérifiés, `8L` mises à jour de packing |
| Ingestion depuis plans | `8W` mots consultés ; 8 contrôles de padding si queue partielle |
| Plans d'un vecteur | `64W` octets de données |
| Table partagée | `511 * size_of::<Bounds>()` ; deux `i64` par entrée |
| Préparation de requête | `8W` mots lus une fois par bloc, `L` décodages |
| Valeurs de requête | `8L` octets de données |
| États de préfixes | `NL` octets, conservés après rejet |
| États actifs | `N * size_of::<Candidate>()`, capacité initiale conservée |
| Tableau temporaire de seuil | Maximum d'actifs avant rejet multiplié par `size_of::<i128>()` |
| Traitement d'une coordonnée d'un plan | 1 mise à jour de préfixe, 1 intervalle, 2 produits et 2 additions |
| Décision | Valeurs triées, comparaisons de seuil et comparaisons de rejet distinctes |
| Classement final | Comparaisons de scores et comparaisons d'indices en cas d'égalité distinctes |

Le mode `Full` lit exactement `8NW` mots candidats et effectue `8NL` mises à
jour de préfixes. Les deux modes ont huit décisions pour `L>0`. `Full` ne
réalise aucune comparaison de rejet ; le mode `Pruned` en réalise une par
candidat actif à la frontière. Les tailles ci-dessus sont des composants de
données, pas une mesure de mémoire physique maximale : métadonnées des
vecteurs, surcoûts d'allocateur, pile et résultat retourné ne sont pas inclus.
La taille du résultat est calculable séparément : `K * size_of::<(usize,i128)>()`.
Même pour `L=0`, le vecteur de résultat existe ; ce cas évite les buffers de
travail et les décisions, pas l'allocation de la sortie.

Les compteurs ne prétendent pas décrire toutes les opérations du processeur.
En particulier, les choix min/max des extrémités, les contrôles d'indices et
les allocations ne sont pas assimilés aux comparaisons de seuil. Il n'y a pas
de noyau AND/popcount Posit dans ce jalon. Les octets consultés sont logiques,
sans mesure du cache, de la DRAM ou du temps d'exécution du sélecteur.

Une économie pendant la sélection intervient **après** validation et packing
de la banque. Elle ne démontre pas une économie équivalente de bout en bout.
La réutilisation de la banque et de la table peut amortir leur préparation ;
le nombre de requêtes nécessaire n'est pas mesuré ici.

## 5. Qualification enregistrée avant mesure

Les deux graines sont `0x4142503032000001` et `0x4142503032000002`. Le LCG
`u64` effectue `state = state * 6364136223846793005 + 1`, modulo `2^64`, puis
prend l'octet de poids fort ; un tirage NaR est remplacé par le tirage suivant.
Une initialisation par panneau, largeurs dans l'ordre
`0,1,63,64,65,127,128,129,4096`, requête puis 12 candidats par indice.
Les mêmes données servent à `K=1,3,12` dans les deux modes : **54 cas, 108
appels instrumentés**. Aucun paramètre n'est choisi après lecture des résultats.
Les objets sont préparés une seule fois par couple `(panneau, largeur)`, puis
réutilisés pour les trois K et les deux modes. Les colonnes d'ingestion répétées
dans les 108 lignes décrivent ces objets ; elles ne représentent pas 108
nouvelles préparations. Le JSON fournit les **18 préparations distinctes**.

La qualification couvre les 256 codes, les 511 préfixes, les 65 025 produits
de valeurs finies et tous leurs préfixes compatibles ; 765 sélections de
largeur 1 dans chacun des deux modes, soit 255 requêtes et trois K sur une
banque fixe contenant chaque code fini une fois (pas toutes les banques possibles) ; les capacités
et les entrées invalides ; les signes mixtes, le zéro, les égalités, les queues
de mots et les extrema `+/-2^108`.

Témoin analytique de rejet : requête `[40]`, candidats `[40]` et `[C0]`, K=1.
Le signe suffit à rejeter le candidat négatif ; le survivant est néanmoins
lu jusqu'au score exact. On attend 9 mots candidats en mode `Pruned`, contre
16 en mode `Full`. À l'inverse, un signal sur la dernière coordonnée avec les
codes `40,41,41,40` exige le dernier bit : aucune consultation n'est économisée.

Quatre mutations prévues vérifient que les tests détectent une mauvaise
complétion de l'exposant, un rejet non strict, une mauvaise extrémité de borne
pour une requête négative et l'admission de NaR depuis des plans.

## 6. Réemploi dans la recherche Posit existante

L'oracle brut est un unique module partagé :
`research/boolean-posit/posit8_signed_decode_oracle.rs`. Le support ABP-02
l'utilise pour ses valeurs, préfixes et scores attendus. Un test ajouté à
`posit8_independent_oracle.rs` compare également les deux décodeurs historiques
à ce module sur tous les codes, sans modifier leurs algorithmes ni leurs
opérations arithmétiques.

Cette voie de qualification répond au risque de lecture commune de la
spécification consigné dans
`research/boolean-posit/POSIT8_INDEPENDENT_ORACLE_PROTOCOL_20261112.md`.
Elle partage toujours la référence normative et n'est pas une preuve formelle.
Le standard complet, les arrondis et les usages du modèle restent hors de ce
résultat de décodage.

## 7. Résultats exécutés

Rejeu autonome avec **Rust 1.89.0**, `-D warnings`, `opt-level=1`, affinité sur
un CPU du conteneur local, un thread, 256 Mio d'espace virtuel après compilation
et délai de 60 secondes : **6 tests réussis, aucun échec ni test ignoré**.
Le harnais a terminé en **0,58 s** ; ce temps couvre les oracles, les audits et
les impressions et ne mesure pas la latence du sélecteur. Le rejeu du module
historique donne **8 tests réussis**, aucun échec ni test ignoré, dont le
contrôle des deux décodeurs sur les 256 codes (0,80 s au harnais).

Les 54 cas des panneaux, les 1 530 appels du contrôle scalaire et les témoins
concordent avec le classement indépendant et leurs états de frontière. Les
65 025 produits finis font l'objet de **585 225 contrôles produit/préfixe**,
soit neuf profondeurs chacun, racine comprise.

### Consultations logiques, toutes largeurs et tous K

Chaque ligne ci-dessous agrège 27 sélections d'un mode. Les économies sont
calculées comme `(Full - Pruned) / Full` sur les mots candidats ; les octets
sont exactement ces mots multipliés par huit.

| Panneau | Mots Full | Mots Pruned | Octets Full | Octets Pruned | Réduction |
|---|---:|---:|---:|---:|---:|
| 1 | 21 888 | 20 281 | 175 104 | 162 248 | 7,342 % |
| 2 | 21 888 | 20 250 | 175 104 | 162 000 | 7,484 % |

| Panneau | K | Mots Full | Mots Pruned | Réduction |
|---|---:|---:|---:|---:|
| 1 | 1 | 7 296 | 6 373 | 12,651 % |
| 1 | 3 | 7 296 | 6 612 | 9,375 % |
| 1 | 12 | 7 296 | 7 296 | 0 % |
| 2 | 1 | 7 296 | 6 072 | 16,776 % |
| 2 | 3 | 7 296 | 6 882 | 5,674 % |
| 2 | 12 | 7 296 | 7 296 | 0 % |

Pour `K=N=12`, aucun candidat ne peut être retiré et toutes les consultations
sont nécessaires dans les deux modes. Le cas vide ne consomme aucun mot dans
les deux modes ; il ne crée pas d'économie artificielle dans ces fractions.

### Coûts complémentaires

| Panneau / mode | Produits de bornes | Comparaisons de seuil | Comparaisons de rejet | Comparaisons de classement |
|---|---:|---:|---:|---:|
| 1 / Full | 2 691 648 | 8 118 | 0 | 969 |
| 1 / Pruned | 2 514 708 | 6 369 | 1 916 | 344 |
| 2 / Full | 2 691 648 | 7 584 | 0 | 957 |
| 2 / Pruned | 2 508 510 | 5 983 | 1 902 | 341 |

Chaque mode réalise 192 décisions par panneau : huit plans sur les 24 cas
non vides. Les 27 requêtes d'un mode totalisent 1 824 mots de préparation et
14 019 décodages. La construction de table partagée reste séparée :
**8 176 octets**, 256 appels de décodage et 255 unions.

Pour les deux panneaux ensemble, les préparations uniques vérifient 9 346
codes de requête et 112 152 codes candidats, avec respectivement 74 768 et
897 216 mises à jour de packing. Les panneaux utilisent `from_codes`, d'où
zéro mot de validation depuis des plans dans ces enregistrements ; le chemin
`from_words` est exercé séparément par les tests d'admission et d'égalité tardive.

À `L=4096, N=12`, les composants de travail déclarés sont 32 768 octets de
valeurs de requête, 49 152 octets de préfixes, 576 octets d'états actifs et
192 octets au maximum pour le tableau de seuil. Ces tailles ne diminuent pas
quand un candidat est retiré. La banque de plans, la table et la sortie sont
des composants séparés, comme précisé en section 4.

Les panneaux sont synthétiques et de petite cardinalité. Ils ne mesurent ni
la qualité d'un modèle, ni une banque à 25 milliards de paramètres, ni le
trafic matériel. Les pourcentages ne sont pas comparables directement à ceux
d'ABP-01C : format, distribution des scores et chemin de calcul diffèrent.

### Mutations prévues

Chaque copie fautive compile avec `-D warnings`, puis termine avec le code de
test **101**. Les sources intactes terminent avec le code zéro.

| Faute injectée | Tests ABP-02 en échec |
|---|---:|
| Exposant tronqué complété à la mauvaise position | 5 sur 6 |
| Égalités rejetées (`high > threshold`) | 4 sur 6 |
| Borne basse sans inversion pour requête négative | 3 sur 6 |
| NaR admis depuis des plans | 1 sur 6 |

Le manifeste JSON conserve les remplacements exacts, les empreintes des copies
mutées, les codes de sortie et les noms des tests en échec. Les extraits de
rejeu conservent les diagnostics ; les lignes répétitives des panneaux sont
omises et le journal complet de chaque exécution est identifié par SHA-256.
Les journaux livrés normalisent seulement les espaces en fin de ligne et les
lignes vides terminales ; les empreintes des journaux bruts sont aussi conservées.

## 8. Provenance et rejeu

Sources nouvelles : `crates/sml-core/tests/abp02_posit.rs`,
`crates/sml-core/tests/support/abp02_qualification.rs` et
`research/boolean-posit/posit8_signed_decode_oracle.rs`.
Les quatre sources ABP-01/W/C sont inchangées octet pour octet par rapport à
la base `c4e9bd5661d89de14d2611c8eb05f0b09cd1cbba`.

Fichiers de preuve :

- [Résultats et empreintes](evidence/ABP02-results.json) : 108 enregistrements, agrégats, 18 préparations distinctes, domaine, sources et mutations.
- [Rejeu ABP-02](evidence/ABP02-replay.txt) : version du compilateur, limites, empreintes et six tests.
- [Rejeu des décodeurs existants](evidence/ABP02-reuse-replay.txt) : huit tests et empreintes avant/après.
- [Diagnostics des mutations](evidence/ABP02-mutations.txt) : quatre compilations réussies puis échecs attendus des tests.

SHA-256 du moteur :

```text
5218a132a2d37120807bf8046e0cd004dbb939bfb70e7086ed6a1a295dbeb19c
```

SHA-256 du support :

```text
ad1b44f4f06747b58b62a60a36a8ede754f1b6438d644e1c0794048c66e6938d
```

Depuis la racine d'un checkout de la révision qualifiée, le rejeu autonome
suivant compile avant d'appliquer la limite mémoire :

```bash
(
  set -euo pipefail
  ABP02_RUSTC="$(rustup which --toolchain 1.89.0 rustc)"
  ABP02_STAGE="$(mktemp -d /tmp/abp02.XXXXXX)"
  "$ABP02_RUSTC" --version
  "$ABP02_RUSTC" --edition 2021 -D warnings --test -C opt-level=1 \
    crates/sml-core/tests/abp02_posit.rs -o "$ABP02_STAGE/abp02-tests"
  ulimit -v 262144
  timeout --kill-after=5s 60s \
    "$ABP02_STAGE/abp02-tests" --test-threads=1 --nocapture
)
```

Cette commande portable n'impose pas d'affinité CPU ; le rejeu consigné en
imposait une. Pour le contrôle historique, remplacer la source par
`research/boolean-posit/posit8_independent_oracle.rs` et utiliser un nom de
binaire distinct. Les limites s'appliquent à l'exécution, pas au compilateur.

Les deux workflows historiques incluent désormais le nouvel oracle dans leurs
filtres de changements. Le workflow de l'oracle impose aussi la présence du
nouveau test dans son journal. Le banc ABP-02 est une cible de tests du
workspace ; formatage, Clippy et tests globaux restent les portes de validation
avant publication, puis la CI doit réussir sur la tête exacte de la PR avant
fusion.

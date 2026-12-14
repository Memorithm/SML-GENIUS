# ABP-01C — cadence des décisions entre mots

Date : 14 décembre 2026. Recherche liée à [#1244](https://github.com/Memorithm/SML-GENIUS/issues/1244).

## Objet et protocole prospectif

ABP-01W a qualifié une sélection Top-K entière exacte avec une décision après
chaque mot de 64 coordonnées, une fois le plan de signe/MSB entièrement lu.
Sur son panneau synthétique, cette fréquence réduisait les lectures candidates
mais multipliait les comparaisons nécessaires aux seuils. ABP-01C fait varier
uniquement la fréquence de ces décisions.

Le [protocole a été enregistré avant la première exécution C](https://github.com/Memorithm/SML-GENIUS/issues/1244#issuecomment-7700695570).
La base de départ est `e71afb4a082aa0898af86398f1707b11133a501c`, qui comprend
ABP-01W et SML-TUTOR R8e. Les deux panneaux et les sept cadences ont été fixés
avant mesure. Aucun choix de cadence optimale n'est prévu dans ce protocole.

Le contrat reste celui du banc entier : formats 2/4/8 bits, signés en complément
à deux ou non signés, largeur au plus 4 096, de 1 à 256 candidats au même format,
et échelle unité. Le format de la requête peut différer de celui des candidats.
Les ex aequo sont ordonnés par indice croissant. Le nombre de bits est noté
`B`, le rang demandé `K`, et le nombre de mots `W = ceil(largeur/64)`.

Cette qualification ne porte ni sur les Posit, ni sur des échelles variables,
ni sur une attention de modèle complète. ABP-02 reste une étape distincte.
Le moteur reste un test de recherche isolé, sans raccord au routage SML.

## Changement de code

`Cadence::Group(c)` accepte exactement `c = 1, 2, 4, 8, 16, 32, 64`.
La validation précède le retour pour une largeur nulle et tout modulo ; une
cadence invalide renvoie `Error::Format` sans appeler l'observateur.

Le traitement conserve l'ordre des plans décroissant et des mots croissant :

1. Lire le plan de signe/MSB complet, puis décider.
2. Pour chaque plan inférieur, lire un mot de chaque candidat actif et mettre
   à jour les offsets résiduels.
3. Décider si le nombre de mots lus dans ce plan est un multiple de `c` **ou**
   s'il s'agit du dernier mot. Une fin de groupe qui est également une fin de
   plan produit une seule décision.
4. Continuer jusqu'aux scores exacts, même s'il ne reste que `K` candidats.

`Word` reste équivalent à `Group(1)` ; `Plane` conserve son comportement.
Les résumés positifs/négatifs restent stockés par mot et les offsets restent
mis à jour à chaque mot, même en l'absence de décision. Les agréger par groupe
serait un autre changement, avec ses propres coûts et sa qualification.

Pour une largeur nulle, Word/Group rendent directement les `K` premiers indices
avec un score nul, après validation. Ce cas ne contribue pas aux comparaisons
de classement de ces variantes ; le contrôle Plane garde son travail historique.

## Pourquoi espacer les décisions conserve le résultat

Après le MSB entier, les bits inconnus des candidats ont tous un poids positif.
Pour le bloc de coordonnées `b`, soit `m_b` le nombre de bits encore inconnus et

\[
P_b=\sum_{i\in b}\max(q_i,0),\qquad
N_b=\sum_{i\in b}\min(q_i,0).
\]

Avec un score partiel `S`, les complétions possibles sont encadrées par

\[
L=S+\sum_b(2^{m_b}-1)N_b,\qquad
U=S+\sum_b(2^{m_b}-1)P_b.
\]

La contribution `d` du mot lu au plan `j` appartient à
`[2^j N_b, 2^j P_b]`. Sa lecture augmente `L` de `d - 2^j N_b >= 0` et
diminue `U` de `2^j P_b - d >= 0`. Cette propriété est inchangée quand on
consomme plusieurs mots avant la prochaine décision.

À une frontière, le seuil est la K-ième plus grande borne inférieure. Un
candidat n'est rejeté que si sa borne supérieure est **strictement** inférieure
à ce seuil. Un candidat rejeté reste sous tout seuil ultérieur : sa borne
supérieure ne croît pas, et le seuil hypothétique calculé avec tous les candidats
ne décroît pas. Retirer ce candidat ne change donc pas ce seuil.

Pour deux cadences emboîtées `g` et `h`, avec `g` divisant `h`, toutes les
frontières de `h` sont aussi des frontières de `g`. Après le rejet à chaque
frontière commune, les survivants sont identiques. Entre deux frontières
communes, la cadence fine peut seulement retirer des candidats plus tôt.
On obtient donc, pour chaque entrée valide, la chaîne de consultations :

\[
M_1\le M_2\le M_4\le M_8\le M_{16}\le M_{32}\le M_{64}
=M_{\mathrm{Plane}}.
\]

La dernière égalité utilise `W <= 64` et le maintien de toutes les fins de plans.
Pour les vecteurs vides, ces consultations valent toutes zéro ; les traces de
décision Plane et Group diffèrent. Cette preuve ne s'étend pas automatiquement
à un autre ordre des plans, ni à des cadences qui ne sont pas emboîtées.

## Coûts séparés

Pour `W > 0`, le nombre de décisions de la cadence `c` est

\[
D_c=1+(B-1)\left\lceil W/c\right\rceil.
\]

| Compteur Group | Définition ou valeur |
|---|---|
| Mots candidats | Consultations réellement effectuées par le moteur |
| Octets candidats | `8 × mots candidats`, charge utile logique |
| AND/popcount de scoring | `bits_requête × mots candidats` |
| Décisions | `D_c` |
| Valeurs de seuil | Somme des nombres de candidats actifs aux décisions |
| Comparaisons de seuil | Appels réels au comparateur du tri Rust |
| Comparaisons de rejet | Un prédicat par candidat actif et par décision |
| Comparaisons de classement/égalité | Appels réels des comparateurs finaux |
| Préparation de requête | `2 × bits_requête × W` paires AND/popcount |
| Résumés de requête | `16W` octets de contenu, hors en-têtes et scalaires communs |
| Produits résiduels | `2 + 2(B-1)W` |
| Mises à jour résiduelles | `2(B-1)W` soustractions |

Les quatre dernières quantités sont constantes entre cadences Group pour une
même entrée. En particulier, Group(64) lit autant de mots que Plane mais conserve
les résumés et les mises à jour Word. Il ne devient pas le contrôle Plane.

Le vecteur temporaire des seuils représente `8 × valeurs de seuil` octets de
contenu alloués cumulativement. Ce cumul ne mesure ni le pic mémoire ni le trafic
physique. Le packing, l'allocation, les branches, les autres opérations et les
effets de cache ne sont pas convertis en un coût temporel fictif. Le nombre de
comparaisons du tri dépend de l'implémentation Rust et des données ; aucune
monotonie de ce compteur n'est présupposée.

## Corpus et contrôles

Deux panneaux réutilisent exactement la géométrie historique : formats dans
l'ordre UINT2, INT2, UINT4, INT4, UINT8, INT8 ; largeurs
`0, 1, 63, 64, 65, 127, 128, 129, 4096` ; 12 candidats ; `K = 1, 3, 12`.
Chaque panneau contient 54 jeux de données et 162 sélections par cadence.

| Panneau | État initial du générateur |
|---|---|
| Historique | `0x4142503031000001` |
| Prospectif | `0x4142503031430002` |

Le LCG u64 utilise `state = state × 6364136223846793005 + 1` modulo `2^64`, puis
les `bits` de poids fort comme code. L'état n'est initialisé qu'une fois par
panneau. Les boucles sont `bits`, `signed`, `width` ; pour chaque géométrie, la
requête est tirée avant les 12 candidats. Les mêmes données sont réutilisées
pour tous les `K` et toutes les cadences, sans nouveau tirage. Une largeur
nulle ne consomme aucun tirage.

Les sept cadences totalisent 2 268 exécutions candidates sur ces 324 cas.
Les contrôles Plane et Word s'ajoutent à ce total. Le second panneau est une
réplication synthétique à graine distincte ; il ne valide pas des données de modèle.

Le support C fournit un oracle scalaire distinct du moteur : scores complets,
extrêmes des complétions par coordonnée, scores partiels et classement stable.
Il audite les frontières réellement visitées, les seuils, les rejets et les
compteurs ; il compare les survivants après rejet aux frontières communes.
Le moteur expose des observateurs en lecture seule avant et après chaque rejet.
Le second donne directement les identités et scores partiels réellement retenus,
y compris au dernier rejet ; aucune copie n'est ajoutée dans le moteur pour cela.
Les copies de traces appartiennent au harnais et ne sont pas un coût de scoring.

Les vérifications complémentaires comprennent l'exhaustif à deux coordonnées
actives sur deux mots en 2 bits, les signes et formats mixtes, les groupes
incomplets et queues, les égalités, la discrimination au dernier mot, les
capacités et les cadences invalides. Les résultats détaillés et mutations sont
consignés avec le rejeu, après exécution.

### Témoin analytique fixé avant mesure

En UINT2, `W = 64`, `N = 2`, `K = 1`, la requête vaut 3 dans le premier mot,
1 dans le second et 0 ailleurs. A vaut 3 dans le premier mot, B dans le second.
Les scores sont respectivement 576 et 192. La prédiction est

\[
M_c=3W+c,
\]

soit `193, 194, 196, 200, 208, 224, 256` mots pour les cadences croissantes,
contre 256 pour Plane. Déplacer le bloc discriminant en dernière position
supprime cette économie et donne 256 mots pour toutes les cadences.
Ces cas construits discriminent les implémentations ; ils n'estiment pas une
performance moyenne.

## Résultats et validation

Les [90 lignes structurées](evidence/ABP01C-results.json) et le
[rejeu complet](evidence/ABP01C-replay.txt) conservent tous les modes, les deux
panneaux, le total, la largeur 4 096 et chaque K. Les valeurs suivantes proviennent
de ce rejeu ; C1 est exactement Word.

### Deux panneaux complets, 162 sélections chacun

Les octets sont les charges utiles candidates consultées. Les comparaisons sont
celles du tri servant à construire les seuils, hors classement final.

| Cadence | Octets, historique | Comparaisons, historique | Octets, prospectif | Comparaisons, prospectif |
|---|---:|---:|---:|---:|
| Plane | 586 960 | 23 072 | 582 784 | 22 557 |
| C1 / Word | 573 096 | 201 183 | 568 000 | 172 739 |
| C2 | 575 408 | 107 389 | 570 232 | 93 218 |
| C4 | 577 168 | 62 553 | 572 192 | 55 502 |
| C8 | 578 192 | 41 052 | 573 440 | 37 470 |
| C16 | 580 688 | 30 300 | 576 000 | 28 444 |
| C32 | 582 864 | 24 882 | 578 944 | 23 914 |
| C64 | 586 960 | 22 148 | 582 784 | 21 633 |

Le scan complet représenterait 612 864 octets dans chacun des deux panneaux.
Pour illustrer le compromis sans sélectionner un optimum, C8 par rapport à C1 :

| Variation C8 / C1 | Historique | Prospectif |
|---|---:|---:|
| Lectures candidates supplémentaires | +0,889 % | +0,958 % |
| Comparaisons de seuil supprimées | 79,595 % | 78,308 % |
| Décisions | 1 134 au lieu de 5 160 | 1 134 au lieu de 5 160 |

Les pourcentages utilisent respectivement `100 × (octets_C8/octets_C1 - 1)` et
`100 × (1 - comparaisons_C8/comparaisons_C1)`. C8 conserve 1,494 % et 1,603 %
de lectures en moins que Plane, **avec davantage de comparaisons que Plane**.
Il ne s'agit donc pas d'une domination de tous les coûts par C8.

Les totaux C64 comportent 924 comparaisons de seuil et 84 décisions de moins que
Plane dans chaque panneau. Cette différence provient entièrement des vecteurs
vides : elle ne démontre aucun avantage de C64 sur les vecteurs non vides.
De même, les 198 comparaisons de classement final évitées par Word/Group face à
Plane viennent uniquement du retour direct pour la largeur nulle.

### Largeur 4 096, 18 sélections par panneau

| Cadence | Octets, historique | Comparaisons, historique | Octets, prospectif | Comparaisons, prospectif |
|---|---:|---:|---:|---:|
| Plane | 504 320 | 3 541 | 500 736 | 3 046 |
| C1 / Word | 493 192 | 172 867 | 488 704 | 144 975 |
| C2 | 493 712 | 86 920 | 489 136 | 72 940 |
| C4 | 494 528 | 43 946 | 490 144 | 36 915 |
| C8 | 495 552 | 22 445 | 491 392 | 18 883 |
| C16 | 498 048 | 11 693 | 493 952 | 9 857 |
| C32 | 500 224 | 6 275 | 496 896 | 5 327 |
| C64 | 504 320 | 3 541 | 500 736 | 3 046 |

À cette largeur, C8 demande encore environ 6,34 et 6,20 fois les comparaisons
de seuil de Plane. Les résumés occupent 1 024 octets par sélection pour **toutes**
les cadences Group. Les diminutions de comparaisons face à Word ne suppriment
ni ces résumés ni les mises à jour résiduelles par mot.

Pour `K = N = 12`, toutes les cadences lisent les 25 536 mots du scan complet
(204 288 octets, 54 sélections) dans chaque panneau. Aucun gain de lecture
n'apparaît dans ce cas ; les décisions intermédiaires restent un surcoût logique.

### Qualification exécutée

Sous Rust 1.89.0, `--edition 2021 -D warnings --test -C opt-level=1`, le rejeu
standalone a réussi **19 tests, 0 échec, 0 ignoré** : cinq tests C nouveaux,
six tests W conservés et huit tests ABP-01 importés. Les huit derniers sont
une répétition de la qualification de référence, pas huit nouveaux tests C.
L'exécution utilisait un seul CPU logique, un seul thread de test, une limite
d'espace virtuel de 256 Mio et un délai de 60 secondes ; la compilation a eu
lieu hors de ces limites. Les 0,99 seconde affichées sont la durée du harnais,
qui comprend les oracles et plusieurs variantes ; elles ne mesurent pas la
latence d'un sélecteur.

Le contrôle des deux panneaux représente 2 916 appels instrumentés, dont
2 268 Group, plus 324 appels au véritable ABP-01. L'exhaustif couvre 32 768 cas
de sélection à toutes les cadences, soit 229 376 appels Group. S'ajoutent
105 cas de formats mixtes/queues, sept requêtes nulles, sept égalités tardives,
quatre témoins analytiques avec ordre des candidats inversé, et les validations
des cadences, formes, K et capacités. La chaîne de consultations et les
survivants communs sont contrôlés cas par cas, sans supposer la monotonie des
comparaisons de tri.

Quatre mutations indépendantes de la nouvelle source ont été compilées puis
exécutées sur les cinq tests C. Les quatre compilations ont réussi et chaque
exécution a échoué comme attendu avec le code de test Rust 101 :

| Mutation délibérée | Défaut détecté | Tests C en échec |
|---|---|---:|
| Accepter `Group(3)` | Cadence interdite acceptée, y compris au cas vide | 1 |
| Supprimer le contrôle des fins de groupes incomplètes | Frontières obligatoires absentes | 3 |
| Mettre à jour les offsets seulement aux décisions | Borne réelle incorrecte | 5 |
| Compter les mises à jour seulement aux décisions | Coût résiduel sous-déclaré | 5 |

Ces mutations conservent le comportement des anciennes cadences Plane/Word.
Elles vérifient donc la couverture propre à C. Le manifeste donne les
remplacements exacts, les empreintes des copies et les premiers diagnostics.
Les copies mutées ne font pas partie du code livré.

### Rejouer depuis la racine du dépôt

```bash
(
  set -euo pipefail
  ABP_C_TMP=$(mktemp -d /tmp/abp01c.XXXXXX)
  trap 'rm -rf -- "$ABP_C_TMP"' EXIT
  ABP_C_RUSTC=$(rustup which --toolchain 1.89.0 rustc)
  "$ABP_C_RUSTC" --version
  "$ABP_C_RUSTC" --edition 2021 -D warnings --test -C opt-level=1 \
    crates/sml-core/tests/abp01_word.rs -o "$ABP_C_TMP/tests"
  ulimit -v 262144
  timeout --kill-after=5s 60s "$ABP_C_TMP/tests" \
    --test-threads=1 --nocapture
)
```

Le rejeu enregistré était également épinglé au CPU logique 0 du conteneur
de qualification. Cette affinité ne doit pas être transposée arbitrairement
à une autre machine ; elle n'est pas nécessaire pour l'identité des compteurs.
Les contrôles complets avant publication restent ceux d'`AGENTS.md` :
`cargo fmt --all -- --check`,
`cargo clippy --locked --workspace --all-targets -- -D warnings`,
`cargo test --locked --workspace`.

### Décision de recherche

La cadence est maintenant un paramètre exact et qualifié sur ce contrat :
espacer les décisions échange une partie des lectures évitées contre moins
de contrôles de seuil. Les deux panneaux montrent le même sens de compromis,
avec des amplitudes différentes. Ils ne donnent pas une cadence optimale,
ni une mesure de temps CPU, ni un résultat sur l'attention d'un modèle.

Une étape distincte pourra mesurer les temps sur un protocole prospectif et
un matériel déclaré, ou qualifier l'agrégation des résumés par groupe. Elle
devra garder le contrôle Plane et `K=N`, compter ses propres coûts et utiliser
RemoteOps pour toute exécution sur les machines de l'organisation.

## Provenance et réemploi

La source ABP-01 originale et le support ABP-01W restent inchangés. Le moteur
`abp01_word.rs` évolue explicitement pour C ; sa nouvelle qualification rejoue
également l'ancienne. Les fichiers `ABP01W-results.json` et `ABP01W-replay.txt`
restent les preuves historiques de la source à la révision
`355bdcf7664d6a1242492c317256d6d784f9c3e2`. Ils ne constituent pas à eux seuls
une preuve de cette nouvelle source ; C possède ses empreintes et son rejeu.

La méthode d'oracle et d'audit peut servir à d'autres bancs Memorithm. Un raccord
direct n'est pas qualifié : QWL emploie des échelles par bloc et une normalisation,
FLAT une sélection par distance Hamming, et NNIS PVP une transformation XOR.
Ces contrats exigent chacun un oracle et une qualification propres. Aucun de
ces dépôts ne devient une dépendance obligatoire du modèle SML.

Sources examinées pour ces limites :

- [QWL planes et échelles](https://github.com/Memorithm/SML-GENIUS/blob/355bdcf7664d6a1242492c317256d6d784f9c3e2/crates/sml-qwl07/src/boolean/dense_memory/calibrated/planes.rs)
  et [session incrémentale](https://github.com/Memorithm/SML-GENIUS/blob/355bdcf7664d6a1242492c317256d6d784f9c3e2/crates/sml-qwl07/src/boolean/dense_memory/calibrated/planes/stream.rs).
- [FLAT Boolean KV](https://github.com/Memorithm/FLAT-ATTENTION/blob/45137299b264e4250f8443588e89f8836779296f/src/boolean_kv.rs)
  et [contrat des compteurs](https://github.com/Memorithm/FLAT-ATTENTION/blob/45137299b264e4250f8443588e89f8836779296f/docs/M13B5_BOOLEAN_KV_PAGE_ROUTER.md).
- [NNIS PVP](https://github.com/Memorithm/NNIS/blob/1c1e5b54a782fabed6f0f92b2d34c252236d1ce2/crates/nnis-core/src/pvp.rs)
  et [protocole d'oracle](https://github.com/Memorithm/NNIS/blob/1c1e5b54a782fabed6f0f92b2d34c252236d1ce2/docs/PVP_ANF_BANK_QUALIFICATION_PROTOCOL.md).

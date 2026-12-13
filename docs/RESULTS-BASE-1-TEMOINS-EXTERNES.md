# BASE-1 — témoins externes sur EVAL5 et EVAL4 : résultats

**Réponse courte : SML ne tient pas la comparaison en compression.** Sur EVAL5, à données d'entraînement égales, tous les réseaux entraînés, lpaq1, zstd, xz et bzip2 compressent mieux que le meilleur moteur SML natif (2,432 BPC). Seuls gzip et le GRU-v1 historique font moins bien. Sur EVAL4, l'expert copie (1,906–1,927 BPC, mesuré sur traces) reste derrière tous les réseaux entraînés et lpaq1.

Protocole : `BASE-1-TEMOINS-EXTERNES-PREREGISTRATION.md` (gelé, #1123) et `BASE-1-AMENDEMENT-1-EXECUTION.md` (#1124). Aucun verdict GO/NO_GO n'était prévu : BASE-1 place SML sur une frontière qualité/coût.

Code : RemoteOps `ops/sml/base1/`, PR [#2211](https://github.com/Memorithm/RemoteOps/pull/2211), tête `afbf14b`. Run : workflow [47650045598](https://github.com/Memorithm/RemoteOps/actions/runs/47650045598), tentative 3, terminé le 12 décembre 2026 à 01:41 UTC sur le Dell T430. Empreintes d'implémentation : réseaux `8211d610b33048e2`, compresseurs `b71006af16c17325`. Résultats sur le Dell dans `~/sml-artifacts/sml-base1-s5h-966eb65f/runs/`, tables complètes dans le journal du job `report`.

## Données

- TRAIN et DEV : manifeste S5h `966eb65f…`, le même que P1 (GB-11) et H-3. TRAIN fait 48 981 fichiers et 1 206 546 716 octets ; DEV fait 9 512 fichiers et 60 256 970 octets.
- EVAL5 : 40 fichiers, 33 609 917 octets, manifeste `2513645d…` (comme H-3).
- EVAL4 : 37 fichiers, 33 559 295 octets, manifeste `a9759d1b…` (comme H-2c).
- Remise à zéro par fichier du manifeste, pour tous les témoins.

## Réseaux (3 graines : 11, 23, 37)

Balayage du taux d'apprentissage {3e-4, 1e-3, 3e-3} sur 32 Mio de TRAIN, jugé sur les 4 premiers Mio du DEV : 3e-3 gagne pour les quatre architectures. Entraînement final : 256 Mio de TRAIN vus (16 384 pas), soit environ un cinquième de ce que P1 a vu (une passe sur tout TRAIN).

| Réseau | Paramètres | BPC EVAL5 | BPC EVAL4 | BPC DEV (4 Mio) | `score_us/octet` | `stream_us/octet` | Entraînement |
|---|---:|---:|---:|---:|---:|---:|---:|
| Transformer T-M | 6 580 992 | **1,320 ± 0,009** | 1,317 ± 0,009 | 1,72 | 695 | ≈ 4 900 | ≈ 7,1 h |
| BitNet B-M | 6 580 992 | 1,471 ± 0,004 | 1,467 ± 0,004 | 1,93 | 910 | ≈ 34 000 | ≈ 10,2 h |
| Transformer T-S | 924 672 | 1,568 ± 0,031 | 1,564 ± 0,030 | 2,07 | 130 | ≈ 1 750 | ≈ 1,7 h |
| GRU-S5h | 1 035 520 | 1,675 ± 0,003 | 1,669 ± 0,003 | 2,46 | 153 | ≈ 380 | ≈ 3,5 h |
| GRU-v1 (historique, données non appariées) | 1 035 520 | 3,223 | 3,208 | — | 163 | 377 | — |

Moyenne ± écart-type sur les graines. Coûts sur un cœur, en PyTorch 2.10 CPU, interpréteur compris : `score_us` évalue par blocs (borne basse), `stream_us` décode un octet à la fois. Le temps de BitNet vient d'une simulation (poids quantifiés à la volée, multiplication flottante), pas d'un noyau ternaire. Entraînement sur 32 fils.

## Compresseurs (un cœur, décompression)

| Compresseur | BPC EVAL5 | BPC EVAL4 | µs/octet | Pic mémoire |
|---|---:|---:|---:|---:|
| lpaq1 -9 | **1,576** | **1,559** | 2,44 | 1,24 Gio |
| bzip2 -9 | 2,021 | 2,004 | 0,042 | 37 Mio |
| xz -9e | 2,035 | 2,015 | 0,012 | 35 Mio |
| zstd -19, fenêtre 2^27 | 2,074 | 2,055 | 0,0015 | 34 Mio |
| zstd -19, dictionnaire TRAIN | 2,110 | 2,091 | 0,0016 | 34 Mio |
| gzip -9 | 2,431 | 2,409 | 0,0045 | 36 Mio |
| PPMd7 ordre 8 | ÉCHEC | ÉCHEC | — | — |

PPMd n'a pas de résultat. Sur EVAL5, l'aller-retour de pyppmd 1.1.0 rend un octet faux (fichier 27, 1 033 230 octets, premier écart à l'octet 139 215), malgré le correctif du bourrage final. Sur EVAL4, le processus a manqué de mémoire sous le surengagement strict du Dell. Le préenregistrement interdit de le remplacer : il est rapporté comme échec.

## SML sur la même échelle

| Moteur SML | BPC EVAL5 | BPC EVAL4 | µs/octet | Source |
|---|---:|---:|---:|---|
| P1 seul | 2,592 | — | 0,86 | H-3 |
| P1 + tête ternaire (graines 11 / 23) | 2,432 / 2,440 | 2,430 / 2,439 (traces) | 1,08 | H-3, H-2c |
| + expert copie | — | 1,927 / 1,906 (traces) | non mesuré | H-2c |

## Lecture

- **Qualité.** À données égales, SML est derrière tous les réseaux entraînés, de 0,76 à 1,11 BPC sur EVAL5, alors qu'il a vu cinq fois plus de TRAIN. Il est aussi derrière lpaq1 (0,86 BPC) et derrière zstd, xz et bzip2 (0,36 à 0,41 BPC).
- **Coût.** SML coûte environ 120 à 850 fois moins par octet que les réseaux mesurés ici, mais cette mesure inclut l'interpréteur Python et n'emploie aucun noyau optimisé. Face aux compresseurs, SML est dominé sur les deux axes : zstd et xz sont à la fois meilleurs et plus rapides, et lpaq1 compresse beaucoup mieux pour un coût du même ordre (2,3 fois plus).
- **DEV plus difficile qu'EVAL.** Tous les réseaux font mieux sur EVAL que sur DEV, comme P1 (3,021 sur tout le DEV contre 2,592 sur EVAL5). DEV mélange Common Corpus, cybersécurité et peS2o ; EVAL4 et EVAL5 ne contiennent que des articles peS2o, le domaine qui domine TRAIN.
- **Graines.** L'écart entre graines reste sous 0,01 BPC, sauf pour T-S (0,03).

Ce que BASE-1 ne dit pas : rien sur la pagination froide, le routage appris ou la profondeur récurrente, qu'aucun moteur mesuré n'emploie ; rien sur l'énergie ; rien hors des articles scientifiques en anglais.

Research only. TEST fermé. NOT_PROMOTED.

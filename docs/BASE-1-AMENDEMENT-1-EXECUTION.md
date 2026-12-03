# BASE-1 — amendement 1 : détails d'exécution

Date : 3 décembre 2026, avant tout run. Ce document précise ce que `BASE-1-TEMOINS-EXTERNES-PREREGISTRATION.md` laissait ouvert. Il ne change aucun témoin, échantillon ni règle. Code : RemoteOps `ops/sml/base1/`, workflow `sml-base1-baselines-dell.yml`.

## Unité de remise à zéro

« Par article » s'entend comme **par fichier du manifeste** (`manifest.eval5.tsv`, `manifest.eval4.tsv`), l'unité à laquelle le moteur SML remet son état à zéro. Chaque compresseur et chaque réseau traite chaque fichier séparément. Le premier octet de chaque fichier coûte 8 bits aux réseaux.

## Budget d'entraînement des réseaux

- **Balayage du taux d'apprentissage** : {3e-4, 1e-3, 3e-3}, 32 Mio de TRAIN vus, graine 11, jugé sur les 4 premiers Mio du DEV S5h. Le meilleur taux par architecture est figé dans `selected.tsv` avant tout entraînement final.
- **Entraînement final** : **256 Mio de TRAIN vus** (16 384 pas de 32 fenêtres de 512 octets), graines 11, 23 et 37, même budget pour les quatre réseaux.
- Recette commune : AdamW (β = 0,9/0,95, décroissance 0,1 sur les matrices), échauffement linéaire sur 2 % des pas puis cosinus jusqu'à 10 %, écrêtage du gradient à 1,0, fenêtres tirées au hasard dans le TRAIN concaténé (ordre du manifeste). Le GRU apprend sur les mêmes fenêtres de 512 octets, état remis à zéro à chaque fenêtre.
- Tailles mesurées : GRU-S5h 1 035 520 paramètres, T-S 924 672 (d = 128, 4 couches), T-M 6 580 992 (d = 256, 8 couches), B-M 6 580 992 (T-M avec couches BitLinear : poids ternaires absmean, activations 8 bits absmax par jeton, gradient passant).

## Évaluation et mesures

- **Qualité** : réseaux évalués avec tous les cœurs (le résultat ne dépend pas du nombre de fils). Transformers en fenêtre glissante de 512 octets, pas de 256 : chaque octet est prédit une seule fois, avec 256 à 512 octets de contexte. GRU en flux continu sur tout le fichier.
- **Coût, un seul cœur**, sur le premier fichier de l'échantillon :
  - `stream_us_per_byte` : décodage réel, un octet à la fois, lot de 1, état ou cache KV conservé, sur 64 Kio. Inclut le surcoût de l'interpréteur Python, déclaré comme tel.
  - `score_us_per_byte` : évaluation par blocs sur 1 Mio, borne basse du coût.
  - **BitNet** : temps mesuré en simulation PyTorch (poids quantifiés à la volée, multiplication flottante), **pas** avec un noyau ternaire. Il n'est pas comparable à bitnet.cpp et sera rapporté comme tel ; la taille rapportée compte les poids ternaires empaquetés sur 2 bits et le reste en f32 (colonne `model_bytes`, aussi donnée pour les autres réseaux en f32).
- **Compresseurs** : bibliothèques Python épinglées (zlib, bz2, lzma, zstandard 0.23.0, pyppmd 1.1.0 pour PPMd7 ordre 8 et 256 Mio), réglages identiques à ceux du préenregistrement. Le conteneur PPMd ajoute 8 octets de longueur par fichier, comptés. lpaq1 est compilé depuis sa source (hachage relevé dans le journal) ; s'il est indisponible, il est rapporté comme tel. Temps de décompression : médiane de 3 passes, épinglé sur un cœur ; mémoire : pic VmHWM d'un processus qui ne fait que décompresser.
- **Dictionnaire zstd** : 112 Kio, appris sur des tranches de 4 Kio des fichiers TRAIN S5h dans l'ordre du manifeste, plafonné à 128 Mio.

## Ordre sur le Dell

Préparation, balayage, entraînements finaux, GRU-v1, puis compresseurs en dernier : les mesures de temps se font sur une machine calme. Estimation : environ 40 h de Dell au total, dominées par T-M et B-M. Le balayage sert de pilote ; si le débit réel rend le budget de 256 Mio intenable, **le budget final est réduit pour les quatre réseaux à la fois avant tout entraînement final**, jamais après, et la réduction est consignée ici.

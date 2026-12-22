# SML-TUTOR A10 • préentraînement incrémental et mémoire

Expérience CPU optionnelle au point d’entrée `crates/sml-tutor/src/bin/sml-tutor-a5.rs`, sur la base A9 `7201fe0387c48ff34727f39e14e226189a6167da`. Aucun transfert de conversations, aucune promotion automatique. Conserver les anciens répertoires pour revenir aux modes `--a8-chat` ou `--a9-chat`. Les fichiers locaux de dialogue et de faits sont en clair.

## Calcul des poids

    bash scripts/a10/verify.sh
    rustc --edition 2021 -O -C overflow-checks=yes scripts/a10/pretrain.rs -o pretrain
    rustc --edition 2021 -O scripts/a10/retention.rs -o retention

Par lot, `pretrain fit` lit sur stdin une suite de longueurs u32 little endian et de textes UTF-8 TRAIN de 3 à 4 194 304 octets, puis un u32 nul obligatoire. Maximum de 2,1 milliards d’octets par lot. Chaque document remet le contexte à zéro. Conserver la sortie binaire, son SHA-256 et la liste ordonnée des documents dans un emplacement privé. Ne jamais agréger deux fois un lot. Le pilote de préparation doit vérifier la provenance, dédoublonner et séparer les partitions avant cette étape. Pour obtenir un instantané par langue, concaténer N lots décompressés et vérifiés sur stdin de `pretrain reduce N` et écrire la sortie dans fr.bin ou en.bin. Pour une mise à jour, recomposer avec l’ensemble des anciens lots et les nouveaux, sans réentraîner les anciens. Ne pas additionner des banques déjà quantifiées.

Chaque langue combine un modèle du prochain octet conditionné par les deux précédents et une projection distributionnelle de 128 dimensions à 131 072 entrées partagées. Chaque mot retenu met à jour deux coordonnées signées de ses trois voisins précédents et réciproquement. Les collisions de hachage et l’absence de désambiguïsation limitent la précision. Les compteurs de lots sont additionnés en 64 bits. Chaque fichier contient un en-tête de 40 octets, les coûts en huitièmes de bit et les vecteurs quantifiés sur un octet signé. La signature de la paire est le SHA-256 de la concaténation des deux SHA-256 hexadécimaux minuscules, français puis anglais, sans séparateur. Conserver cette signature hors des fichiers de poids.

Exécuter `retention ancien.bin candidat.bin bloc1.dev bloc2.dev` sur les mêmes articles DEV, avec le format des longueurs ci-dessus et fin de fichier sans longueur nulle. Le calcul renormalise les probabilités après quantification. Le code de sortie 2 indique qu’au moins un bloc se dégrade. Conserver alors la référence et étudier les pertes. Un gain de compression ne démontre ni compréhension ni gain en dialogue.

## Utilisation

Préparer les banques et le processus CCOS décrits dans [A9](SML-TUTOR-A9.md). Utiliser un répertoire privé dédié, une seule écriture à la fois.

    cargo build --release --locked -p sml-tutor --bin sml-tutor-a5
    bin=target/release/sml-tutor-a5
    args=(a6/science.tsv a6/banks a8/banks ./ccos-a8 broad/out a9 a10/weights "$PIN")
    "$bin" --a10-chat "${args[@]}" ./session-a10
    "$bin" --a10-bench "${args[@]}" ./blind.txt > ./predictions.tsv

- `/learn 2025-03-20 ville = Nice` ajoute une version datée dans facts.a10. Les doublons sont ignorés. Deux valeurs à date égale produisent un conflit conservé. Une date ultérieure permet de préciser un nouvel état sans effacer l’historique.
- `/asof 2025-04-20 ville` consulte le dernier état à cette date. `/recall ville | couleur` réunit au plus huit clés. Une question exacte comme `ville ?` consulte aussi cet historique. La date la plus récente l’emporte, y compris si elle est future. L’historique explicite survit à /reset et /compact. Le plafond est de 8 Mio par session. Cet apprentissage explicite ne modifie pas les poids.
- `/related mot` compare les vecteurs sur les 2 048 derniers passages actifs et affiche jusqu’à cinq voisins avec un score cosinus. `/sources` permet de consulter le classement A9. Les numéros de passage sont locaux et susceptibles de changer au compactage.
- Les questions ordinaires utilisent les seize passages candidats au maximum d’A9. Le reclassement tient compte du rang, de la couverture, du rôle, du coût linguistique et de la proximité distributionnelle. La synthèse extrait jusqu’à trois phrases et les ordonne pour certaines demandes temporelles si elles sont datées. Elle peut juxtaposer des éléments contradictoires. En dialogue courant, une abstention A9 est maintenue et une synthèse vide conserve la réponse A9. La commande explicite `/synth question` montre les extraits sans cette protection. Elle peut répondre à tort quand la référence s’abstient.

## Évaluation comparative

Le même fichier aveugle de 500 cas qu’en A9 est utilisé, avec remise à zéro après chaque question. Aucune annotation ni réponse de référence n’entre dans les prédictions. Les colonnes TSV sont l’ordinal, le nombre de jetons, les cinq sessions A9, A10, A10 sans vecteur, A10 sans coût de trigramme, la réponse protégée A9, la synthèse sur le classement A9, la synthèse complète puis la réponse protégée A10. Isoler l’effet du volume en rejouant le même fichier avec deux signatures différentes. Les sessions sont dédoublonnées. Aucun contrôle de pertinence fondé sur la seule présence d’une sous-chaîne ne constitue un jugement de réponse. Toute régression de rétention, d’abstention ou d’une famille d’évaluation suspend la promotion.

# A17 • Choisir les passages et justifier une réponse en deux étapes

A17 est une option de recherche CPU du binaire `crates/sml-tutor/src/bin/sml-tutor-a5.rs`, sur la [base A16](https://github.com/Memorithm/SML-GENIUS/commit/8bb458427f9bddc2b210272bea122f48f0757753). Les commandes antérieures, le modèle par défaut et le journal A8 restent disponibles. Aucun changement de CCOS-Enterprise, déploiement, service ou apprentissage en ligne.

## Ce que calcule le modèle

Le fichier `align.bin` de 65 828 octets complète les six composants gelés d’A16. Son format, sa taille et son empreinte sont contrôlés au chargement.

- Le classifieur d’opération apprend sur les formulations de `scripts/a17/forms.txt` déclinées en 5 240 exemples par passe. Sept passes estiment les poids de mots et de paires adjacentes pour la somme, la différence de prix, deux comparaisons de prix, deux comparaisons de dates, l’intervalle et le retour au lecteur existant. Les variantes partagent des structures.
- Le classement des phrases et le filtre des extraits sont deux régressions logistiques. L’entraînement emploie huit passes sur la partition T du dérivé A16, 17 329 questions, 148 863 phrases dont 17 045 alignées sur la référence et 70 139 propositions. Le document précédent de la même langue et partition fournit des distracteurs lorsqu’il est différent. Une correspondance textuelle dans une phrase constitue une supervision imparfaite. La partition D de 2 497 questions détermine le seuil en pénalisant une erreur deux fois plus qu’une réussite ne rapporte. Sources du dérivé et exclusions dans le [protocole A16](SML-TUTOR-A16.md).
- Les règles découpent les sujets, rapprochent un lexique limité de variantes et imposent les unités et les sources. La liaison rôle → personne → lieu utilise des formes explicites en français et anglais. Un lieu de résidence, une origine et un lieu de travail sont distincts. Les opérations de calendrier et de montant utilisent le code A16. Les formulations finales et le lexique sont programmés. Le système peut échouer sur des homonymes, des corrections, des événements implicites et des énoncés complexes.

Le lecteur examine jusqu’à 16 passages initiaux, 64 récents et 24 occurrences pour chacun de 12 mots au plus. Une personne identifiée peut apporter 24 occurrences supplémentaires. Seul le début de chaque observation est admissible dans la nouvelle voie. En présence de rôles horodatés dans cette sélection, seuls les messages utilisateur sont retenus. Le classement auxiliaire ajoute un bonus de rang initial et garde jusqu’à 16 passages. Les comparaisons utilisent deux observations distinctes, potentiellement d’une même session. Le budget partagé de 1 024 octets borne les justificatifs, pas le journal ni le coût de recherche. Les contradictions ne sont détectables que dans les données examinées.

## Rejeu hors ligne

Linux x86-64, Rust 1.89.0 et entrées privées autorisées. Le répertoire de sortie doit être neuf. Les corpus, journaux et poids privés ne sont pas publiés. Les commandes partent du dépôt contenant les données aux emplacements du protocole A16.

```bash
bash scripts/a17/replay.sh a16/train.tsv a16/weights a17/fit
(cd a17/fit && sha256sum --strict -c COMPLETE)
cargo test --locked -p sml-tutor --bin sml-tutor-a5
cargo build --locked --release -p sml-tutor --bin sml-tutor-a5
bin=target/release/sml-tutor-a5
args=(a6/science.tsv a6/banks a8/banks a9/ccos broad/out a9 a10/full "$(cat a10/full/PIN)" a11/fit/pointer.bin a12/selector.bin a17/fit 1024)
for m in a16 a17-pair a17-read a17 a17-audit; do
    "$bin" "--$m-bench" "${args[@]}" a9/blind.txt > "$m.tsv"
    cmp <(cut -f1-16 a16.tsv) <(cut -f1-16 "$m.tsv")
done
cmp a17.tsv <(cut -f1-17 a17-audit.tsv)
```

La colonne 17 porte la réponse. Les deux colonnes facultatives de l’audit contiennent les identifiants de passage initiaux puis reclassés, dans l’ordre. Le classement auxiliaire sert à la relecture personnelle. Il n’indique pas quelles phrases ont été utilisées par toutes les voies. Les citations de la réponse, les tours annotés et les sessions sont trois mesures distinctes. Les étiquettes du banc sont réservées au calcul des résultats après inférence.

## Vérification en dialogue

Employer des journaux privés séparés, conservés en clair. Le mode `a17-pair` ajoute uniquement les opérations et les liaisons de faits à A16. Le mode `a17-read` ajoute uniquement la relecture personnelle après abstention. La commande A16 avec ses poids d’origine et son journal témoin effectue le retour arrière.

```bash
for m in a16 a17-pair a17-read a17; do
    "$bin" "--$m-chat" "${args[@]}" "./session-$m" <<'DIALOGUE'
Ma tutrice de chimie est Maëlle.
Maëlle travaille à Dijon.
Mon voisin Charles travaille à Lille.
Où travaille ma tutrice de chimie ?
/reset
Ma tutrice de chimie est Maëlle.
Mon voisin Charles travaille à Lille.
Où travaille ma tutrice de chimie ?
DIALOGUE
done
```

La première question demande la ville et les références aux deux observations pertinentes. La seconde doit être refusée. Un succès sur ces exemples internes ne suffit pas pour autoriser une promotion.

## Mesures internes du 23 décembre 2026

Sur 2 441 questions D avec au moins une phrase alignée, le classement lexical simple et le classement appris mettent une phrase alignée en tête respectivement 1 818 et 1 868 fois. Ce diagnostic ne mesure pas la qualité du texte produit.

Dans la série manuelle historique, A16 réussit 20 demandes sur 40 et A17 en réussit 29. Les quatre relations indirectes réussissent et trois paraphrases sur douze passent. Ces exemples ont été vus pendant le développement. Dans une série interne de 24 questions écrites après gel du binaire, 3 puis 16 réussissent avec les deux références. Après retrait d’une des deux observations, les refus corrects passent de 42 à 46 sur 48. Les variantes sont corrélées.

Sur LongMemEval-S, les 121 questions multisessions passent de 26 à 55 cas où les cinq premiers passages couvrent tous les tours annotés, avec 31 gains et deux pertes. Le lecteur auxiliaire écarte aussi des messages pertinents de l’assistant. Sur les 470 questions avec référence, la couverture complète à cinq passe de 239 à 255 et celle à seize de 313 à 292. Le classement historique reste disponible. La correspondance exacte normalisée, mesure interne limitée, progresse seulement de 35 à 36 sur 470 et reste nulle sur les 121 questions multisessions. Les 30 refus attendus sont conservés. Une évaluation indépendante reste nécessaire.

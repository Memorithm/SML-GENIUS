# A25 et A26 • Preuves réservées et lecture des dates

Memorithm, 23 décembre 2026. Profil CPU expérimental, activation explicite.
La référence est [A24](SML-TUTOR-A24-E8.md) à la [fusion de #1328](https://github.com/Memorithm/SML-GENIUS/commit/6d399619ef1dd863ab94e3d8a218e2348d538ea1).
Le moteur reste épinglé à [Iris E8](https://github.com/Memorithm/CCOS-Enterprise/blob/36b20924793fcf13c6ee2312709634fcd66ef93c/docs/E8_COMPOSABLE_MEMORY_FACETS.md).

## Installation locale et retour arrière

Dans un espace de travail privé, utiliser des chemins absolus pour les variables ci-dessous. Le SHA-256 attendu doit provenir d'une source de confiance indépendante du fichier. Le modèle A24 reste intact. Le nouveau fichier doit être absent au départ.

```bash
cargo build --locked --release -p sml-tutor --bin sml-tutor-a5 --bin sml-ccos-image
target/release/sml-ccos-image upgrade-time "$A24" "$PIN_A24" "$A26"
bash scripts/a26/check.sh target/release/sml-tutor-a5 "$A26" "$NOUVEAU_DOSSIER"
```

Le chargeur SMGCC003 reprend les 17 sections précédentes et ajoute une section de leçons de chronologie, vérifiée après relecture. La table est dérivée hors ligne par SML-Tutor. Chaque indice lexical doit désigner une opération unique sur deux paires disjointes de dates synthétiques. Une collision, une modification de règle ou un contrôle manquant annule la leçon. Il s'agit d'une petite table supervisée et de règles de lecture Rust. Les poids linguistiques et POSIT sont inchangés. Le fichier ne contient ni journaux personnels, ni identités de locataires, ni autorisations. L'épinglage d'un contenu reste distinct de l'authentification de son éditeur.

Avec le binaire du lot, utiliser `--a26-read IMAGE SHA MODE LARGEUR OCTETS JOURNAL` ou revenir à `--a25-read`, `--a24-read` ou au couple image et binaire A24 conservé. Les profils actifs A26 exigent les leçons. Le mode `off` court-circuite les deux changements. Les modes `e p a ep ea pa epa` partagent le lecteur temporel A26. Le témoin `oracle` utilise le même plafond et reçoit les passages annotés dans son journal dédié. Seules les procédures nécessaires au calcul y sont activées. Pour isoler le lecteur, comparer aussi A25 et A26 à masque égal. La comparaison brutale de `off` et `epa` ne mesure pas l'effet causal des trois facettes.

## Ce qui change

- A25 réserve les corps déjà sélectionnés avant l'extension d'un épisode implicite, selon les deux contraintes de place. Les versions, objections et chaînes annotées gardent leurs propres contrôles. Cette garantie concerne la sélection initiale des épisodes implicites.
- A26 reconnaît des demandes explicites de citation datée. Il examine les listes inversées des mots de la citation et exige une couverture complète des tours utilisateur candidats. Plus de 4 096 entrées dans la liste la plus rare, des fragments, un journal annoté incompatible ou un dépassement de 16 références ou du budget font refuser cette voie. La date de message est validée séparément de la date d'événement. Deux jours distincts imposent une demande explicite de première ou de dernière mention.
- Pour les durées, le lecteur requiert deux observations compatibles sur le même objet, des dates dans le bon ordre et les preuves des deux bornes. Pour une quantité courante, une fréquence ou une habitude, il utilise les déclarations visibles, le rôle et la date. Les conflits non tranchés, retraits identifiés et quantités provisoires font suspendre la réponse. Les formulations non reconnues et les preuves absentes du contexte restent des causes d'erreur.
- Aucun serveur n'est requis. Les avis POSIT et analogies candidates ne valident pas une date ni un fait. Une procédure ne donne aucun droit d'action. Les journaux du banc sont réputés admis par l'hôte. Ils ne constituent pas une frontière de sécurité entre locataires.

## Rejeu et portée

`scripts/a26/check.sh` fabrique les cas industriels et temporels, rejoue les scénarios de pression A25, compare les résultats hors temps avec les empreintes de contrôle, compare OFF à A24 et redémarre le processus. Un pin erroné doit interrompre le chargement. Les scores reposent sur le [correcteur commun](../scripts/a24/score.py). La lecture d'un journal vérifié après redémarrage ne prouve pas la récupération d'un service après panne.

Sur les hôtes admis, les générateurs `variants.py`, `updates.py` et `blind.py` s'exécutent avec Python 3.11+ dans un dossier vide. Chaque générateur reçoit le chemin du dossier en premier argument. Les lots sont synthétiques, appariés par langue. Ne pas les utiliser comme preuve de généralisation après correction. Pour un journal privé LongMemEval-S déjà autorisé, `histories.py` prend le dossier contenant `long.in` puis le dossier vide. Il contrôle l'empreinte d'entrée, exclut les 100 premiers indices et chaque cinquième historique, puis sélectionne vingt historiques selon les occurrences et le budget. Les questions dérivées restent distinctes des 500 questions d'origine. Le contrôle `turns.py` compare le tour et la session même en présence d'un écho.

```bash
mkdir -m 700 "$CAS" "$MESURES"
python3 -I scripts/a26/variants.py "$CAS"
for mode in off e p a ep ea pa epa oracle; do
    python3 -I scripts/a26/run.py "$BIN" "$A26" "$PIN_A26" "$CAS" "$MESURES" variants a26 "$mode" 2 1024
done
python3 -I scripts/a24/score.py "$CAS" "$MESURES" variants 2 1024
```

Pour les mentions, remplacer le générateur et le nom du lot, puis exécuter `python3 -I scripts/a26/turns.py "$CAS" "$MESURES" 2 1024 off epa oracle`. Les fichiers bruts restent dans le périmètre autorisé. Les scores sur LongMemEval-S utilisent une égalité normalisée interne et un indicateur séparé pour les citations exactes, sans juge génératif. Une unité indexée ne donne aucune place supplémentaire au lecteur, qui reste borné à 1 024 octets de preuves au maximum.

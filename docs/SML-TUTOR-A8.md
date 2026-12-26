# A8 • Dialogue persistant de 2 097 152 jetons

SML-GENIUS, chemin expérimental du binaire sml-tutor-a5. Base 5816f96d4a888b75864346c72f961d504bf3ddf7. Les commandes A7 restent disponibles et les répertoires de session sont distincts.

## Exécution locale

Utiliser Rust 1.89.0 et le fichier [retrieval.rs de CCOS-core](https://github.com/Memorithm/CCOS-core/blob/fd17a2697a3b32ae52f948e03b3affeac5bc2715/src/retrieval.rs) fourni par un utilisateur autorisé, selon la licence PolyForm Noncommercial 1.0.0. Les scripts contrôlent le blob Git de ce fichier avant compilation. Les données A4 et les banques A6 sont décrites dans [A6](SML-TUTOR-A6-LANGUAGES.md). Fournir des sorties neuves pour fit et score.

Définir `CCOS_RETRIEVAL_RS` avec le chemin absolu de cette copie autorisée de `retrieval.rs`. Le script en vérifie la révision.

    cargo build --locked --release -p sml-tutor --bin sml-tutor-a5
    bin=target/release/sml-tutor-a5
    bash scripts/a8/build-ccos.sh "${CCOS_RETRIEVAL_RS:?indiquer le fichier CCOS-core autorisé}" ./ccos-a8
    bash scripts/a8/check-ccos.sh "${CCOS_RETRIEVAL_RS:?indiquer le fichier CCOS-core autorisé}"
    "$bin" --a8-fit science.tsv donnees/train.bin A8
    "$bin" --a8-score science.tsv A6/banks A8 donnees/dev dev.tsv
    "$bin" --a8-chat science.tsv A6/banks A8 ./ccos-a8 session-privee

Saisir une déclaration par ligne et terminer les questions par ?. Les déclarations sont recherchées par passages de 512 caractères avec 64 de recouvrement. Le dernier extrait assistant aide à interpréter certains pronoms. Une nouvelle déclaration clé = valeur remplace la précédente de même clé dans la session. Une note sauvegardée reste indépendante. Le moteur produit un extrait ou une abstention. Les jetons suivent [A7](SML-TUTOR-A7.md), avec deux rôles et deux fins de message par tour. La limite inclut la question, puis la réponse. Les plus anciens tours complets sortent en premier.

## Stockage et confidentialité

A8 conserve par défaut la conversation sur disque. Un répertoire privé local de confiance par conversation, accessible à un seul utilisateur. Les données sont en clair. Le verrou exclusif protège contre deux processus A8 simultanés. Les sommes de contrôle détectent les erreurs de chaque enregistrement, sans authentification ni protection contre la suppression d’enregistrements entiers. Un enregistrement partiel interrompt la reprise. Sauvegarder le journal avant toute réparation. Un arrêt brutal peut nécessiter la restauration de la dernière sauvegarde.

- /usage affiche le nombre de jetons actifs.
- /save texte conserve une note en dehors de la fenêtre. Limites de 4096 notes et 4096 jetons par note avec quota de stockage.
- /compact réécrit le journal avec les notes et les seuls tours actifs. Avant cette opération, les tours évincés peuvent rester physiquement sur disque.
- /reset réécrit le journal en ne conservant que les notes. Pour un effacement intégral, retirer le répertoire privé une fois le processus arrêté. Aucun effacement sécurisé des supports ou sauvegardes n’est garanti.

Le journal index.a8 contient les tours, les coûts en jetons et les fréquences par passage. Chaque ajout est synchronisé avant réponse. À la réouverture, A8 lit le journal et reconstruit les listes inversées en mémoire à partir des fréquences enregistrées sans retokeniser les textes. Le compactage automatique intervient au seuil de 384 Mio. Les écritures sont refusées si la taille reste excessive. Un fichier très volumineux peut nécessiter beaucoup de RAM.

## Apprentissage et recherche

Le calcul TRAIN reprend les six tables A7 et ajoute une table de 2^20 fréquences documentaires de triplets ordonnés. Un triplet exact partagé par la requête et le passage contribue au reclassement selon sa fréquence. Les collisions restent possibles. Le reçu A8_COMPLETE est nécessaire. Le score DEV mesure le prédicteur local jusqu’à 256 octets, inchangé. Il ne valide pas les triplets ni le rappel conversationnel.

Le processus CCOS reste vivant pour une session. A8 maintient les listes inversées, retire les passages évincés et projette les seuls termes demandés vers le calcul BM25 de CCOS. Les longueurs des passages correspondants, l’effectif global et la longueur totale sont préservés. Le moteur sélectionne au plus 16 candidats. Le travail de projection dépend de la fréquence des termes et alloue deux vecteurs de taille proportionnelle au nombre de passages. Le test check-ccos.sh compare les scores au calcul exhaustif A7. Les notes ne constituent pas une archive validée de 100 millions de jetons. Aucun changement de production. Pour revenir à A7, utiliser --a7-chat avec son propre processus de recherche et son répertoire de notes.

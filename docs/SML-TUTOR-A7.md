# A7 • Dialogue extractif bilingue

Chemin de recherche du binaire Rust sml-tutor-a5. Base SML-GENIUS b2d5dc9b7c781ef692e3e544b19db9572527687e. A6 reste le chemin de référence. Aucun changement de production. Les banques privées A6 et le manifeste science.tsv sont décrits dans [A6](SML-TUTOR-A6-LANGUAGES.md).

## Reproduction

Utiliser Rust 1.89.0 et le fichier src/retrieval.rs de [CCOS-core](https://github.com/Memorithm/CCOS-core/blob/fd17a2697a3b32ae52f948e03b3affeac5bc2715/src/retrieval.rs), dans le respect de sa licence PolyForm Noncommercial 1.0.0. Le script vérifie le blob Git et compile localement le type Scored sans sérialisation, le classement et l’index BM25. Le processus de recherche reçoit les passages en clair sur son entrée standard. Fournir uniquement le binaire local de confiance. Aucun service externe ni modèle dense.

Définir `CCOS_RETRIEVAL_RS` avec le chemin absolu de cette copie autorisée de `retrieval.rs`. Le script en vérifie la révision.

    cargo build --release --locked -p sml-tutor --bin sml-tutor-a5
    bin=target/release/sml-tutor-a5
    bash scripts/a7/build-ccos.sh "${CCOS_RETRIEVAL_RS:?indiquer le fichier CCOS-core autorisé}" ./ccos-a7
    "$bin" --a7-fit science.tsv donnees/train.bin A7
    "$bin" --a7-score science.tsv A6/banks A7 donnees/dev dev.tsv
    "$bin" --a7-bench science.tsv A6/banks A7 ./ccos-a7
    "$bin" --a7-chat science.tsv A6/banks A7 ./ccos-a7 notes

Les sorties de formation et de validation doivent être neuves. Un répertoire privé de notes par utilisateur. Exemple de session sur l’entrée standard, un message par ligne.

    Le projet Orion avance à Nice.
    Où avance Orion ?
    Et lui ?
    /usage
    /save Le bureau permanent se trouve à Lille.
    /reset
    Où se trouve le bureau permanent ?

## Quatre mémoires

1. Les tables 128 et 256 prolongent la chaîne A6 sur TRAIN uniquement. La clé complète est vérifiée. Le champ de profondeur nul de l’en-tête SML-A7-1 code 256. La perte mixte FR/EN est mesurée par document sur DEV. Le dialogue utilise la vraisemblance conditionnelle des derniers octets de la requête après chaque passage récupéré. Les correspondances longues exactes restent rares.
2. Chaque langue a une table de 2^20 compteurs hachés de mots et de paires adjacentes. Les collisions sont possibles. Les fréquences pondèrent les correspondances lexicales. Les paires ne constituent pas une ontologie.
3. Chaque tour contient deux rôles et deux fins de message. Un jeton texte regroupe au plus huit scalaires Unicode alphanumériques ou huit espaces blancs. Chaque ponctuation compte séparément. La limite de 262144 inclut la question et les marqueurs. La réponse entraîne si nécessaire une seconde éviction par tours complets. La recherche relit les déclarations et extraits antérieurs en passages de 512 caractères avec 64 de recouvrement. Une question finit par ?. Quelques pronoms rappellent le dernier extrait. Une déclaration clé = valeur supplante une ancienne déclaration de même clé dans la session. CCOS propose 16 passages. Les quatre premiers termes informatifs de la question doivent figurer dans le passage. Le score ajoute à BM25 les poids lexicaux et retranche 0,01 fois le coût conditionnel en bits par octet. Ce coefficient est expérimental.
4. Seul /save écrit une note sur disque. Le contenu est en clair, contrôlé par empreinte à la relecture. Limites de 4096 notes, 4096 jetons par note et 16 Mio au total. /reset vide seulement le dialogue. Ces notes sont consultables hors fenêtre. Les corrections de session ne remplacent pas les notes archivées. Utiliser un répertoire local privé sans écrivains concurrents.

## Contrôles et limites

Le banc interroge deux faits à cinq positions parmi des distracteurs. Le compteur comprend les marqueurs réservés avant émission de la réponse. Recent examine les 16 premiers passages en ordre de récence sans BM25. NoWords retire les fréquences et NoLocal le coût local. Full active tout. Les durées excluent le chargement. Les cas synthétiques ne démontrent ni compréhension générale, ni attention dense, ni équivalence avec un tokenizer BPE tiers. Le moteur cite un extrait ou s’abstient. Les synonymes, négations, ambiguïtés et contradictions restent difficiles. La mémoire de session cesse à la fermeture. Aucune certification ni promotion. Pour revenir à A6, conserver les banques A6 et utiliser --a6-score.

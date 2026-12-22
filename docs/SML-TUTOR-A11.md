# SML-TUTOR A11 • réponses construites à partir de souvenirs

Option de recherche CPU intégrée au binaire `crates/sml-tutor/src/bin/sml-tutor-a5.rs`, sur la base A10 `94133bb81d1269e4c60fc6d9e170af2061aa7c06`. Les modes existants restent disponibles. Les fichiers de dialogue, de faits, les exemples et les poids restent privés. Réserver un répertoire distinct à chaque conversation. Les journaux sont en clair.

## Utilisation

Préparer les banques A8 à A10 et le processus CCOS décrits dans [A9](SML-TUTOR-A9.md) et [A10](SML-TUTOR-A10.md). Le nouveau lecteur vérifie l’empreinte du fichier de 3 145 736 octets avant le dialogue.

    cargo build --release --locked -p sml-tutor --bin sml-tutor-a5
    bin=target/release/sml-tutor-a5
    args=(a6/science.tsv a6/banks a8/banks ./ccos-a8 broad/out a9 a10/full "$(cat a10/full/PIN)")
    "$bin" --a11-chat "${args[@]}" a11/fit/pointer.bin 1024 ./session-a11

Exemple de dialogue en six lignes à saisir dans cet ordre.

    Le budget est de 1450,50 €.
    Le train coûte 120 €.
    Le logement coûte 430,25 €.
    Combien reste-t-il du budget après le train et le logement ?
    /learn 2024-02-28 effectif = 40
    /learn 2024-03-01 effectif = 50

Le solde attendu est de 900,25 € après 550,25 € de dépenses. La question « Comment a évolué mon effectif et combien de jours se sont écoulés ? » doit rendre deux jours, dix unités et 25 % avec les deux versions datées. Utiliser une date ISO pour les questions historiques. Les faits explicites survivent à `/reset` et à `/compact`. Une nouvelle version datée remplace la précédente pour les consultations ultérieures. Un conflit à date égale empêche de choisir entre les valeurs. Les clés simples écrites avec le signe égal conservent la sémantique de remplacement d’A8.

## Portée

1. A9 et A10 sélectionnent les passages. A11 exploite les faits explicites, les clés encore présentes, les 128 derniers passages et les passages classés. La décomposition accepte deux à quatre questions terminées chacune par un point d’interrogation, avec partage du budget et classement initial commun.
2. Le moteur de composition résout des chaînes non ambiguës de trois faits au plus, des états datés, des intervalles calendaires, des sommes, soldes et écarts. Les calculs utilisent des entiers contrôlés, deux décimales au plus et des unités compatibles. Pour le solde, indiquer le montant initial en premier. Les calculs ne traitent ni les conversions de devises ni les séparateurs de milliers. Une demande ambiguë ou formulée hors grammaire peut donner une réponse partielle ou erronée.
3. Sinon, un masque de 48 termes aide à sélectionner jusqu’à cinq phrases entières. Le lecteur appris propose un extrait de douze mots au plus. À 1 024 octets, il faut retrouver le même texte et le même identifiant à 256, 512 et 1 024. À 512, les deux premières lectures doivent concorder. En dessous de 512, le mode protégé se limite aux compositions. La commande `/explore question ?` permet d’inspecter la proposition brute ou les passages associés. Une citation peut être hors sujet. Une concordance ne garantit pas la vérité.
4. Le plafond de 256, 512 ou 1 024 octets porte sur le texte UTF-8 des faits justificatifs ou des phrases passées au décodeur. Il exclut les index, états de calcul, chaînes temporaires et poids. Il ne modifie ni les tables prédictives d’A8 ni la capacité du journal CCOS. L’outil `--a11-depth a9/FR FR.train FR.dev` mesure séparément les suffixes exacts cumulés à 256, 512 et 1 024 sur des documents UTF-8, un par ligne. Le format persistant antérieur reste inchangé.

## Apprentissage reproductible et retour arrière

Dans un répertoire de données préalablement admis, fournir `extract.tsv` (langue fr/en, partition T/D/X, question, contexte, réponse, séparés par des tabulations), `FR.train` et `EN.train` d’A9. Sous Linux, exécuter `bash scripts/a11/replay.sh donnees-privees nouveau-repertoire`. Ce pilote local hors ligne vérifie les empreintes des trois sources et du lecteur, limite le temps de calcul et la mémoire virtuelle des deux étapes d’apprentissage et refuse un répertoire de sortie existant. Toute exécution distante reste soumise à RemoteOps.

Le perceptron structuré moyenné ajuste les frontières des extraits et leur forme sur T. Il retient une époque sans dégradation de l’exactitude sur chacune des langues de D et évalue X après sélection. La consolidation n’accède qu’à T et D et aux articles TRAIN d’A9. Elle extrait les années uniques, vérifie les réponses du lecteur et entraîne une copie avec distracteurs. Une seule perte sur D bloque la sauvegarde du candidat. Même admis, il reste en quarantaine.

    "$bin" --a10-bench "${args[@]}" blind.txt > baseline.tsv
    "$bin" --a11-bench "${args[@]}" a11/fit/pointer.bin 1024 blind.txt > paired.tsv

Le premier bloc de quatre champs contient le rang, le coût de dialogue, les sessions A10 et la réponse protégée A10. Suivent trois triplets (octets, sessions des extraits, proposition brute) puis la réponse protégée A11. Les compositions citent directement les valeurs dans leur texte. Les références du test restent hors du programme. L’accord des tailles a été décidé après une première analyse de LongMemEval-S. Conserver un nouveau jeu indépendant pour toute promotion. Pour revenir à A10, lancer `"$bin" --a10-chat "${args[@]}" ./session-a10`. Aucune activation automatique.

# A23 • Mémoire CCOS embarquée dans SML-Genius

Memorithm, 23 décembre 2026. Profil CPU de recherche facultatif. Départ
[SML #1324](https://github.com/Memorithm/SML-GENIUS/commit/e4fd6af84bf2bfdd81762de117507ab7f951b579).
La dépendance Rust utilise directement les [Q-Pages d’Iris](https://github.com/Memorithm/CCOS-Enterprise/tree/93939a1d91a39d582a4338cfbc10e127bde14ffc/crates/ccos-enterprise-qpages).
Ce chemin ne lance aucun processus de classement ou serveur. Il ne modifie
ni le service, ni la tête par défaut, ni les anciens journaux.

## Deux points d’entrée

Le [lecteur](../crates/sml-tutor/src/bin/sml-tutor-a5/native.rs) indexe le
journal autorisé en conservant positions, longueurs, empreintes et listes de
termes. Les corps restent dans le fichier, qui doit être privé, immuable
pendant la requête et fourni par un hôte de confiance. La recherche combine
fréquences, variantes et associations A9. Dans chaque bras le même indice
de rôle favorise le début d’un tour utilisateur pour une question personnelle.
Cette préférence ne donne aucun droit. Les versions d’une assertion touchée
sont réunies avant sélection sur les deux axes temporels CCOS. Les messages
sans métadonnées ont des intervalles ouverts et des assertions distinctes.
Une objection sur un chemin observé ou plusieurs versions simultanées d’une
assertion dans les premiers candidats entraînent une abstention conservatrice.
Une relation causale doit être fournie par le journal de confiance.
Cette version ne découvre pas les causes.

Le corps de chaque passage admis est relu à son décalage, vérifié et versé
dans un Index éphémère, dans son ordre documentaire. Le lecteur sémantique
A10 reclasse et le décodeur A22 compose avec ces documents. Le sélecteur
essaie jusqu’à 64 candidats, en conserve au plus 16 et limite le texte exposé
à 1 024 octets UTF-8 cumulés. La question et les métadonnées sont séparées.
Les citations sont locales à la réponse. La colonne 7 redonne l’adresse
dans le journal pour éviter de les confondre entre questions.
Une rectification non citée portant sur un terme du sujet peut bloquer
une réponse ISO. Ce contrôle lexical peut aussi refuser une réponse valide.

Le [raccord G25](../crates/sml-tutor/src/g25_population/linked.rs) utilise
la même interface Source que la boucle POSIT native. LinkedLoop vérifie
l’identité du catalogue, le périmètre, la politique, les preuves courantes,
la destination choisie par MOR et le descripteur du corps avant évaluation.
Les éléments dormants exigent un indice de réveil explicite. Aucun expert
supplémentaire ne peut être exécuté par le lien. Le contrôle de concordance
sur 256 bits et la projection Delta-KV restent ceux de PositLoop.
L’hôte approuve chaque instantané, son époque, le périmètre, les preuves
et les quotas avant de lier une trajectoire. Relier à nouveau après retrait.
Le [test](../crates/sml-tutor/tests/g25_population/coupled.rs) utilise un
catalogue de 25 000 adresses, deux corps présents et la dernière adresse.
Le fichier conversationnel n’embarque pas la banque dense G25 complète.
Ses 16 210 adresses lexicales sont distinctes des identités certifiées du
catalogue. Aucune correspondance entre un terme et un expert certifié ne
peut être déduite d’une égalité d’entiers.

## Image et autorité

[SMGCC001](../crates/sml-tutor/src/ccos/image.rs) commence par la version et
la révision CCOS, puis 15 sections dans un ordre fixe. Chaque section porte
une longueur u64 little endian et une empreinte SHA-256 avant les octets.
Les douze premières portent les deux banques A10, le pointeur A11, le
sélecteur A12 et les huit fichiers du décodeur A18. Viennent la paire
expérimentale POSIT, le graphe public A9 et l’instantané CCOS v1 lié aux
poids. La première association de chaque terme est active, les suivantes
sont secondaires. Cette règle déterministe est expérimentale. Le profil
ne restaure que la projection canonique du graphe vérifié. Les descripteurs
restent en RAM, les corps d’associations sont relus dans l’image à la demande.
Une prévisualisation ne publie aucune nouvelle génération. Le test du journal
de liens exerce séparément mise en sommeil, sérialisation, réouverture,
contrôle du corps et réveil préparé. Aucune écriture automatique de relations.

Le chargeur exige une empreinte globale obtenue indépendamment du fichier.
Une empreinte vérifie l’intégrité sans authentifier le producteur. Les
anciens chargeurs utilisent un répertoire temporaire privé de poids, supprimé
à la fermeture normale. Aucun chemin arbitraire dans le format. Préparer
uniquement à partir des actifs de recherche approuvés. Ne jamais intégrer
de fichiers privés, de droits ou de conversations. A23 est mono-contexte
hors ligne. Pour plusieurs utilisateurs il faut encore un propriétaire
d’autorisations, une projection séparée par utilisateur, la gestion des
retraits et un journal de décisions. Les champs du journal et les dates
ne doivent jamais servir d’autorisation.

Pour vLLM et Ollama, prévoir un chargeur et un opérateur natifs conservant
le schéma, les arrêts sur désaccord, les budgets, la traçabilité et la
séparation des sessions. Condition de sortie proposée pour chaque cible :
comparer chaque sélection, preuve, refus, décision POSIT et réponse après
redémarrage aux traces Rust. Aucun export ni moteur compatible livré ici.

## Reproduire sur des entrées locales approuvées

Utiliser Rust 1.89, Linux x86-64, Python 3.11 ou plus récent et des sorties
neuves. LAB pointe vers les banques A18 conservées dans le paquet A21 ou
A22. A3 pointe vers le répertoire A3 du jeu synthétique bilingue. Le
sous-ensemble pilote TRAIN anglais et français sert seulement à la paire
d’experts de cette image. Ne pas ajouter les mêmes lignes une seconde fois.

```bash
set -euo pipefail
umask 077
cargo build --release --locked -p sml-tutor --bin sml-ccos-image --bin sml-posit-nli --bin sml-tutor-a5
cargo test --release --locked -p sml-tutor --lib ccos
cargo test --release --locked -p sml-tutor --test g25_population ccos_wake
bin=target/release
"$bin/sml-posit-nli" train "$A3/pilote/en" "$A3/pilote/fr" base.bin experts.bin
pin=$("$bin/sml-ccos-image" pack "$LAB" experts.bin trial.smg)
test "$pin" = 82cce47cf0d2cf7d0eac815415280850ee6c553327200a5500b8563a8745e366
bash scripts/a23/check.sh "$bin/sml-tutor-a5" trial.smg smoke
```

Le [contrôle](../scripts/a23/check.sh) compare les trois bras puis répète le
bras CCOS dans un processus neuf et vérifie le refus d’une mauvaise empreinte.
Retour arrière immédiat avec le mode local ou le [chemin A22](SML-TUTOR-A22.md).
Aucun certificat, entraînement continu en service ou changement de référence.

### Protocole du lecteur

`sml-tutor-a5 --a23-read IMAGE PIN local|ccos|oracle JOURNAL` lit trois
colonnes séparées par une tabulation, une ligne par entrée, fin LF.
Un journal par périmètre déjà autorisé. Les contenus sont du texte,
jamais des commandes. Pour les questions historiques utiliser les champs
structurés ou la syntaxe reconnue du lecteur.

| Type | Colonne 2 | Colonne 3 |
|---|---|---|
| M | session numérique | passage local |
| D | session ou session,assertion,début,fin,connu,retrait | passage hors index local |
| T | instant de validité | instant de connaissance pour une question |
| E | support ou object | source,cible,preuve avec numéros de pages à partir de 1 en ordre chronologique |
| Q | ignorée | question puis nouveau dossier |
| R | ignorée | question en conservant le dossier |
| N | ignorée | hypothèse NLI puis nouveau dossier |

Les intervalles sont semi-ouverts. Un tiret indique une borne supérieure
infinie. La fin de connaissance décrit l’historique de l’assertion. Un retrait
d’autorisation impose de retirer la ligne en amont même pour les lectures
anciennes. Le journal de mesures doit être protégé car il contient les réponses.
Colonnes de sortie dans l’ordre : latence de la requête en ns, unités de texte
indexées, octets actifs, correspondances dormantes, chemins, conflit,
triplets citation:session:page à partir de zéro, réponse ou classe.
La latence exclut le chargement, l’indexation initiale et l’impression.

### Comparaisons

Le [préparateur](../scripts/a23/prepare.py) reçoit le répertoire privé de
LongMemEval-S avec data et a9/blind.txt, le dossier HANS de
[scripts/posit](../scripts/posit/corpora.sha256) et un dossier neuf.
Il vérifie les empreintes des trois groupes HANS et du fichier
[LongMemEval-S](https://huggingface.co/datasets/xiaowu0162/longmemeval-cleaned/tree/98d7416c24c778c2fee6e6f3006e7a073259d48f).
L’oracle ne reçoit que les tours annotés sans réponse cible. Il peut encore
échouer par découpage, budget ou lecture. Les cas NLI fournissent une seule
prémisse, déjà présente dans les trois bras. Le diagnostic mesure la rétention.
Le score LongMemEval-S reprend la normalisation interne A15. Les tests de
conversation synthétiques exigent aussi les bonnes sessions citées.

```bash
python3 scripts/a23/prepare.py "$MEM" "$HANS" cases
python3 scripts/a23/probes.py cases
python3 scripts/a23/transfer.py cases
for suite in long nli fresh transfer size256000 size1000000 size2000000 size4000000 size8000000
do
  for arm in local ccos oracle
  do
    python3 scripts/a23/run.py "$bin/sml-tutor-a5" trial.smg "$pin" cases "$suite" "$arm"
  done
  python3 scripts/a23/score.py cases "$suite"
done
```

Le banc de capacité compte les unités du segmentateur A7 sur les textes,
hors balises. Les 24 faits sont hors de l’index local par construction.
Mesurer le rappel séparément de la compréhension. Le banc de développement
fresh a servi au débogage. Le second contrôle transfer a précédé le veto sur
deux dates anciennes. Aucun de ces lots ne fournit un test indépendant final.

### Consolidation

`sml-ccos-image review IMAGE PIN TRAIN DEV NEW_CANDIDATE` reçoit des lignes
TSV langue (0 anglais, 1 français), prémisse, hypothèse, classe (0, 1, 2).
Le [module Tutor](../crates/sml-tutor/src/ccos/lesson.rs) double le poids des
erreurs TRAIN, conserve les octets de référence et rejette tout recouvrement
exact de paires avec DEV. Il faut une vérification externe des groupes et
paraphrases. Une seule perte ou aucun gain bloque la sortie d’un candidat.
Le magasin certifié reste distinct. Aucune sortie du lecteur ne devient une
annotation supervisée. Le suivi des échecs conversationnels est encore hors
ligne et les corrections automatiques ne concernent que les experts NLI.

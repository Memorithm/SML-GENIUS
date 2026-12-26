# Lecteur épisodique • raisonner sur plusieurs sessions

Memorithm, 24 décembre 2026. Profil CPU expérimental, activation explicite, désactivé par défaut.
Base : [A26](SML-TUTOR-A26-CHRONOLOGIE.md), révision `64eb24d` (#1331). Point d'entrée : `sml-tutor-a5 --episodic-read`. Module : `sml_tutor::episodic`. Interface : le journal A23 existant, une ligne par observation, puis une question `Q` ou une hypothèse `N`.

Le lecteur répond en premier. Quand il s'abstient, la chaîne précédente (A23 ou A26, avec ses 25 000 experts POSIT, CCOS et les Q-Pages) garde la question. Les lignes typées, arêtes, horloges et annotations revues restent entièrement à CCOS. Les poids de référence, les images A23 à A26 et les quatre commandes de lecture antérieures sont inchangés.

## Pourquoi un nouveau lecteur

Trois limites venaient de la structure du lecteur et non de ses réglages :

- L'encodeur d'inférence réduisait les 30 000 paires HANS à 20 encodages distincts. Même avec un oracle par encodage, le score plafonnait à 18 243.
- La lecture copiait un passage. Sur les 470 questions répondables de LongMemEval-S, 184 réponses figurent mot pour mot dans les preuves et 296 demandent au moins deux tours. Fournir les bonnes preuves ne donnait que 44 réussites strictes sur 470, contre 41 sans facettes : la mémoire n'était pas le facteur limitant.
- Aucune opération ne reliait des faits de sessions différentes : pas de somme, d'ordre, de durée calculée ni de correction appliquée au bon énoncé.

## Ce qui change

| Partie | Rôle |
|---|---|
| `memory`, `calendar`, `quantity` | Énoncés datés par session, auteur, dates relatives, unités, familles de mots |
| `plan`, `reason` | Une opération explicite par question : valeur courante, valeur à une date, durée, ordre, somme, différence, décompte, unanimité, refus |
| `signature`, `kinds` | Sens des mots en signatures booléennes de 256 bits et catégories communes au français et à l'anglais |
| `syntax`, `roles` | Analyse syntaxique orientée, puis qui fait quoi (passif, relatives, coordination, négation) |
| `reader` | Choix d'un passage par votes entiers |
| `inference` | Preuve par les rôles, puis votes entiers : suit, ouvert, contredit |

Toutes les parties apprises sont des votes entiers sur des observations booléennes. Il n'y a ni attention, ni matrice d'embeddings, ni dépendance ajoutée. Le choix de l'opération et les règles de calcul sont écrits à la main : ils ne sont pas appris.

## Utiliser, comparer, revenir en arrière

```bash
cargo build --locked --release -p sml-tutor --bin sml-tutor-a5
target/release/sml-tutor-a5 --episodic-read "$A26" "$PIN_A26" "$LECONS" "$PIN_LECONS" epa "$JOURNAL"
target/release/sml-tutor-a5 --episodic-read - - "$LECONS" "$PIN_LECONS" ccos "$JOURNAL"   # moteur seul
target/release/sml-tutor-a5 --a26-read "$A26" "$PIN_A26" epa 2 1024 "$JOURNAL"           # retour à A26
bash scripts/episodic/check.sh target/release/sml-tutor-a5 "$A26" "$LECONS" "$NOUVEAU_DOSSIER"
```

Dans un journal, `Q` et `N` vident la mémoire après la réponse. Pour la conserver après une question et après un redémarrage, voir [la mémoire durable](SML-TUTOR-MEMOIRE-DURABLE.md).

`local`, `ccos` et `oracle` utilisent A23 comme repli. Revenir en arrière consiste à reprendre l'ancienne commande : rien n'est converti ni réécrit. L'image de leçons (33 791 918 octets, SHA-256 `c91f3909b95c6e10a6dbd98d1bcbd52361726eb9865129367ab07f314999159d`) reste privée. Un SHA inattendu ou un fichier tronqué arrête le programme avant la première réponse.

`check.sh` rejoue d'abord le contrôle A26 (chemin désactivé, réponses identiques à l'octet), puis neuf lots synthétiques avec le lecteur actif, coupé et seul, un redémarrage et trois images refusées. `crates/sml-tutor/tests/episodic_cli.rs` exécute le même programme en intégration continue avec une image publique dont tous les votes sont nuls : jonction de deux sessions, correction, refus et SHA erroné. Tous les lots du premier contrôle ont été étudiés après leur première lecture : ils protègent contre les régressions et ne mesurent plus la généralisation.

## Résultats

Protocole : code, leçons et métriques figés avant la lecture finale. LongMemEval-S est coupé en 203 questions de développement et 297 de test, par tirage déterministe enregistré avant tout réglage. Le test a été lu une première fois avec le code figé, sans aucun réglage ensuite sur ses réponses. « Strict » est l'égalité normalisée interne d'A15. « Équivalent » accepte aussi le même nombre avec la même unité, une variante prévue par le corrigé ou un recouvrement ordonné des mots d'au moins 0,8 (F1), règle figée avant la lecture. Aucun juge génératif.

### LongMemEval-S, test gelé, une lecture

| | A26 | Lecteur épisodique + A26 | Gains / pertes |
|---|---:|---:|---:|
| Strict, 280 répondables | 25 | **58** | +41 / −8 |
| Équivalent, 280 répondables | 31 | **98** | +73 / −6 |
| Refus corrects, 17 | **17** | 13 | 0 / −4 |
| Réponses tentées, 280 | 63 | 216 | |
| Précision équivalente des réponses tentées | 49 % | 45 % | |

| Équivalent, par type | n | A26 | Nouveau |
|---|---:|---:|---:|
| Mise à jour de faits | 40 | 14 | 17 |
| Plusieurs sessions | 72 | 1 | 9 |
| Dit par l'assistant | 37 | 0 | 11 |
| Préférence | 20 | 0 | 0 |
| Dit par l'utilisateur | 41 | 14 | 24 |
| Temporel | 70 | 2 | 37 |

| Condition, test | Strict | Équivalent | Refus |
|---|---:|---:|---:|
| A23, repli local | 22 | 28 | |
| Moteur seul, sans CCOS | 58 | 98 | 13/17 |
| Moteur + CCOS A23 | 58 | 98 | 13/17 |
| Moteur + A26 (`epa`) | 58 | 98 | 13/17 |
| A26 avec les bonnes preuves | 26 | 32 | |
| Nouveau avec les bonnes preuves | 61 | 102 | 17/17 |

Sur ce banc, le repli CCOS n'apporte aucune réponse correcte de plus que le moteur seul. Donner les bonnes preuves n'ajoute que quatre réponses : le verrou restant est la compréhension, pas la recherche. Le développement (61 strict et 96 équivalent sur 190, 9 refus sur 13) a servi aux réglages : il est nettement au-dessus du test, 50,5 % contre 35 %, et ne doit pas être cité comme score.

Après cette lecture, six erreurs de calcul ont été trouvées sans regarder les réponses du test, puis corrigées. Des questions écrites à la main en ont montré trois : une durée ignorait une date corrigée plus tard, une date ou une valeur demandée sur un objet jamais cité recevait celle d'un autre objet, et le jour d'une date pouvait être pris pour un décompte. La relecture de code en a montré trois autres : des kilogrammes étaient rendus en livres, une valeur postérieure à la période demandée pouvait être choisie, et les ajouts à un décompte n'étaient pas cités parmi les preuves.

Relu avec le code final, le test donne les mêmes scores (58 strict, 98 équivalent, 13 refus) et quatre réponses fausses de moins. Avec les bonnes preuves, il donne 60 et 101 au lieu de 61 et 102. Les réponses d'inférence sont inchangées.

### Inférence, jeux externes, une lecture

| Jeu | A23 | Nouveau | Repère |
|---|---:|---:|---|
| HANS, 30 000 | 15 002 | **29 508** | 14 513 gains, 7 pertes |
| XNLI test anglais, 5 010 | 1 685 | **3 414** | hasard 33 % |
| XNLI test français, 5 010 | 1 789 | **3 217** | hasard 33 % |
| SICK test anglais, 4 906 | 1 401 | 2 866 | classe majoritaire 56,9 % |
| SICK test français, 4 906 | 1 751 | 2 925 | classe majoritaire 56,9 % |
| FraCaS anglais, 335 | 133 | 167 | **sous** la classe majoritaire, 60,9 % |
| FraCaS français, 335 | 129 | 178 | **sous** la classe majoritaire, 60,9 % |
| Diagnostic industriel bilingue, 60 | 28 | 33 | 17 gains, 12 pertes ; jeu déjà vu |

HANS a été mis au point sur 3 000 paires de son fichier d'apprentissage. L'évaluation partage les gabarits de phrases de ce fichier : ce score prouve l'accès à la structure, pas une compréhension générale. XNLI est plus parlant, et FraCaS montre que la logique des quantificateurs reste à construire.

### Dialogues d'entretien synthétiques, première lecture

Quatre lots de scénarios disjoints, écrits l'un après l'autre par l'auteur du moteur, ce qui est un biais.

| Lot | A26 | Nouveau, première lecture | Pertes |
|---|---:|---:|---:|
| `final`, 128 | 33 | 74 | 0 |
| `sealed`, 160 | 12 | 61 | 8 |
| `third`, 160 | 24 | 64 | 0 |
| `last`, 160 | 16 | **8** | 16 |

Le dernier lot, aux formulations les plus libres, est un échec : le nouveau lecteur y fait moins bien qu'A26. Les quatre lots passent à 100 % après correction, ce qui ne prouve rien de plus que la correction. Le choix de l'opération par règles ne généralise pas à une formulation neuve. Les lots de vérification d'énoncés donnaient 119, 108 et 124 sur 124 en première lecture, contre 40, 41 et 40.

### Suites existantes

`transfer26` 144/144, `updates` 96/96, `blind` sans perte, `variants` 84 → 108 sur 120, A23 `fresh` 46/46, `transfer` 16 → 23 sur 24, industriel A24 sans annotation 71 → 144 sur 144. Les contrôles A23, A24 et A26 passent avec le binaire final.

## Coût

Un processus seul, même machine, 50 historiques LongMemEval :

| | A26 | Avec le lecteur | Lecteur seul |
|---|---:|---:|---:|
| Question, médiane | 1,25 ms | 1,45 ms | 1,79 ms |
| Question, p95 | 1,56 ms | 5,49 ms | 6,32 ms |
| Question, maximum | 1,97 ms | 15,57 ms | |
| Durée totale, lecture du journal comprise | 3,8 s | 12,4 s | 10,2 s |
| Mémoire maximale | 155 Mo | 188 Mo | 70 Mo |

Le chargement ajoute 0,2 à 0,3 s. La durée totale est environ trois fois plus longue, surtout à cause de l'analyse de chaque observation.

## Ce que chaque partie apporte

Moteur seul. LongMemEval et les dialogues sont ici des lots déjà vus.

| Retrait | LongMemEval dev, strict / équivalent sur 190 | Dialogues, 160 | Énoncés, 124 | XNLI anglais / français | HANS |
|---|---:|---:|---:|---:|---:|
| Rien | 60 / 95 | 160 | 124 | 3 414 / 3 217 | 29 508 |
| Votes du lecteur de passages | 47 / 79 | 130 | 124 | 3 414 / 3 217 | 29 508 |
| Catégories et pont bilingue | 60 / 95 | 160 | 124 | 3 392 / 3 141 | 29 529 |
| Votes d'inférence, preuves seules | 60 / 95 | 160 | 117 | 1 721 / 1 706 | 29 488 |

HANS vient de la syntaxe et des preuves, XNLI des votes appris. Les catégories n'aident que l'inférence, peu, et coûtent 21 paires HANS.

## Refaire les leçons

`scripts/episodic/prepare.py` transforme les jeux publics en fichiers de leçons. Il n'ouvre aucun fichier de test. Les programmes sont dans `crates/sml-tutor/examples/episodic_*.rs`, CPU seul, environ dix minutes sur quatre cœurs.

```bash
python3 -I scripts/episodic/prepare.py "$SOURCES" "$L"
for l in en fr; do
    python3 -I scripts/episodic/grammar.py $l 14000 1 >"$L/$l.gram"
    cat "$L/$l.train" "$L/$l.gram" >"$L/$l.trees"
done
run() { cargo run --locked --release -p sml-tutor --example "episodic_$1" -- "${@:2}"; }
run signatures "$L/corpus.tsv" "$L/sig"
run kinds "$WORDNET/index.noun" "$WORDNET/data.noun" "$L/corpus.tsv" "$L/kinds"
run reader "$L/sig" "$L/kinds" "$L/reader" 4 "$L/qa-en.train" "$L/qa-fr.train" -- "$L/qa-en.dev" "$L/qa-fr.dev"
run syntax "$L/sig" "$L/forms.tsv" "$L/syntax" 5 "$L/en.trees" "$L/en.dev" "$L/fr.trees" "$L/fr.dev"
run inference "$L/sig" "$L/kinds" "$L/syntax" "$L/judge" 3 "$L/x-en.train" "$L/x-fr.train" -- "$L/x-en.dev" "$L/x-fr.dev"
run image "$L/reader" "$L/syntax" "$L/judge" "$L/lecons.sme"
```

Avec le code final, les signatures, les catégories, le lecteur de passages et le juge d'inférence se refont à l'octet près. La préparation redonne les mêmes fichiers, sauf une ligne sur 563 163 dans le corpus des signatures. La leçon de syntaxe figée précède une correction de la table des verbes irréguliers : la refaire donne un autre fichier, de score voisin (dépendances 78,1 % en anglais et 87,6 % en français, contre 78,1 % et 87,5 %). L'image figée fait donc foi pour les résultats ci-dessus.

| Source | Usage | Licence |
|---|---|---|
| XNLI | votes d'inférence, signatures, pont bilingue | **CC BY-NC 4.0** |
| FQuad et NewsQuadFr, dans frenchQA | contextes pour les signatures | **non commercial, CC BY-NC-SA** |
| SQuAD 1.1, traduction française de SQuAD 2, PIAF | lecteur de passages, signatures | CC BY-SA 4.0, Apache 2.0 et MIT selon leurs fiches |
| Universal Dependencies EWT, GSD, Sequoia | syntaxe | EWT et GSD CC BY-SA 4.0, Sequoia LGPL-LR |
| WordNet 3 | catégories | licence WordNet, permissive |
| HANS, SICK, FraCaS | mise au point et évaluation | SICK et FraCaS non commercial ; aucune donnée dans l'image |

Avant tout usage commercial de l'image, refaire les leçons sans XNLI, FQuad ni NewsQuadFr.

## Limites et essais écartés

- Les refus reculent : 13 sur 17 au test, contre 17. Le lecteur répond trop souvent quand le sujet demandé ressemble à un sujet connu.
- Les préférences restent à 0 sur 20 et les questions sur plusieurs sessions à 9 sur 72.
- Les gains viennent de ce nouveau module, pas des experts POSIT, qui n'ont rien appris ici et servent de repli.
- La rétention historique 1 007 sur 1 064 repose sur un lot privé absent du dépôt : non remesurée. Les poids concernés ne changent pas.
- Le mode reçoit un journal déjà admis par l'hôte. Il ne donne aucun droit d'action et ne sépare pas des locataires.
- Essayé puis écarté, faute de gain ou à cause de pertes : mélange QA-SRL et CoQA pour le lecteur, refus sur candidats voisins, a priori de longueur, table de 2^24 votes, seconds sens de WordNet, signatures comme détecteur de catégorie, corpus LinES et ATIS, preuves prioritaires sur les votes dans les phrases longues, A23 interrogé en premier (53 strict et 83 équivalent, contre 60 et 95).

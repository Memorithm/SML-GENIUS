# Mémoire épisodique durable

Option `--memory FICHIER` de `sml-tutor-a5 --a26-read` et `--a27-read`, désactivée par défaut. Base : `main` à la révision `0583129`. Modules : `remembered.rs` (fichier) et `sml_tutor::episodic::engine::Conversation::lasting` (lecture). Aucun poids, aucune image et aucune dépendance ne changent.

## Le problème

Dans le journal historique, `Q` et `N` ferment la conversation : toute la mémoire est vidée après la réponse. C'est voulu pour les bancs d'essai, où chaque question a son propre historique. À l'usage, la deuxième question sur un même fait reçoit « Je ne sais pas ». Seul `R` gardait les faits, et rien n'était conservé à la fin du programme.

## Utiliser

```bash
sml-tutor-a5 --a26-read "$A26" "$PIN_A26" "$LECONS" "$PIN_LECONS" "$JOURNAL" --memory "$MEMOIRE"
sml-tutor-a5 --a26-read "$A26" "$PIN_A26" "$LECONS" "$PIN_LECONS" - --memory "$MEMOIRE"   # en direct, au clavier
```

Le fichier est créé au premier usage, lisible par son seul propriétaire. Sur Unix, la lecture et tout ajout refusent également un fichier existant accessible à d’autres utilisateurs, un lien symbolique ou un lien physique supplémentaire, avant toute écriture. Les hôtes sans contrôle équivalent des fichiers privés sont refusés. Les lignes gardent le format A23, colonnes séparées par une tabulation :

```
M	12	2026-04-02 J’ai commandé le palan le 28/03/2026.
Q	-	Quand ai-je commandé le palan ?
```

- `M` ajoute un fait. `Q`, `R` et `N` interrogent et n'effacent plus rien.
- Une correction est un nouveau fait. L'ancien reste, et les deux sont cités.
- Rejouer un journal n'ajoute pas de doublon : même session et même texte comptent une fois. La même phrase dans une autre session est un autre fait.
- `D`, `E`, `T`, `Z` et `H` sont refusés : ils numérotent les pages d'un seul journal ou changent le lecteur jusqu'à la question suivante.
- Sans l'option, les commandes et leurs réponses restent identiques.

Pour tout oublier, supprimer le fichier. Il n'existe pas encore de commande pour oublier un seul fait.

Les [instantanés de mémoire](SML-MULTISESSION-MEMORY-R1.md) (#1382) répondent à un autre besoin : une version figée et épinglée par l'hôte, avec rôle et date obligatoires, et une seule question par lancement. `--memory` sert à l'usage courant : ajouts et questions mêlés, au clavier ou par journal. Les deux formats sont distincts et aucun ne lit l'autre. L'instantané hôte utilise désormais par défaut le même lecteur prudent pour la mémoire durable, avec `--memory-policy historical` pour retrouver le comportement historique et comparer les résultats.

## Ce que le fichier garantit

Le fichier est un texte, en ajout seul. Chaque ligne porte une empreinte SHA-256 qui couvre la précédente.

| Situation | Comportement |
|---|---|
| Programme arrêté brutalement | Les faits écrits restent |
| Coupure de courant | Les faits sont forcés sur le disque avant chaque réponse et à la fin |
| Dernière ligne incomplète | Retirée et signalée, jamais lue |
| Ligne modifiée, déplacée ou manquante au milieu | Refus de démarrer, fichier intact |
| Deux programmes sur le même fichier | Le second est refusé |
| Mémoire pleine (100 000 passages ou 8,5 millions d'unités de texte) | Refus explicite, rien n'est effacé |

L'empreinte détecte les accidents. Elle ne protège pas d'une personne qui réécrit tout le fichier, et le retrait de lignes entières à la fin n'est pas détecté. Le fichier n'est pas chiffré.

## Vérifier un énoncé dans une grande mémoire

`N` comparait l'énoncé à tout ce qui avait été dit, tant que cela tenait en 2 048 octets, sinon aux quatre phrases les plus proches. Des faits sans rapport faussaient alors le verdict. Avec une mémoire durable, une phrase n'est comparée que si elle porte au moins la moitié de ce que porte la meilleure.

| 310 énoncés déjà connus, réponses justes | Avant | Avec la mémoire durable |
|---|---:|---:|
| Seuls en mémoire | 310 | 310 |
| Avec 8 faits sans rapport | 128 | 310 |
| Avec 300 faits sans rapport | 283 | 310 |

Un lot de 124 énoncés laissé de côté pendant ce réglage donne 124 sur 124 avec 8 faits sans rapport.

## S'abstenir plutôt qu'inventer

Une mémoire de tout contient toujours un passage qui ressemble à la question. Le lecteur y trouvait une réponse même quand rien ne la disait. Avec `--memory`, quatre règles s'ajoutent. Sans l'option, rien ne change.

- **Passage libre :** le lecteur s'abstient quand sa réponse réunit moins de 30 % de ses propres votes (35 % depuis [le nouveau choix des phrases](#mieux-choisir-les-phrases-à-lire)) et que la phrase ne couvre pas presque toute la question.
- **Autre objet :** une valeur ou une date dite dans une session qui ne parle pas de l'objet demandé n'est pas une réponse.
- **Jour d'écriture :** la date d'une note ne date qu'une action que la note raconte, par la bonne personne. « Omar m'a vendu la tente » ne dit pas quand j'ai vendu la tente. Un projet ou une condition non plus.
- **Repli A26 :** il ne répond plus après une abstention, sauf pour retrouver une citation datée. Sur 500 historiques, il avait donné 10 réponses, dont 1 juste.

Le seuil a été choisi sur la moitié des 500 historiques LongMemEval-S, tirée par empreinte, et sur le lot de pièges A. L'autre moitié et le lot B ont été lus une seule fois, code figé.

| Première lecture, jamais vue | Avant | Après |
|---|---:|---:|
| LongMemEval-S, réponses justes sur 227 | 78 | 75 |
| LongMemEval-S, réponses inventées sur 239 | 87 | 55 |
| LongMemEval-S, refus corrects sur 12 | 8 | 9 |
| Pièges B, réponses justes sur 48 | 48 | 48 |
| Pièges B, abstentions correctes sur 96 | 33 | 80 |

Le gain a un prix : 3 bonnes réponses perdues, aucune gagnée. Sur la moitié de mise au point : 84 justes deviennent 81, et 108 inventées deviennent 76. « Juste » accepte ici l'égalité normalisée, un recouvrement des mots d'au moins 0,8 ou le même nombre avec la même unité, règle plus stricte que l'« équivalent » du [lecteur épisodique](SML-TUTOR-EPISODIC.md). LongMemEval-S avait déjà servi à construire le lecteur : seule cette correction ne l'avait pas vu.

Après cette lecture, une règle a été ajoutée pour les projets incertains (« nous pourrions déplacer… ») : le lot B passe à 86 sur 96. Ce chiffre n'est donc plus une mesure neuve. Une relecture a ensuite montré que « caméra » ou « opéra » passaient pour un verbe au futur : seul le verbe de l'action compte désormais, et toutes les mesures, relancées, donnent les mêmes chiffres. Les 10 erreurs restantes sont d'un seul type : « qui est le propriétaire ? » reçoit le nom de la personne qui a prêté le manuel.

### Se reposer la question

Avant de donner un passage libre, le lecteur se repose la question une fois par mot important, sans ce mot. Sa réponse doit garder en moyenne 20 % des votes, sinon il s'abstient. Il écarte aussi une réponse qui ne fait que reprendre les mots de la question.

La règle a été choisie sur la même moitié de LongMemEval-S, puis figée. LoCoMo (1 986 questions sur 10 longs dialogues, dont 446 sans réponse) n'avait jamais servi ici et a été lu une fois. « Avant » désigne le lecteur avec les quatre règles ci-dessus.

| Avec `--memory` | Avant | Après |
|---|---:|---:|
| LoCoMo, réponses justes sur 1 540 | 103 | 98 |
| LoCoMo, réponses inventées sur 1 986 | 532 | 425 |
| LoCoMo, refus corrects sur 446 | 322 | 346 |
| LongMemEval-S, moitié de mise au point, justes / inventées | 81 / 76 | 81 / 69 |
| LongMemEval-S, autre moitié, justes / inventées | 75 / 55 | 75 / 48 |

- **Contre un seuil plus sévère :** exiger 40 % des votes au lieu de 30 % donne 423 inventées sur LoCoMo, mais seulement 93 justes.
- **Coût :** 2,17 ms par question en moyenne au lieu de 2,01, sur un dialogue LoCoMo de 199 questions, médiane de 5 passages alternés.
- **Inchangés :** pièges A et B, 92 questions de contrôle.
- **Essayé et abandonné :** la question à l'envers, à partir de la réponse, ne sépare pas le juste de l'inventé (AUC 0,50). La question reformulée fait moins bien que les votes eux-mêmes. Aucune re-question n'a permis de trouver plus de réponses justes.

L'autre moitié de LongMemEval-S avait déjà été lue pour les règles précédentes. Le comptage est le même que plus haut, et accepte en plus sur LoCoMo le même jour et le même mois écrits autrement. Le lecteur y reste faible : il invente encore quatre fois plus souvent qu'il ne répond juste.

### Mieux choisir les phrases à lire

Sur 2 010 questions de LongMemEval-S et LoCoMo qui ont une réponse, 882 réponses sont écrites mot pour mot en mémoire, mais le lecteur n'en recevait que 262. Avec `--memory`, le choix des phrases change en trois points.

- **Date :** dans « Qu'ai-je adopté en avril 2022 ? », la date désigne le jour de la note. Elle n'est plus cherchée parmi ses mots. Une date complète est comprise même quand la question ne porte pas de jour.
- **Réplique :** « À quelle fréquence vas-tu au parc ? », puis « Quelques fois par semaine. » Les trois premières phrases du tour suivant reçoivent 90 % du soutien de la question qui les précède.
- **Rivales :** la meilleure phrase doit toujours porter 40 % de la question, mais celles qui la concurrencent n'en demandent plus que 20 %. Une réponse fausse isolée perd ainsi ses votes. Le poids de la recherche passe de 20 à 10 et la part des votes exigée de 30 à 35 %.

Les résultats sont [plus bas](#comptage-corrigé).

- **Essayé et abandonné :** abaisser aussi le seuil de la meilleure phrase fait échouer 4 pièges de plus. Chercher des mots de sens voisin n'apporte rien. Neuf nouveaux entraînements du lecteur n'ont pas fait mieux que l'actuel réglé plus sévèrement.

### Lire qui parle, quand, et quoi

- **Nom de quatre lettres :** « John: J'ai vendu la grue » perdait son auteur, car « John: » était pris pour une heure comme « 08:15 ». Avec `--memory`, le nom est gardé. Sans l'option, l'ancien comportement reste.
- **Auteur :** le nom qui ouvre un tour n'est plus proposé comme réponse.
- **Moment :** quand la note dit « ce mois-ci », « la semaine dernière » ou « l'été prochain », la réponse est « janvier 2023 », « la semaine avant le 9 juin 2023 » ou « été 2024 ». Avant, le lecteur donnait le jour de la note ou se taisait.
- **Réponse qui convient :** « où », « qui » et « quoi » demandent une chose, une personne ou une action. « Super », « Salut Sam » ou « et moi, je » sont écartés, sauf pour une question sur une qualité.

### Comptage corrigé

Le programme qui note les réponses, hors du dépôt, se trompait sur 41 réponses de 2 486 : « July 5th » pour « 5 July 2023 » ou « 5 » pour « five » comptaient comme inventés, et quelques dates fausses comptaient comme justes. Les tableaux des parties précédentes gardent l'ancien comptage. Celui-ci utilise le nouveau pour les trois versions.

| Avec `--memory` | Avant | Choix des phrases | Avec cette partie |
|---|---:|---:|---:|
| LoCoMo, réponses justes sur 1 540 | 113 | 123 | 186 |
| LoCoMo, réponses inventées sur 1 986 | 410 | 348 | 262 |
| LoCoMo, refus corrects sur 446 | 346 | 360 | 415 |
| LongMemEval-S, réponses justes sur 470 | 171 | 169 | 169 |
| LongMemEval-S, réponses inventées sur 500 | 102 | 95 | 96 |
| Total, justes / inventées | 284 / 512 | 292 / 443 | 355 / 358 |

- **Portée :** ces deux jeux avaient déjà été lus et ont servi au réglage. Ce n'est pas une mesure sur des données neuves.
- **Où est le gain :** presque tout vient de LoCoMo, des dialogues où chaque tour commence par un nom. Sur LongMemEval-S, sans noms, les justes ne bougent pas. La forme « la semaine avant le… » est aussi celle des réponses de référence de LoCoMo.
- **Signification :** du début à la fin, 86 justes gagnées et 15 perdues, 249 inventées évitées et 95 nouvelles (p < 0,001 pour les deux). Le choix des phrases seul ne fait pas monter les justes de façon nette (19 gagnées, 11 perdues, p = 0,2).
- **Inchangés :** pièges A (105 sur 108) et B (86 sur 96), 88 des 92 questions de contrôle. Sans l'option, 2 786 réponses sont identiques.
- **Coût :** de 2,17 à 2,19 ms et de 2,28 à 2,80 ms par question en moyenne sur deux conversations LoCoMo, médiane de 4 passages alternés. Sur un historique LongMemEval-S, de 2,66 à 2,90 ms, 5 passages, machine plus chargée. La mémoire occupée passe de 188 à 189 Mo au plus.

## Mesures sur les images A26 et épisodique réelles

- Équivalence : 672 questions, sur 5 lots coupés en trois programmes successifs, donnent exactement les mêmes réponses et les mêmes preuves qu'un seul programme.
- Justesse : 92 questions de contrôle, dont tous les faits d'un lot et d'une langue sont mis ensemble. Toutes sont justes quand chacune a son propre historique, 88 le restent dans la mémoire commune, contre 85 avant les règles d'abstention.
- Taille :

| Faits ajoutés sans rapport | Questions justes | Relire la mémoire | Question, médiane / maximum | Fichier |
|---:|---:|---:|---:|---:|
| 0 | 88 / 92 | moins de 0,01 s | 0,9 / 2,5 ms | 0,01 Mo |
| 1 000 | 88 / 92 | 0,01 s | 1,0 / 2,8 ms | 0,14 Mo |
| 10 000 | 39 / 40 | 0,14 s | 2,5 / 11,2 ms | 1,35 Mo |
| 50 000 | 19 / 20 | 0,7 s | 8,4 / 40,4 ms | 6,72 Mo |

Quatre cœurs, un passage : ces temps sont indicatifs. Le chargement des images, environ 2 s, s'ajoute à chaque démarrage. Les deux dernières lignes portent sur moins de lots.

## Limites

- Ces lots sont synthétiques et déjà vus : ils prouvent que la mémoire tient, pas que le lecteur comprend une formulation neuve. Sans l'option, les scores de [LongMemEval](SML-TUTOR-EPISODIC.md) ne changent pas.
- Le lecteur invente encore : 55 fois sur 239 dans la mesure ci-dessus. Trois des quatre erreurs de contrôle sont désormais des abstentions de trop.
- Une réponse fausse n'entre jamais en mémoire : seules les lignes `M` y sont écrites.
- Deux faits contradictoires sans mot de correction restent tous les deux.

## Tests

`crates/sml-tutor/tests/episodic_memory.rs` exécute le programme en intégration continue avec une image publique dont tous les votes sont nuls.

*English: `--memory FILE` keeps observations across questions and restarts in an append-only, digest-chained text file. The default path is unchanged. In this mode a hypothesis is compared only with statements about it, and the reader abstains when its own votes are split: on unseen histories, 87 invented answers become 55 and 78 right answers become 75. Dates, replies and rival statements are now used to choose what is read: and moments are told as precisely as their source: on two already seen sets, 512 invented answers become 358 and 284 right answers become 355.*

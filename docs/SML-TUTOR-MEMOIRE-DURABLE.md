# Mémoire épisodique durable

Option `--memory FICHIER` de `sml-tutor-a5 --a26-read` et `--a27-read`, désactivée par défaut. Base : `main` à la révision `0583129`. Modules : `remembered.rs` (fichier) et `sml_tutor::episodic::engine::Conversation::lasting` (lecture). Aucun poids, aucune image et aucune dépendance ne changent.

## Le problème

Dans le journal historique, `Q` et `N` ferment la conversation : toute la mémoire est vidée après la réponse. C'est voulu pour les bancs d'essai, où chaque question a son propre historique. À l'usage, la deuxième question sur un même fait reçoit « Je ne sais pas ». Seul `R` gardait les faits, et rien n'était conservé à la fin du programme.

## Utiliser

```bash
sml-tutor-a5 --a26-read "$A26" "$PIN_A26" "$LECONS" "$PIN_LECONS" "$JOURNAL" --memory "$MEMOIRE"
sml-tutor-a5 --a26-read "$A26" "$PIN_A26" "$LECONS" "$PIN_LECONS" - --memory "$MEMOIRE"   # en direct, au clavier
```

Le fichier est créé au premier usage, lisible par son seul propriétaire. Les lignes gardent le format A23, colonnes séparées par une tabulation :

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

Les [instantanés de mémoire](SML-MULTISESSION-MEMORY-R1.md) (#1382) répondent à un autre besoin : une version figée et épinglée par l'hôte, avec rôle et date obligatoires, et une seule question par lancement. `--memory` sert à l'usage courant : ajouts et questions mêlés, au clavier ou par journal. Les deux formats sont distincts et aucun ne lit l'autre.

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

## Mesures sur les images A26 et épisodique réelles

- Équivalence : 672 questions, sur 5 lots coupés en trois programmes successifs, donnent exactement les mêmes réponses et les mêmes preuves qu'une seule longue conversation `R`.
- Justesse : 92 questions de contrôle, dont tous les faits d'un lot et d'une langue sont mis ensemble. Toutes sont justes quand chacune a son propre historique, 85 le restent dans la mémoire commune.
- Taille :

| Faits ajoutés sans rapport | Questions justes | Relire la mémoire | Question, médiane / maximum | Fichier |
|---:|---:|---:|---:|---:|
| 0 | 85 / 92 | moins de 0,01 s | 0,9 / 2,5 ms | 0,01 Mo |
| 1 000 | 85 / 92 | 0,01 s | 1,0 / 2,8 ms | 0,14 Mo |
| 10 000 | 36 / 40 | 0,14 s | 2,5 / 11,2 ms | 1,35 Mo |
| 50 000 | 18 / 20 | 0,7 s | 8,4 / 40,4 ms | 6,72 Mo |

Quatre cœurs, un passage : ces temps sont indicatifs. Le chargement des images, environ 2 s, s'ajoute à chaque démarrage. Les deux dernières lignes portent sur moins de lots.

## Limites

- Ces lots sont synthétiques et déjà vus : ils prouvent que la mémoire tient, pas que le lecteur comprend une formulation neuve. Les scores de [LongMemEval](SML-TUTOR-EPISODIC.md) ne changent pas.
- Six des sept erreurs sont des réponses inventées là où il fallait s'abstenir, par exemple la date d'un achat donnée pour une vente seulement envisagée. Quand beaucoup de faits parlent du même objet, le lecteur en choisit parfois un voisin.
- Une réponse fausse n'entre jamais en mémoire : seules les lignes `M` y sont écrites.
- Deux faits contradictoires sans mot de correction restent tous les deux.

## Tests

`crates/sml-tutor/tests/episodic_memory.rs` exécute le programme en intégration continue avec une image publique dont tous les votes sont nuls.

*English: `--memory FILE` keeps observations across questions and restarts in an append-only, digest-chained text file. The default path is unchanged. In this mode a hypothesis is compared only with statements about it.*

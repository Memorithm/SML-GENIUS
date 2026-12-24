# SMM-1 • Corpus métacognition, réflexion et matières associées

Memorithm, 24 décembre 2026. Statut : **corpus candidat, non admis**. Ce
document ne contient aucun texte du corpus. Il n'autorise ni entraînement
au-delà de 64 Mio, ni ouverture du TEST, ni promotion.

## Ce que c'est

Un corpus de **9 283 documents** (628 Mio TRAIN, 27,6 Mio DEV, 27,6 Mio
TEST scellé) sur la métacognition, la réflexion et les matières qui les
entourent : autorégulation de l'apprentissage, introspection et pratique
réflexive, pensée critique et logique, épistémologie et philosophie de
l'esprit, psychologie cognitive, sciences de l'apprentissage, jugement et
décision sous incertitude, neurosciences cognitives, méthode scientifique,
éthique et délibération, raisonnement des machines. Anglais 432 Mio, français
251 Mio (37 %). Il complète SMD-1 sans le recouvrir.

Le corpus est produit par
[`scripts/corpus/smm_v1_build.py`](../scripts/corpus/smm_v1_build.py), qui
reprend tel quel le générateur SMD-1
([`smd_v1_build.py`](../scripts/corpus/smd_v1_build.py),
[doc](SML-CORPUS-SMD-1-MULTIDISCIPLINE.md)) pour les licences, le nettoyage,
le découpage, les quasi-doublons, les cohortes et l'écriture. Le format de
sortie est donc identique : `native-manifest.tsv`
(`role\tpath\tbytes\tsha256\trights_review`, lu par `FrozenManifest::load` et
`sml-sparse-gradient-stream-fit`), préfixes emboîtés de TRAIN avec le même
DEV, `cohort/{TRAIN,DEV,TEST}.tsv` au schéma `SML_COHORT_METADATA_V1`,
`provenance.jsonl.gz` (registre d'attribution, avec la liste `sections` des
pièces de chaque document regroupé, comme SMD-1 v1.1) et `stats.json`. Le TEST est
écrit hors de la racine de données.

## Ce qui change par rapport à SMD-1

1. **Sélection thématique.** Un lexique bilingue pondéré (environ
   250 expressions) note chaque document candidat sur six tranches réparties
   dans le texte. Une expression « cœur » compte 3, un mot associé 1, et
   0,25 à 0,5 pour les champs larges (éducation, méthode, neurosciences, IA,
   stratégie, décision), pour qu'un plan de cours générique ou un article
   expérimental ne passe pas sur le seul vocabulaire. Un document est gardé
   si sa densité pondérée pour 1 000 mots et son nombre d'expressions cœur
   dépassent les seuils de sa source. Sa discipline est le groupe du lexique
   qui a le plus de poids :

   | Discipline | Exemples d'expressions cœur |
   |---|---|
   | metacognition-autoregulation | métacognition, autorégulation, jugement d'apprentissage, sentiment de savoir, auto-évaluation, sentiment d'efficacité personnelle |
   | reflexion-introspection | introspection, réflexivité, pratique réflexive, connaissance de soi, conscience de soi |
   | pensee-critique-logique | pensée critique, esprit critique, sophisme, syllogisme, argumentation |
   | epistemologie-esprit | épistémologie, philosophie de l'esprit, théorie de l'esprit, conscience |
   | psychologie-cognitive | mémoire de travail, charge cognitive, contrôle cognitif |
   | apprentissage-education | stratégies d'apprentissage, évaluation formative, pratique de récupération, répétition espacée |
   | decision-incertitude | biais cognitifs, prise de décision, surconfiance, rationalité limitée |
   | neurosciences-cognitives | cortex préfrontal, cingulaire antérieur, négativité d'erreur |
   | methode-scientifique | méthode scientifique, réfutabilité, philosophie des sciences, reproductibilité |
   | ethique-deliberation | raisonnement moral, sagesse pratique, philosophie morale |
   | ia-raisonnement | estimation d'incertitude, calibration, auto-correction, chaîne de pensée, métaraisonnement |
   | classiques-reflexion | œuvres du domaine public admises sur leur titre (voir 3) |

2. **Langue détectée par document.** Les livres ouverts et les articles
   peuvent être en français : la langue vient des mots outils, plus de la
   source.
3. **Classiques.** Un livre Project Gutenberg ou un ouvrage français du
   domaine public dont le titre figure dans une liste fermée (Méditations,
   Essais, Discours de la méthode, Principles of Psychology, How We Think,
   Essay concerning Human Understanding, Pensées, Enchiridion, Problems of
   Philosophy, dialogues de Platon, Bergson…) est admis sans seuil de
   densité, avec au moins deux expressions cœur ; le vocabulaire ancien note
   bas. Les titres dévotionnels sont exclus (méditations chrétiennes,
   sermons, prières).
4. **Gallica.** Les 145 fragments de `PleIAs/French-PD-Books` sont lus en
   entier. Seuls les ouvrages dont le titre annonce le domaine (philosophie,
   psychologie, pédagogie, logique, morale, méthode, esprit, mémoire,
   attention, jugement, volonté, habitude…), au score OCR ≥ 85 et hors titres
   dévotionnels, sont passés au lexique.
5. **Disjonction avec SMD-1.** Tout document de SMD-1, quelle que soit sa
   partition, est exclu : même contenu, même contenu normalisé, ou même œuvre
   de la même source (les identifiants Gallica lus via Common Corpus comptent).
   Les deux corpus peuvent donc être combinés sans qu'un DEV ou un TEST de
   l'un se retrouve dans le TRAIN de l'autre. Seules les métadonnées du TEST
   de SMD-1 (empreintes) sont lues, jamais son texte.
6. **Recouvrement avec les évaluations.** Tout document qui partage au moins
   une séquence de 13 mots normalisés, sur une même ligne, avec un fichier
   d'évaluation local est retiré avant le découpage : LongMemEval-S
   (développement et test), HANS (évaluation et apprentissage), XNLI FR/EN,
   SICK FR/EN, FraCaS FR/EN.
7. **Collecte parallèle.** Un processus par fragment, fusion dans un ordre
   fixe : le résultat ne dépend pas de l'ordonnancement. Les téléchargements
   parquet attendent la fin des limites de débit (HTTP 429) au lieu de
   sauter le fragment.

## Sources et licences

Mêmes licences admises que SMD-1, document par document : domaine public,
CC0, CC BY sans SA/NC/ND, Licence ouverte, MIT, Apache-2.0. Le reste est
rejeté. Les données synthétiques produites par des modèles (traces de
raisonnement) sont exclues : leurs droits dépendent des générateurs.

| Source (révision épinglée dans le script) | Langue | Contenu retenu | Docs | Mio |
|---|---|---|---:|---:|
| PleIAs/French-PD-Books (Gallica, 145 fragments) | fr | philosophie, psychologie, pédagogie, logique et morale du domaine public | 1 247 | 250,6 |
| common-pile/peS2o_filtered (12 fragments) | en | articles CC BY / CC0 des champs psychologie, philosophie, éducation, informatique, médecine, biologie, sociologie | 5 269 | 177,9 |
| common-pile/project_gutenberg_filtered (15 fragments) | en | classiques de la réflexion et de la psychologie | 449 | 89,1 |
| common-pile/doab_filtered (4 fragments) | en | livres académiques ouverts (psychologie, philosophie, décision, éducation) | 355 | 72,6 |
| common-pile/pubmed_filtered (1 fragment) | en | psychologie et neurosciences | 1 266 | 47,8 |
| common-pile/arxiv_papers_filtered (4 fragments) | en | sciences cognitives, incertitude et raisonnement des modèles | 480 | 27,0 |
| PleIAs/common_corpus, OpenAlex (20 fragments) | en | articles CC BY | 163 | 11,0 |
| common-pile/pressbooks, oercommons, libretexts | en | manuels ouverts | 45 | 6,8 |
| PleIAs/common_corpus, French-PD-diverse | fr | livres du domaine public | 9 | 0,4 |

Par licence : domaine public 341 Mio, CC BY 341 Mio, CC0 1,7 Mio.

| Discipline (lexique) | Docs | Mio |
|---|---:|---:|
| epistemologie-esprit | 2 709 | 334,7 |
| psychologie-cognitive | 2 007 | 101,5 |
| classiques-reflexion | 234 | 45,9 |
| metacognition-autoregulation | 1 191 | 44,2 |
| ethique-deliberation | 462 | 38,3 |
| decision-incertitude | 888 | 36,6 |
| pensee-critique-logique | 527 | 31,5 |
| neurosciences-cognitives | 420 | 19,8 |
| apprentissage-education | 438 | 14,8 |
| reflexion-introspection | 197 | 8,1 |
| ia-raisonnement | 102 | 5,0 |
| methode-scientifique | 108 | 2,9 |

`epistemologie-esprit` est gonflé par le français patrimonial : « esprit »,
« âme », « raison », « idées » y dominent le vocabulaire. Ce découpage est
une étiquette lexicale, pas une classification revue.

## Contrôles appliqués

Identiques à SMD-1 (accord de langue et filtre d'OCR, doublons exacts et
normalisés, quasi-doublons MinHash, composantes connexes sur six clés de
cohorte attribuées entières à une partition, composantes de plus de 2 Mio
gardées en TRAIN, DEV et TEST tirés par hachage au prorata des disciplines,
TEST hors racine), plus l'exclusion de SMD-1 et le contrôle de recouvrement
ci-dessus.

Effets mesurés sur l'exécution du 24 décembre 2026 :

| Contrôle | Documents retirés |
|---|---:|
| Déjà dans SMD-1 (contenu ou même œuvre) | 227 (OER 98, Pressbooks 39, Gallica 38, LibreTexts 32, DOAB 19, Common Corpus 1) |
| Famille ou auteur tenu à l'écart par SMD-1 (DEV ou TEST) | 3 |
| Composante déplacée vers TRAIN car sa famille est en TRAIN de SMD-1 | 1 |
| Séquence de 13 mots commune avec LongMemEval-S | 137 (test 122, développement 69, en partie les mêmes) |
| Séquence commune avec HANS, XNLI, SICK, FraCaS | 0 |
| Doublon exact ou normalisé | 1 |
| Budget Gutenberg (90 Mio) dépassé | 197 morceaux |

Les 137 documents liés à LongMemEval n'ont pas été examinés un par un :
les historiques de ce banc contiennent des conversations génériques, et une
formule commune suffit à déclencher le retrait. Il est fait par prudence.

Le DEV et le TEST sont surtout anglais (44 et 55 documents français) : un
livre Gallica forme une seule composante, et une composante de plus de
2 Mio reste en TRAIN.

## Validation dans le modèle

- `sml-tutor-check-cohort-metadata --bind-native` sur le corpus complet,
  avec `cohort/SEEN-smd1.tsv` (les 80 399 documents de SMD-1 en historique
  d'exposition) : **`SML_COHORT_NATIVE_MANIFEST_MATCH`**. Aucun document du
  TEST ne partage une clé de cohorte avec SMD-1. Le vrai historique
  d'exposition du modèle doit encore être ajouté avant tout usage du TEST.
- `sml-sparse-gradient-stream-fit --stream-50m-msb data native-manifest-064mib.tsv NEW_DIR`
  (Rust release, 4 cœurs partagés). Reçu `SML50M_STREAM_V1`, TEST
  `UNOPENED`, `NOT_PROMOTED` :

| Mesure | Valeur |
|---|---:|
| TRAIN | 858 fichiers, 67 209 942 octets |
| DEV | 501 fichiers, 28 902 104 octets |
| Paramètres touchés / capacité | 6 693 977 / 50 000 896 |
| TRAIN bits/octet | 2,786 |
| DEV f32 bits/octet | **3,403** |
| DEV Q4 bits/octet | 3,538 (+0,136) |
| Débit d'entraînement | 156 644 octets/s (429 s) |
| Durée totale | 9 min 37 s |

C'est une preuve que le modèle lit ce corpus par son chemin d'entraînement,
pas une mesure de qualité. Le chiffre n'est pas comparable au 3,686 de
SMD-1 : le DEV est différent (thématique, moins de code et de presse).

## Reproduire

```bash
pip install numpy pyarrow     # Python >= 3.11, curl, accès huggingface.co
# SMD-1 : provenance.jsonl.gz et cohort/ extraits de l'archive SMD-1
python3 -I scripts/corpus/smm_v1_build.py OUT --smd1 SMD1_DIR --workers 4 \
    --eval FICHIERS_D_EVALUATION...
B=target/release/sml-tutor-check-cohort-metadata
s() { sha256sum "$1" | cut -d' ' -f1; }
$B --bind-native OUT/native-manifest.tsv "$(s OUT/native-manifest.tsv)" "$(s OUT/cohort/POLICY.txt)" \
   OUT/cohort/TRAIN.tsv "$(s OUT/cohort/TRAIN.tsv)" OUT/cohort/DEV.tsv "$(s OUT/cohort/DEV.tsv)" \
   OUT/cohort/TEST.tsv "$(s OUT/cohort/TEST.tsv)" SEEN.tsv "$(s SEEN.tsv)"
target/release/sml-sparse-gradient-stream-fit --stream-50m-msb OUT/data OUT/native-manifest-064mib.tsv NEW_DIR
```

Le balayage enregistre chaque lot terminé dans `OUT/shards/` : relancé sur
le même dossier après une coupure, il reprend au premier lot manquant. Un
lot dont les textes ont disparu (écriture finale interrompue) est relu, et
les sorties partielles sont refaites. Un dossier terminé est refusé.

Empreintes de l'exécution du 24 décembre 2026 (deux exécutions complètes
indépendantes, avant et après la reprise du regroupement par œuvre et par
libellé de SMD-1 v1.1, donnent les mêmes fichiers de données et de cohorte) : manifeste natif
`854f781908fec88c451668f24a1b8447a8f7214beaaad75fe887c3cc79808576`,
politique `04871bb353f3ab9749753b4d1a1f60e5005919541084f76a17ef5dac075e25d9`,
préfixe 64 Mio `122ab982e66f3471c5fa02f4b5e7ba0631f84baf34b141a935d642aa404b13d4`,
préfixe 512 Mio `aad757a0c7406f4b27a6d6a58757790b2db99ff0f5ba0d7c08a9c90291bc4674`,
cohortes TRAIN `55edca9e…691f`, DEV `165bab73…9469`, TEST `01ecf6eb…7671`.
Le TRAIN fait moins de 1 Gio : pas de préfixe 1 Gio. Les empreintes ne
valent que pour les révisions épinglées ; une limite de débit qui coupe un
flux JSON change le résultat (le script attend et réessaie, mais un flux
coupé après les tentatives est lu en partie).

## Limites connues

- Les libellés `*_REVIEWED` sont une **correspondance automatique** des
  métadonnées amont, pas une revue juridique. Revue humaine à faire au moins
  par échantillon et par source avant tout entraînement au-delà de 64 Mio.
- **Gallica** : les œuvres sont dans le domaine public, mais la BnF revendique
  dans ses conditions d'utilisation une licence payante pour la réutilisation
  commerciale de ses numérisations. L'article 14 de la directive 2019/790
  s'y oppose pour les reproductions non originales ; SMD-1 contient déjà ces
  textes via Common Corpus. Le point doit être tranché par le propriétaire
  avant un usage commercial ; la source est isolée (`gallica-fr`) et peut
  être retirée du manifeste.
- La sélection est lexicale : elle trouve des textes qui **parlent** de
  métacognition et de réflexion, pas des textes qui en font la démonstration.
  Quelques faux positifs restent (gestion, santé publique, droit de la
  décision). Pas de classifieur appris.
- Le français reste minoritaire : les sciences humaines françaises récentes
  (HAL, thèses, OpenEdition) sont exclues faute de licence par document, et
  le français admis est surtout patrimonial (OCR imparfait, orthographe
  ancienne, philosophie et pédagogie du XIXᵉ siècle).
- Le contrôle de recouvrement ne couvre que les évaluations présentes
  localement. Les bancs de raisonnement publics (MMLU, ARC, GSM8K, BIG-bench)
  n'ont pas été vérifiés ; ils sont en `EVAL_ONLY` dans le registre S5b.
- Contexte de 2 octets : comme pour SMD-1, `stream-fit` ne tirera presque
  rien du thème en lui-même ; ce corpus sert surtout aux apprenants à
  contexte long et au lecteur épisodique.

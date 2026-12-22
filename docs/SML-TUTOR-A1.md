# SML-Tutor A1 — compréhension bilingue

## Hypothèse et décision

Le candidat apprend à distinguer implication, indétermination et contradiction à partir des décisions natives et des relations de [#1298](https://github.com/Memorithm/SML-GENIUS/pull/1298). Dans sml-core, Inference::predict_a1 appelle le chemin Full de [#1297](https://github.com/Memorithm/SML-GENIUS/pull/1297) avec les 25 000 adresses. SML-Tutor ajuste seulement une tête séparée sur quatre passages. Sans tête, la référence reste active. Aucun changement de poids POSIT, du lecteur D27 ou du seuil #1299. #1300 reste désactivée.

La commande train-a1 packs conserve le fichier a1.bin, le recharge et vérifie le chemin de référence pour chaque paire. Les prédictions sont scellées avant notation. Le contrôle historique reprend les preuves de [#1301](https://github.com/Memorithm/SML-GENIUS/pull/1301). Une perte individuelle suffit pour refuser une promotion. Aucune activation automatique.

## Population et reproduction

Depuis le répertoire temporaire préparé par le protocole G25 sur la révision de base 98179f192e87abb726b2979301d1282ec3fd3ae6, utiliser les sources et le décodeur épinglés par RemoteOps. Conserver les sorties .proofs antérieures en lecture seule.

```bash
python3 -I -X utf8 "$protocol/test_a1.py"
python3 -I -X utf8 "$protocol/prepare_a1.py" "$stage/source" "$extra"
sha256sum --strict --check "$protocol/a1.sha256"
"$bin" train-a1 packs | tee inference.log
python3 -I -X utf8 "$protocol/review_a1.py"
```

- [Empreintes du lot](../scripts/posit/a1.sha256). Par langue, 30 000 reprises de l'entraînement MultiNLI/XNLI et 20 000 exercices synthétiques sur dix structures dont croyance, intention, négation et cause. Les prémisses peuvent se répéter. Les traductions et variations de noms sont corrélées.
- Examen de 1 000 groupes WANLI en anglais et traduction française, sélection déterministe sans score. Exclusion des champs normalisés déjà utilisés dans les lots contrôlés. Cette règle ne garantit ni l'absence de paraphrases ni l'indépendance des deux langues.
- 563 380 contrôles historiques dont HANS et industriel hors réglage, plus 90 cas du diagnostic. Le décompte agrégé peut inclure plusieurs variations du même contenu. HANS regroupe toutes les non-implications. Comparer les corrections et les pertes par classe et langue, la couverture (firm/n), la précision des conclusions (right/firm si défini) et les latences CPU. Aucun entraînement de la banque entière ni qualification générale par ce seul lot.

## Sources à étudier après A1

Inventaire du 22 décembre 2026. Le [catalogue](SML-TUTOR-DATASETS.tsv) donne 112 dépôts Hugging Face distincts, leur révision, le compte éditeur, la date de modification et les métadonnées déclarées (nd si absentes). Des miroirs, scripts seuls et mélanges existent. Les [12 fichiers TRAIN](../scripts/posit/a2-candidates.tsv) ont été téléchargés et contrôlés par empreinte et nombre de lignes Parquet. Les 1 333 326 lignes brutes, dont 760 250 en français, ne sont pas admises dans A1.

1. Priorité au français. Décomposer frenchNLI et frenchQA par source, retirer XNLI déjà utilisé et les copies de PIAF. Grouper traductions, documents et paraphrases avant séparation.
2. Travailler les nuances avec GoEmotions, Social IQa et les dialogues empathiques. Auditer les données personnelles, les ambiguïtés et les désaccords. Conserver les émotions et motivations comme tâches dédiées. Une émotion ne donne pas une étiquette d'implication.
3. Séparer logique (RuleTaker), sciences (QASC, ARC, QuaRTz), lecture (ROPES, BoolQ), calcul (GSM8K) et sens commun. Prévoir des adaptateurs et examens par tâche. Limiter la part de logique synthétique.
4. Pour le texte continu, étudier Croissant, Lucie, PleIAs, FineWeb-Edu et les composantes de Common Pile. Exiger provenance et droits par document, filtrage des données sensibles, exclusion des bancs, déduplication et échantillonnage FR/EN par domaine avant tout entraînement. Une licence de dépôt ne suffit pas pour chaque contenu.

### Autres sources consultées le 22 décembre 2026

| Producteur et accès | Apport et limite |
|---|---|
| [OpenStax](https://openstax.org/subjects/psychology) | Psychologie, vérifier l'édition et les conditions de réutilisation |
| [Commission européenne, DGT](https://joint-research-centre.ec.europa.eu/language-technology-resources/dgt-translation-memory_en) | Alignement multilingue et vocabulaire juridique |
| [NCBI, PMC](https://pmc.ncbi.nlm.nih.gov/tools/openftlist/) | Publications biomédicales, licence par article |
| [ABES, theses.fr](https://www.data.gouv.fr/dataservices/api-export-des-donnees-de-theses-fr) | Notices de thèses, droits du texte intégral distincts |
| [Cour de cassation, Judilibre](https://www.data.gouv.fr/dataservices/api-judilibre) | Jurisprudence, contrôler données personnelles et restrictions |
| [Insee](https://www.data.gouv.fr/dataservices/api-series-chronologiques) | Séries économiques, raisonnement quantitatif daté |
| [BnF, Gallica](https://gallica.bnf.fr/accueil/fr/html/conditions-dutilisation-de-gallica) | Histoire et presse, vérifier droits et qualité OCR |
| [Project Gutenberg](https://www.gutenberg.org/policy/terms_of_use.html) | Littérature, contrôler les droits territoriaux et les doublons |
| [Wikimedia](https://meta.wikimedia.org/wiki/Data_dumps/Download_tools) | Archives encyclopédiques, conserver l'attribution et la version |
| [USC ISI, CSKG](https://github.com/usc-isi-i2/cskg/blob/master/README.md) | Relations de sens commun, remonter aux sources du graphe |
| [Hendrycks et al., ETHICS](https://github.com/hendrycks/ethics) | Réserver à l'évaluation du raisonnement moral |

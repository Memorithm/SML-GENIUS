# Entraînement progressif des candidats POSIT de SML-Genius

Memorithm, 21 décembre 2026. Base [SML-Genius #1296](https://github.com/Memorithm/SML-GENIUS/commit/a99db2ed6e0e9134173f486b077d6fa3f99efa70).
Origine [POSIT P12](https://github.com/Memorithm/POSIT-BOOLEEN/blob/aaba9c4552aeb4b048e0c481b9e463b932eab1d8/docs/P12-G25-SML-TUTOR.md).
Les essais portent sur la tête expérimentale d'inférence entre deux textes.
Le modèle conversationnel, le lecteur D27, les poids admis et le service restent inchangés.

## Hypothèse et critères fixés avant l'examen

Peut-on dépasser la décision des deux experts linguistiques de #1296 sur des
prémisses inédites tout en préservant chaque bonne réponse antérieure ?
On compare les mêmes entrées et les mêmes choix de routage, puis on retire
une voix à la fois. Une seule perte suffit à refuser l'admission. La
réussite technique de la campagne ne produit aucun certificat. Même sans
perte, il faudrait encore une qualification de maîtrise indépendante, une
nouvelle réplication et des tâches dépassant la classification de paires.

1. Représenter les rôles par l'ordre des mots partagés, les extrémités, un
   pivot et la voix passive. Ce sont des indices approximatifs. Ils peuvent
   confondre deux sens d'un mot et ne fournissent aucune analyse syntaxique complète.
2. Ajouter la polarité et sa position, les coordinations, quantificateurs,
   nombres et marqueurs conditionnels, causaux et temporels. Un seul opérateur
   explicite par phrase est codé. La portée logique reste approximative.
3. Réserver 12 500 missions par langue. Chaque mission est liée à une forme
   lexicale d'un ou deux mots en prémisse ou en hypothèse. Il faut au moins
   24 exemples annotés et deux classes observées. Écarter les ensembles
   d'indices répétés par langue et tout corps de poids déjà rencontré. Refuser
   le manque de missions distinctes. Les missions partagent des exemples,
   souvent des mots. Leur nombre ne mesure pas celui des compétences.
4. Entraîner successivement 64, 512, 4 096, 12 500, puis 25 000 candidats,
   effectifs cumulés. Alterner anglais et français, appui décroissant puis
   clé lexicale. Chaque palier ajoute des poids et lie le précédent par son
   empreinte. Les paliers ne réentraînent aucun des précédents.
5. Conserver, par entrée, l'union des succès de la référence, du pilote et
   des quatre premiers paliers. Examiner séparément la version complète et
   la version exigeant un accord unanime. Ne jamais compenser une perte
   par un gain sur une autre entrée.

## Raccord dans le modèle

[SML-Tutor](../crates/sml-core/src/tutor/posit_nli/progressive.rs) ouvre
`Inference::progressive_tutor()`. L'enseignant construit des fréquences
lissées et une mesure d'appui par paire de coordonnées. Pour une classe
observée k fois sur n, il code la partie entière de 255 × (k + 1) / (n + 3).
L'induction G25 de #1296 apprend les 32 897 termes de chaque corps dense
de 1 052 704 octets. Un second comptage creux vérifie les propositions et
les réponses après recharge sur toute la base. Il utilise les mêmes données
et le même encodage, donc ne constitue pas un oracle sémantique indépendant.
La représentation compacte ne tolère que les coefficients autorisés.
On vérifie chaque octet reconstruit avant écriture et l'empreinte dense
après relecture. Le programme refuse les doublons, les paliers incomplets
et la rupture de chaîne. Une empreinte locale constate l'intégrité, sans
attester à elle seule une origine indépendante.

[POSIT](../crates/sml-core/src/posit/nli/progressive.rs) s'active seulement
avec `Inference::predict_progressive`. La boucle native SBG effectue un cycle.
Après la sélection de langue et le calcul du pilote, un second routage MOR
sélectionne au plus quatre missions présentes et de la langue retenue. Il
privilégie l'hypothèse, les bigrammes et les formes moins fréquentes. Huit
paires de champs disjoints de 16 bits donnent une entrée de 256 bits.
Les termes quadratiques actifs écrivent dans des octets disjoints. Les votes
interviennent dans les octets 15 à 20 avant Delta-KV. La classe est lue
dans l'état final. L'absence de mission préserve la décision du pilote.
La référence reste accessible par `predict(..., None)` avec `base.bin`.
Pour retrouver le pilote seul, recharger `trial.bin` et employer
`predict(..., Some(Mode::Apply))`. Ces deux voies ignorent la banque.

## Données et limites

- Conserver les [sources et partitions de #1296](SML-TUTOR-POSIT-NLI.md)
  et [leurs empreintes](../scripts/posit/corpora.sha256). Le seul apprentissage
  utilise 82 896 exemples MultiNLI en anglais et leur traduction automatique
  française diffusée avec XNLI. Les deux vues ne sont pas indépendantes.
  Les 100 000 paires réservées à #1296 sont un contrôle de rétention.
- [Préparation additionnelle](../scripts/posit/prepare_fresh.py) et
  [empreintes](../scripts/posit/extra.sha256). Exclure les prémisses normalisées
  de toutes les partitions précédentes. Conserver les 2 472 paires alignées
  restantes de XNLI dev par langue. Pour le nouveau défi, exclure aussi ces
  prémisses et retenir 100 000 prémisses anglaises normalisées distinctes
  dans l'ordre SHA-256 de `SML-CONTEXT-1/{indice}`, une hypothèse annotée par
  prémisse. Il s'agit du [fichier train de SNLI](https://huggingface.co/datasets/stanfordnlp/snli/resolve/cdb5c3d5eed6ead6e5a341c8e56e669bb666725b/plain_text/train-00000-of-00001.parquet)
  de [Bowman et al., 2015](https://aclanthology.org/D15-1075/), réservé ici
  exclusivement à l'évaluation et nommé `fresh.pq`. Le test officiel est
  rapporté séparément. Ni les paraphrases ni toute exposition antérieure
  d'autres composants ne sont exclues par cette méthode. Ce sont des paires,
  sans hypothèse d'indépendance statistique de 100 000 lots.
- [Diagnostic industriel](../scripts/posit/industrial.tsv) rédigé pour cet
  essai, 20 prémisses, quatre par axe linguistique et trois hypothèses chacune
  dans l'ordre implication, indétermination, contradiction. Les 60 cas
  construits et HANS restent séparés de l'inventaire sur corpus annotés.
  Aucun de ces exemples n'entre dans l'apprentissage ou la qualification.

## Mesure et reproduction

Le [programme Rust](../crates/sml-tutor/src/bin/sml-g25-campaign.rs) bloque
les révisions de données et de curriculum inattendues. La prédiction n'ouvre
aucune étiquette. Les fichiers de prédictions sont créés sans écrasement,
liés aux entrées et au dernier palier. Le contrôle `observe` calcule tous
les votes, conserve la décision du pilote et doit lui être identique jusque
sur les classes brutes de HANS. Les lectures `lexical`, `roles`, `full` et
`guarded` ont les mêmes routes et évaluations, respectivement deux, quatre,
huit groupes utilisés et huit avec garde. La garde impose au moins deux
votes unanimes et une avance de 24 unités dans la somme. Les contrôles
`blind` et `shuffle` vident ou décalent la prémisse, hors comparaison appariée
à entrées égales. Les tailles intermédiaires restreignent le routage au
préfixe figé. Pour chacune, toute la banque reste chargée en mémoire.

Le [retrait individuel](../crates/sml-tutor/src/bin/g25_campaign/individual.rs)
réexécute l'inférence complète pour chaque voix sélectionnée, évalue aussi
le membre neutralisé et ne change ni la page ni la liste des experts.
Le [bilan](../crates/sml-tutor/src/bin/g25_campaign/review.rs) fige les
empreintes de toutes les prédictions avant de lire les réponses. HANS
regroupe ensuite neutre et contradiction. Le fichier privé `individual.tsv`
donne les effets du passage de la voix neutralisée à la voix active.
Ces différences conditionnelles ne sont pas additives. Une voix qui n'a
jamais été déterminante ou qui a peu de cas ne peut être dite maîtrisée.

Depuis la racine du dépôt, définir `SOURCES` vers les six sources vérifiées,
puis utiliser un répertoire vide et privé. L'exemple local emploie PyArrow
pour le décodage. RemoteOps fournit un lecteur limité aux exports figés et
vérifie les mêmes empreintes sans installation.

```bash
set -euo pipefail
umask 077
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --locked -p sml-tutor --bin sml-posit-nli --bin sml-g25-campaign
protocol=$PWD/scripts/posit
bin=$PWD/target/debug
work=$(mktemp -d)
cd "$work"
python3 "$protocol/prepare_xnli.py" "$SOURCES"
python3 "$protocol/prepare_transfer.py" "$SOURCES"
python3 "$protocol/prepare_fresh.py" "$SOURCES"
bash "$protocol/acquire.sh" "$bin/sml-posit-nli"
"$bin/sml-g25-campaign" train packs 4 25000
pin=$(cat packs/25000.pin)
"$bin/sml-g25-campaign" inspect packs 25000 "$pin"
bash "$protocol/campaign.sh" "$bin/sml-g25-campaign" packs "$pin" > raw.log
```

Le pic RSS est celui du processus sur Linux. Les latences médiane et p95
mesurent l'appel d'inférence CPU, hors chargement et hors retrait individuel.
Chaque mode occupe un processus distinct. Les coûts de la référence seule
et du pilote ont un budget inférieur au contrôle `observe`. Comparer les
empreintes de banque, de routage, de prédictions et de bilan hors temps et
mémoire entre machines. Aucun envoi de poids ou de paires vers GitHub.

## Qualification individuelle prospective, distincte du banc historique

Le nouveau chemin `sml-g25-campaign qualify-independent` recharge exactement
les cinq paliers du catalogue de **25 000 candidats**, audite à nouveau chaque
corps dense reconstruit, puis applique la véritable inférence
`predict_progressive` (Full, Observe et Without(id)). Aucun poids n'est modifié,
aucune adresse n'est forcée. Chaque expert a une ligne, y compris les experts
jamais sélectionnés. Les deux panels doivent être indépendants par cas et
famille, bilingues, et distincts du TRAIN et des évaluations historiques
déclarées. L'examinateur doit établir lui-même l'inventaire d'exposition et les
empreintes des trois fichiers avant le calcul ; une empreinte ne démontre
ni l'indépendance ni la vérité des labels.

Un expert devient éligible sur ce seul protocole si, dans **chacun** des deux
panels, il couvre au moins deux familles indépendantes dans sa langue,
produit au moins un gain conditionnel par rapport à son ablation et ne
provoque aucune perte. Un expert jamais routé, insuffisamment observé ou
avec une perte est non éligible. Le rapport distingue le résultat global
Full versus Observe et les effets individuels ; ceux-ci ne s'additionnent
pas. Même une banque où tous les experts deviennent éligibles exige la
comparaison globale sur des tâches inédites et le contrôle de rétention.
Il ne s'agit pas d'une certification de maîtrise ni d'une promotion.

Entrées privées préparées par le propriétaire de la cohorte : deux TSV
sans en-tête, une ligne `en|fr<TAB>family_sha256<TAB>0|1|2<TAB>premise<TAB>hypothesis`
par cas ; le troisième TSV contient `case<TAB>digest` ou
`family<TAB>digest` pour l'inventaire complet d'exposition historique.
Les labels 0,1,2 correspondent à implication, indétermination, contradiction.
Le lanceur vérifie les SHA-256 des fichiers ; une provenance insuffisante
interdit le lancement. Le rapport est un nouveau TSV privé, pas d'écrasement.

```text
sml-g25-campaign qualify-independent PACK_DIR BANK_PIN ANCHOR ANCHOR_PIN \
  PANEL_A A_SHA256 PANEL_B B_SHA256 EXCLUSIONS EXCLUSIONS_SHA256 REPORT_TSV
```

L'ancre doit être celle du modèle comparé, à son empreinte exacte ; aucun
rejeu sur l'ancien pilote ne prouve le bénéfice pour une nouvelle image.
La commande est destinée à une exécution bornée via RemoteOps sur les
poids réellement autorisés, après revue et admission distinctes. Le
binaire code les contrôles d'intégrité et de comportement ; ni les 25 000
poids privés ni les nouveaux panels ne sont fournis par ce dépôt. Aucun
nouvel essai physique n'est déclaré dans cette PR.

### Prospective source-only coverage before qualification

Two independently split, operator-approved **unlabelled** pools use four fields
`en|fr<TAB>family_sha256<TAB>premise<TAB>hypothesis`. Freeze their byte hashes,
family membership (translations, paraphrases and shared source events belong to
the same family), and the complete historical exposure inventory before
running the native `Observe` path. The stable case-digest order selects a row
when it contributes a new family to an expert that still lacks its two-family
minimum, or supplies the first example of a language. Incorrect language routes
never count. No forced expert, gold label, prediction class, gain or loss drives
selection. This monotone cover preserves all attainable two-family coverage
within each frozen pool, but is not a minimum-cardinality set-cover solver.
At most twice the population size plus two rows are selected per pool. Unseen
and inadequately covered units stay visible; zero coverage is not mastery.

```text
sml-g25-campaign coverage-independent PACK_DIR BANK_PIN ANCHOR ANCHOR_PIN \
  POOL_A A_SHA256 POOL_B B_SHA256 EXCLUSIONS EXCLUSIONS_SHA256 REPORT_TSV
```

The private report binds both pool hashes, bank, anchor, exclusions, selected
case/family/language IDs, and all 25,000 per-panel coverage counts (saturated at
two). It logs no text, label, predicted class or expert weight. Preserve the
report immutably before revealing labels. The operator independently verifies
source-family provenance; digests alone do not identify translations or
paraphrases. The examiner then adjudicates exactly the selected cases, freezes
the labelled file hashes and uses:

```text
sml-g25-campaign qualify-selected PACK_DIR BANK_PIN ANCHOR ANCHOR_PIN \
  PANEL_A A_SHA256 PANEL_B B_SHA256 EXCLUSIONS EXCLUSIONS_SHA256 REPORT_TSV \
  SELECT_A_SHA256 SELECT_B_SHA256
```

The selection digests from the coverage receipt bind exact case/family/language
membership to the same bank, anchor, exclusions and panel index. Labels remain
separately bound to the examiner-issued file hashes. This still runs the full
dense audit and native paired qualification: coverage by itself does not
certify any expert. The targeted panels are not unbiased global accuracy
estimates; retain a separate unselected independent evaluation and retention
suite. No training, serving activation or access to remote hosts is implied.

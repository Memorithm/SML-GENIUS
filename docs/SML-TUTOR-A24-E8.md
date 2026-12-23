# A24 • Les trois facettes de CCOS dans le lecteur Rust

Memorithm, 23 décembre 2026. Profil de recherche sur CPU, désactivé par défaut.
Base [Genius #1326](https://github.com/Memorithm/SML-GENIUS/commit/9205867fa745f68d2554d79f641a94ea79f7958e).
Iris a livré [CCOS #322](https://github.com/Memorithm/CCOS-Enterprise/pull/322).
Genius épingle [le contrat E8](https://github.com/Memorithm/CCOS-Enterprise/blob/36b20924793fcf13c6ee2312709634fcd66ef93c/docs/E8_COMPOSABLE_MEMORY_FACETS.md)
et ses sources à la fusion `36b20924793fcf13c6ee2312709634fcd66ef93c`.

## Entrée et isolation

Le [lecteur](../crates/sml-tutor/src/bin/sml-tutor-a5/native.rs) conserve
`--a23-read`. Avec `--a24-read IMAGE SHA MODE LARGEUR OCTETS JOURNAL`,
la sélection sémantique et temporelle, le graphe dormant et la gestion des
contradictions précèdent la projection E8. Le [module hôte](../crates/sml-tutor/src/ccos/facets.rs)
ouvre un `memory_facets::Catalog` par `Deployment::open_memory_facets`.
Chaque lecture repasse par `Deployment::plan_memory_facets` avec la politique,
l'horloge et les preuves courantes. Une identité et sa révision ne sont lues
et facturées qu'une fois pour l'ensemble des pistes. Un changement de contenu,
une chaîne incomplète ou un dépassement ne livre aucun préfixe. L'hôte doit
fournir la portée attendue indépendamment du cliché, admettre les sources,
borner les entrées avant désérialisation et authentifier les accès.

Le [profil hors ligne](../crates/sml-tutor/src/bin/sml-tutor-a5/facets.rs)
est réservé à des journaux de confiance, privés et immuables pendant le test.
Il constitue une seule population de test, ouvre les seules variantes
demandées et fabrique ses attestations locales à partir du journal. Il ne
sert ni à authentifier un utilisateur ni à lire des données de plusieurs
locataires. Une requête en texte libre ne définit jamais une autorisation.
Chaque ligne UTF-8 est limitée à 1 Mio, chaque annotation à 8 Kio.
La projection vérifie au plus 4 096 visites et 16 références sur 1 024
octets de corps, y compris les candidats analogiques. La limite porte sur
les preuves brutes. Elle ne mesure ni les jetons du prompt ni la mémoire vive.

- Les lignes A23 restent utilisables. Une ligne Z, tiret, JSON séparés par des tabulations annote le passage D immuable immédiatement précédent. Les champs sont définis par `Labels` et le contrat E8. Une ligne H, JSON, texte isole une hypothèse sans passage factuel. L'opérateur fournit les rôles, le domaine, la version, les prérequis, le thème et, le cas échéant, la grandeur demandée. Utiliser une seule procédure pertinente par thème dans ce banc.
- Le lecteur reçoit les corps contrôlés dans son index temporaire et conserve la table des citations. Sur LongMemEval-S sans annotations Z, le premier passage utilisateur retenu par la sélection A23 indique la session. La largeur 1, 2 ou 4 regroupe des tours utilisateur contigus. Aucune procédure ni correspondance analogique n'est inventée pour ces conversations.
- Les prérequis et le but sont des propositions vérifiées par l'hôte. Dans les scénarios, 1 signifie dossier ouvert et 2 signifie mesure examinée. Les étapes ordonnées n'ont aucun accès à un outil. Le [micro-apprentissage SML-Tutor](../crates/sml-tutor/src/ccos/scalar.rs) associe quatre verbes à deux opérations sur entiers non signés à partir d'exemples arithmétiques séparés. Il exige un contrôle distinct pour chaque changement et annule le lot en cas de régression. L'intégrité de la table est vérifiée à l'ouverture. Seules les mesures entières admises, en ordre déclaré après la règle, sont prises en charge. La grandeur est une annotation. Ce test ne démontre ni une compréhension générale de l'AMDEC, ni une induction libre des règles.
- POSIT évalue les candidats interdomaines par les experts de l'image. Le résultat, les arêtes communes, la portée, la preuve et la requête condensée forment une proposition en mémoire. La trace d'essai ne contient qu'un sous-ensemble de ces champs. Aucune écriture de liaison, publication ou exécution de procédure n'a lieu. Une analogie seule reste exclue des faits. Une validation indépendante doit emprunter sa propre piste de preuve.

## Rejeu et retour arrière

`sml-ccos-image upgrade-e8 A23 SHA_A23 NOUVEAU_FICHIER` copie à l'identique
les quinze sections vérifiées et ajoute un profil E8 et la table de calcul
contrôlée. L'image SMGCC002 inclut les poids, les deux experts, le graphe
et l'instantané des connexions CCOS. Les épisodes privés, les habilitations
et leurs preuves restent à part. Ni corpus de test ni état utilisateur dans
le fichier. Les lecteurs concernés sont les exécutables Rust de ce lot.
vLLM et Ollama nécessiteront des chargeurs et des opérations spécifiques.
Le conteneur ne revendique aucune compatibilité directe GGUF.
Le retour arrière consiste à reprendre l'image A23 et son exécutable,
ou le profil de référence A22. L'original n'est jamais réécrit.

```bash
cargo build --release --locked -p sml-tutor --bin sml-ccos-image --bin sml-tutor-a5
target/release/sml-ccos-image upgrade-e8 SML-Genius-A23.smg 82cce47cf0d2cf7d0eac815415280850ee6c553327200a5500b8563a8745e366 SML-Genius-A24.smg
bash scripts/a24/check.sh target/release/sml-tutor-a5 SML-Genius-A24.smg verification-a24
```

Le contrôle local vérifie les sorties hors temps des neuf profils, l'identité
OFF avec A23 pour les mêmes corps, le redémarrage, la stabilité des propositions
et le rejet d'une fausse empreinte. Seuls des cas fictifs sont utilisés.
Les poids privés ne sont pas publiés. Utiliser RemoteOps avec un cœur
déjà accordé pour un essai sur une machine gérée.

## Comparaisons

Le [générateur](../scripts/a24/cases.py) sépare quatre équipements de
développement et douze d'évaluation. Six tâches par équipement et deux langues
produisent 144 questions sur des gabarits répétés. Le texte des questions
ne contient aucun identifiant de document. Les huit premiers bras utilisent
le même journal. L'oracle réduit les entrées aux bonnes preuves, avec les
mêmes annotations de méthode et le même plafond. Les 144 essais sont
appariés. Un refus juste compte pour un succès. Une réponse positive exige
le texte exact et toutes les sessions attendues, sans autre citation.

| Profil | Succès sur 144 | Gagnés | Perdus |
|---|---:|---:|---:|
| OFF, E, A ou EA | 71 chacun | 0 | 0 |
| P, EP, PA ou EPA | 132 chacun | 61 | 0 |
| Oracle | 132 | 61 | 0 |
| EPA sans la table SML-Tutor, image A23 | 84 | 13 | 0 |

Les 61 gains correspondent à 48 calculs et 13 abstentions justifiées. Les
douze échecs restants sont des durées en français. EPA produit 120 propositions
sans promotion. Les groupes témoins restent indispensables. Aucune des trois
facettes n'est activée par défaut à partir de ces résultats.

Le [scoreur](../scripts/a24/score.py) restitue les écarts par question.
Le [complément](../scripts/a24/long_extra.py) requiert les données privées
issues de [la préparation A23](../scripts/a23/prepare.py). Les 32 questions
de date sont inédites sur seize historiques existants. La grille de largeur
et de budget explore une question sur cinq du jeu déjà examiné. Ces mesures
sont exploratoires. Le score LongMemEval est l'égalité normalisée interne,
distincte du jugement officiel. Les journaux, les sorties brutes et les
autorisations doivent rester privés.

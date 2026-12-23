# A18 · Calculer un résultat avec deux observations distinctes

A18 prolonge [A17](SML-TUTOR-A17.md) dans `crates/sml-tutor/src/bin/sml-tutor-a5.rs`. Le moteur par défaut ne change pas. Le mode de recherche fonctionne sur CPU et utilise les sept poids A17 inchangés et un fichier plan.bin de 57 352 octets. Les journaux, corpus et poids restent privés. Aucune activation automatique, aucun appel réseau ni mise à jour des poids au fil de la conversation.

## Décision et preuve

Le perceptron multiclasse moyenné de `scripts/a18/train.rs` apprend sur 66 formulations bilingues déclinées avec douze sujets, soit 792 exemples générés et douze passes. La formation ne lit aucun historique. Le modèle apprend à proposer un plan à partir des mots et des paires de mots adjacents. Une marge insuffisante conserve la réponse du lecteur A17.

Le code contrôle ensuite les indices de la demande, les sujets communs, le rôle et la nature des valeurs. Le prix unitaire exige une division exacte en centimes. Une recette exige un prix par unité et une quantité de même échelle. Les autres calculs sont des différences orientées entre l’objectif et le solde de points, le temps réalisé et le temps cible, la fermeture et l’ouverture, ou le tarif d’origine et le prix payé. Le calcul utilise des entiers avec contrôle des dépassements. Les deux citations identifient les observations sources.

Le filtre `a18-guard` mesure les refus seuls. Le mode `a18` applique ce filtre et tente le calcul. Une réponse antérieure à deux citations ou une justification composée est conservée. Le moteur peut encore échouer à reconnaître la demande ou son sujet, à distinguer deux personnes, à traiter une correction, à retrouver un passage tronqué ou à interpréter une période implicite. Le repère pour « ce mois » est le mois le plus récent parmi les débuts de messages horodatés des 64 derniers passages. Une horloge externe ne fournit aucune date au lecteur. Les autres limites de recherche et de provenance d’A17 s’appliquent.

## Reproduire sur Linux x86-64 avec Rust 1.89.0

Exécuter le rejeu hors ligne avec les poids A17 autorisés et un répertoire de sortie neuf. Le script contrôle les empreintes des sept anciens composants avant et après copie, entraîne uniquement le classifieur de plan puis contrôle son empreinte.

~~~bash
bash scripts/a18/replay.sh a17/weights a18/fit
(cd a18/fit && sha256sum --strict -c COMPLETE)
cargo test --locked -p sml-tutor --bin sml-tutor-a5
cargo build --locked --release -p sml-tutor --bin sml-tutor-a5
bin=target/release/sml-tutor-a5
args=(a6/science.tsv a6/banks a8/banks a9/ccos broad/out a9 a10/full "$(cat a10/full/PIN)" a11/fit/pointer.bin a12/selector.bin a18/fit 1024)
for m in a17 a18-guard a18; do
    "$bin" "--$m-chat" "${args[@]}" "./session-$m" <<'DIALOGUE'
I paid $45 for the vases.
I bought 5 vases.
I paid $70 for the lamps.
How much did I pay per vase?
/reset
I paid $45 for the vases.
I paid $70 for the lamps.
How much did I pay per vase?
DIALOGUE
done
~~~

Le mode A18 doit rendre le prix de 9 dollars avec les références 0 et 1 puis s’abstenir après retrait du nombre de vases. Utiliser des journaux neufs et distincts, conservés en clair. Le retour arrière utilise le binaire A17, ses poids d’origine et son journal témoin.

## Mesure appariée

~~~bash
for m in a17 a18-guard a18; do
    "$bin" "--$m-bench" "${args[@]}" a9/blind.txt > "$m.tsv"
    test "$(wc -l < "$m.tsv")" -eq 500
    cmp <(cut -f1-16 a17.tsv) <(cut -f1-16 "$m.tsv")
done
~~~

La colonne 17 porte la réponse. Les clés de notation restent hors du moteur. Plusieurs exemples de LongMemEval-S ont été inspectés pour comprendre les erreurs d’A17 et ont guidé le développement des règles. Ce banc mesure ici les régressions et les changements constatés sur des cas connus. Une validation indépendante reste nécessaire avant toute promotion.

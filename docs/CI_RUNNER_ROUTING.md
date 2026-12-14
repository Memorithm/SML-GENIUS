# Routage des contrôles logiciels

Le 14 décembre 2026, SML-GENIUS est public. Les contrôles de la
[PR #1256](https://github.com/Memorithm/SML-GENIUS/pull/1256) demandaient le groupe
de VM privées RemoteOps et restaient en file.

Le [contrôleur RemoteOps](https://github.com/Memorithm/RemoteOps/blob/64ebbaf60b58afbeb02eed2e1140e388bda2f28c/ops/runner-fleet/checkupauto-dell-isolated-ci.py)
enregistre les VM `ci-isolated` dans `ci-isolated-private`. Sa vérification
d’admission impose `allows_public_repositories=false`. Le routage des workflows
de SML doit respecter ce périmètre.

## Sélection du runner

Les sept workflows logiciels `ci`, `grok-icm`, `g1-realtext-smoke`,
`weight-publication`, `trusted-promotion-review`, `sml-tutor-example-tests`
et `qwl-dense-boolean-memory` appliquent les choix suivants.

| Contexte | Runner des contrôles ordinaires |
|---|---|
| Le champ `repository.private` est le booléen `false` | `ubuntu-24.04`, GitHub-hosted standard |
| Le dépôt est privé | Pool RemoteOps `ci-isolated` |
| Le champ est absent ou d’un autre type | Pool RemoteOps `ci-isolated` |

La comparaison `toJSON(github.event.repository.private) == 'false'` permet
de distinguer le booléen `false` des valeurs absentes, vides ou textuelles.
Les dépôts privés ne basculent pas automatiquement vers le calcul hébergé.
L’option existante de qualification physique explicite sur `main` conserve son
routage et ses contrôles d’admission dans le job `rust`.

Les commandes Rust, versions épinglées, contrôles obligatoires, permissions
en lecture et révisions extraites sont conservés. Le job Rust ordinaire est
limité à deux compilations et deux threads de test. L’admission des VM privées
conserve sa limite d’un compilateur et d’un thread. Les autres workflows
conservent leurs limites existantes. Le contrat logiciel QWL conserve son
plafond de 20 minutes, un compilateur et un thread de test ; il ne lance
aucune qualification physique.

## Coût et portée

La [documentation GitHub Actions](https://docs.github.com/en/billing/concepts/product-billing/github-actions),
consultée le 14 décembre 2026, indique que le calcul sur les runners standard
GitHub-hosted est gratuit pour les dépôts publics. Les règles de stockage des
artefacts et caches restent distinctes. Cette correction n’ajoute ni artefact
ni cache. Le label choisi désigne un runner standard Linux.

Les jobs de recherche ou de qualification physique spécifiques conservent leurs
workflows et leur routage existants. Un résultat de CI logiciel ne constitue
aucune mesure de performance sur Dell, Thor ou Mac.

Cette correction concerne le choix du runner dans SML. Les groupes, permissions
et services du plan de contrôle Memorithm/RemoteOps conservent leur configuration.

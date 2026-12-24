# A27 • Vérifier deux locataires après réouverture

Memorithm, 23 décembre 2026. Qualification locale du [lecteur A26](SML-TUTOR-A26-CHRONOLOGIE.md) et du [contrat E8](https://github.com/Memorithm/CCOS-Enterprise/blob/36b20924793fcf13c6ee2312709634fcd66ef93c/docs/E8_COMPOSABLE_MEMORY_FACETS.md). Ce banc de recherche ne modifie aucun poids ni le comportement de la commande de lecture.

## Essai synthétique

Le binaire `sml-ccos-replay` ouvre la même image avec `Image::open` dans chaque processus. Il rattache les deux catalogues à la projection du modèle par `Memory::facet_scope` puis utilise `Layer::open` et `Layer::read`. Ces deux appels passent par le déploiement CCOS natif et ses politiques actives. Les deux locataires fictifs ont les mêmes numéros de page, révisions et budgets. Leurs contenus de dix octets et leurs preuves diffèrent.

Le test de départ admet les deux dernières versions. À la réouverture, l’hôte de test fournit uniquement la preuve historique au premier locataire et maintient les deux preuves du second. Le retrait est une entrée du scénario. Aucun droit n’est restauré depuis l’image ou le fichier d’essai.

| Contrôle | Résultat requis |
| --- | --- |
| Révision 2 permise | Un seul corps, dix octets |
| Preuve de révision 2 retirée | Aucun accès au corps courant et aucune substitution par la version 1 |
| Requête historique explicite antérieure à la correction | Version 1 si sa preuve est encore admise |
| Locataire, catalogue ou génération incompatibles | Rejet avant accès au corps |
| Preuve du voisin fournie à la place de la preuve locale | Aucun passage, aucun accès au corps |
| Fournisseur renvoyant le contenu du voisin | Rejet du corps avant transmission |
| Facette désactivée pendant la session | Lecture refusée |
| Fichier tronqué, augmenté ou permuté | Refus avant restauration du catalogue |

Une assertion échouée rend le banc négatif. Les diagnostics ne contiennent aucun dialogue. Le fichier sérialisé contient uniquement des références synthétiques reconstruites localement. Toute autre séquence d’octets est rejetée. Ce protocole ne constitue ni une authentification des appelants, ni un service d’autorisation, ni un essai de reprise après panne physique. Le lecteur hors ligne A26 continue de supposer que le journal fourni par son hôte est admis.

## Reproduction

Dans le dépôt sans données privées, les deux tests emploient une portée factice.

```bash
cargo test --locked -p sml-tutor --bin sml-ccos-replay
```

Le test positif nécessite l’image de recherche A26 déjà admise. Sur un poste autorisé, définir `IMAGE` avec son chemin absolu et `PIN` avec l’empreinte obtenue indépendamment. Ne pas récupérer de modèle depuis la CI. Conserver la destination privée. Les opérations sur un hôte géré restent soumises à l’admission par RemoteOps.

```bash
(
  set -euo pipefail
  umask 077
  cargo build --locked --release -p sml-tutor --bin sml-ccos-replay
  dir=$(mktemp -d)
  bin=${CARGO_TARGET_DIR:-target}/release/sml-ccos-replay
  "$bin" prepare "$IMAGE" "$PIN" "$dir/fixture.json"
  "$bin" resume "$IMAGE" "$PIN" "$dir/fixture.json"
  "$bin" resume "$IMAGE" "$PIN" "$dir/fixture.json"
)
```

Attendre deux lectures courantes au départ, une à chaque reprise et deux lectures historiques dans les trois processus. Le compteur `cross_fetch` vise les demandes interdites avant lecture. Le test séparé du fournisseur incohérent demande volontairement un corps de même taille et vérifie que le lecteur ne le délivre pas.

Le retour arrière consiste à ne plus utiliser ce binaire de test. L’image, la commande A26 et le chemin OFF restent inchangés. Restent à qualifier un hôte physique, sa gestion des droits réels et une banque G25 complète. Aucune conclusion de ce test ne vaut qualification d’un moteur vLLM ou Ollama.

## Verrou du superviseur au redémarrage

Un premier essai parallèle du test d’arrêt d’urgence d’A25 a échoué. Le journal contenait l’arrêt. Cette ancienne assertion ne conservait pas le type de l’erreur de réouverture. Sa cause exacte reste inconnue.

Un test Linux indépendant garde une copie du descripteur du verrou au-delà de la vie du superviseur. Ce cas reproduit de façon déterministe une erreur `Locked` à la réouverture avec le code initial. Tant que le superviseur est vivant, une seconde instance doit toujours obtenir `Locked`. Une fois le journal fermé et le propriétaire libéré, le lecteur doit retrouver immédiatement `EmergencyStopped`, même si la copie du descripteur existe encore.

La garde est construite après acquisition exclusive. Elle libère explicitement le verrou à la destruction dans le processus propriétaire, puis la fermeture normale du fichier reste applicable. Un échec de prise de verrou ne construit aucune garde. Aucun effacement de verrou, nouvelle tentative, changement du journal ou mécanisme de reprise automatique n’est ajouté.

```bash
cargo test --locked -p sml-tutor --lib supervisor::tests
```

Pour annuler ce changement du superviseur, restaurer le fichier `crates/sml-tutor/src/supervisor.rs` de la version A26 et requalifier le binaire avant toute utilisation. Le format du journal est préservé. Aucun superviseur distant n’est modifié par ce test.

# Inférence POSIT de SML-Genius sur GPU physique

Memorithm, préparation du 22 décembre 2026. **Aucune mesure GPU à ce stade.**
Ce banc se branche sur le [chemin Full de #1297](https://github.com/Memorithm/SML-GENIUS/pull/1297).
Il ne change aucune réponse servie, aucun poids et aucun seuil. Il n'appelle
ni les relations supplémentaires, ni la justification de #1300, ni D27.

## Périmètre exact

- Le témoin exécute `Inference::predict_progressive(p, h, bank, 25000, Arm::Full)`
  sur un fil CPU. Les variantes partagent le même modèle, la même banque
  gelée, les mêmes paires, le même ordre et les mêmes tailles de lots.
- Le [module du modèle](../../crates/sml-core/src/posit/nli/progressive/gpu/mod.rs)
  appelle l'encodeur, SBG et MOR sur l'hôte. Il envoie le vecteur d'entrée
  POSIT, l'ancre choisie, les identifiants ordonnés de zéro à quatre experts
  et les huit indices quadratiques du contexte. Aucun verdict n'est envoyé.
- Le [noyau WGSL](../../crates/sml-core/src/posit/nli/progressive/gpu/full.wgsl)
  évalue l'ancre sélectionnée parmi deux par XOR sur le terme constant, les
  singletons et les paires de bits actifs. Il cherche les termes des experts
  dans les poids creux triés et calcule les contributions entières de Full.
  Un groupe de huit invocations traite chaque paire. Les 256 bits renvoyés
  sont injectés dans `PositLoop` avant Delta-KV. La répétition du début du
  cycle natif pour vérifier la page et l'entrée est chronométrée. Le verdict
  final reste calculé sur l'hôte. C'est donc une accélération potentielle
  de la partie POSIT du modèle.
- Après chronométrage, le contrôleur compare sur l'hôte la page et la
  sélection ordonnée d'experts avec la référence CPU. Il contrôle dans la
  réponse du GPU le numéro d'envoi, la position et les 256 bits avant
  Delta-KV. La somme des votes est commutative. Sa valeur ne peut donc pas
  attester l'ordre d'évaluation interne des experts sur le GPU.
  La classe finale et l'empreinte de chaque tour complet doivent être
  identiques à celles du témoin. Au premier écart ou défaut du GPU, aucune
  mesure n'est publiée. Le CPU ne remplace jamais une sortie GPU absente
  ou erronée.
- [Le relevé PVP de Memorithm du 7 octobre 2026](https://github.com/Memorithm/SML-GENIUS/blob/agent/ecosystem-roadmap/.agent/SML_GENIUS_ECOSYSTEM_ROADMAP.yaml#L484-L505)
  consigne 178 divergences avec la transition automatique et trois processus
  sur trois exacts avec la transition explicite dans une [autre étude](https://github.com/Memorithm/FLAT-ATTENTION/pull/344).
  L'origine de ces écarts reste inconnue. Après la copie et avant la soumission,
  [le banc](src/device.rs) demande donc explicitement la transition
  `COPY_DST → MAP_READ` du tampon de retour avec
  `CommandEncoder::transition_resources` de wgpu 25.0.2.
  La première lecture doit réussir. Aucune seconde lecture ne rattrape un échec.

## Vérifications sans matériel

Depuis la racine de SML-Genius, Rust 1.89.0 avec les dépendances verrouillées
déjà disponibles. La compilation du noyau en SPIR-V par Naga valide sa structure.
Elle ne démontre ni sa correction sur Thor ni sa vitesse.

```bash
set -euo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo test --locked --offline -p sml-core --lib posit::nli::progressive::gpu
cd research/posit-inference-gpu
cargo fmt -- --check
cargo clippy --locked --offline --all-targets -- -D warnings
cargo test --locked --offline
cargo build --locked --offline
```

Le mode `--check-input diagnosis.input diagnosis.sha256`, lancé depuis le
répertoire contenant les deux fichiers avec le binaire ainsi produit, contrôle
les deux empreintes sans charger le modèle et sans demander d'adaptateur.
Le manifeste de l'étude indépendante est lié au SHA-256
`59a80ee224dafd87e8a9c1d2af491896021cc5d518f713b707cb05422eece1f2`.
Les examens historiques comme `hans-constituent.input corpora.sha256` et
`diag-cause.input extra.sha256` sont aussi acceptés. Les lignes de TRAIN,
les étiquettes et les chemins libres sont refusés.

## Essai physique distinct à préparer dans RemoteOps

Le plan de contrôle devra épingler une révision acceptée et ses empreintes,
vérifier le matériel et sa disponibilité, réserver Thor exclusivement avec
le verrou partagé des études POSIT et les protections GPU de RemoteOps,
puis imposer les budgets de temps et de mémoire. En cas d'occupation ou de
statut inconnu, reporter l'étude. Aucun lancement automatique ou concurrent
avec le diagnostic CPU. Le binaire vérifie en plus le contexte manuel de
RemoteOps sur main, la première tentative de CHECKUPAUTO, le runner Linux
ARM64 de Thor et le choix explicite `approve-one-posit-gpu-comparison`.
Ces variables ne prouvent pas à elles seules la réservation de la machine.

La future exécution utilisera une compilation release hors ligne dans un
répertoire temporaire, les deux arguments relatifs du panneau choisi et son
manifeste, le fichier privé `trial.bin` et les cinq fichiers
`packs/{64,512,4096,12500,25000}.g25` de la même génération que #1297.
Les ancrages, le plan et la chaîne des poids sont vérifiés dans
[le binaire](src/main.rs). Aucune publication de texte, de poids ou de verdict
individuel. Un seul adaptateur Vulkan intégré ou discret doit être admissible.
Le binaire refuse les adaptateurs logiciels, virtuels, inconnus ou ambigus.
L'identité annoncée par le pilote restera à vérifier côté RemoteOps.

## Mesures attendues

- Lots unitaires et lots de 32, ramenés à l'effectif du panneau s'il est
  inférieur à 32. Au moins 32 intervalles par taille. L'ordre des deux bras
  alterne et chaque taille parcourt un nombre entier de fois toutes les
  paires. Ces répétitions servent au chronométrage.
- Les p50 et p95 utilisent les indices entiers n/2 et 95n/100 de la série
  triée des **latences par lot** en nanosecondes. Le débit est le nombre
  de paires divisé par la durée totale de ces appels. Le coût inclut
  encodage, routage, calcul, transferts du lot (96 octets par paire vers
  le GPU et 40 au retour), synchronisation et lecture native du verdict.
  Les vérifications croisées et les journaux sont en dehors des intervalles.
- Rapporter séparément chargement commun, premier parcours CPU, préparation
  du GPU avec transfert initial des poids et première requête GPU. Les
  percentiles concernent ensuite les poids résidents.
- Rapporter le pic de mémoire du processus avant l'ouverture du GPU puis
  celui du processus combiné, en Kio, la taille logique des tampons en
  octets et le maximum des relevés des compteurs Vulkan de tampons entre
  les envois. Ils ne mesurent pas un pic exhaustif de mémoire vidéo.
  Ne pas les additionner au RSS sur une architecture à mémoire partagée.
- Toute comparaison ultérieure à un Transformer doit reprendre exactement
  ces paires et leur ordre, les classes, les étiquettes et la convention
  binaire de HANS. Mesurer exactitude, corrections et pertes par langue et
  classe, latence, paires par seconde et mémoire avec les mêmes frontières
  de calcul et de transfert. Le débit de génération en tokens/s est hors sujet.

Le retour à la référence consiste à ne pas appeler ce binaire. Aucun moteur
GPU supplémentaire n'est requis pour construire le modèle ou le diagnostic.

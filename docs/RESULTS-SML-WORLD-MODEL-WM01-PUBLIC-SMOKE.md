# WM01 — Résultats du contrôle public en Rust

Base SML-GENIUS : 421d81fc4c8f761fb56cf4d4fab0b41d2b6ab348. Protocole initial : commit local ec5a563015a5fcb0fae7744be953397e83296ab8, figé avant code et mesure. Exécution CPU isolée, Rust 1.89.0 avec avertissements bloquants, sans accès à un modèle entraîné ni à une machine partagée.

## Vérifié

Six tests du banc passent sur les vrais primitives ANF du crate `sml-core` : coefficients appris qui changent avec les trajectoires TRAIN, oracle fermé indépendant, maintien/retrait sous occlusion, abstention sur préfixe ambigu, absence de fuite depuis les vérités du score et effet de l'assimilation sans réentraînement.

- **Support visible, objet occulté** : position exacte sur 144/144 pas avec maintien et 144/144 après retrait, soit 288/288, couverture complète, dans la dynamique d'entraînement. Les témoins persistance/vitesse constante ont 0/144 après retrait, mais 144/144 au maintien : le contrôle n'est pas uniformément facile.
- **Support lui aussi caché** : 10 abstentions sur 10 pas ambigus (cinq pas par scène appariée). Les deux dynamiques possibles n'ont aucune observation causale distinctive à ces instants. Ne pas traiter les abstentions comme des succès de prédiction.
- **Accélération hors TRAIN, seconde occultation après réapparition** : erreur absolue moyenne de 3,33 unités avec assimilation contre 55,33 sans assimilation, 6,67 pour le témoin vitesse constante. Aucun des 36 pas n'est prédit exactement : l'assimilation corrige la trajectoire, mais le coefficient appris n'est pas réappris et son changement de régime n'est pas qualifié.

Un pas de temps dans une scène n'est pas un échantillon statistique indépendant. Ces chiffres sont déterministes, sur le banc public annoncé, sans loi analytique passée en entrée, mais avec un biais explicite pour les différences secondes et le contexte de support. Ils ne constituent pas une mesure de SML-GENIUS complet, ni une preuve de généralisation en physique ou en vision.

## Reproduire

Dans le workspace SML : `cargo test --locked -p sml-core --example world_model_testtest_wm01` et `cargo run --locked -p sml-core --example world_model_testtest_wm01`. Le crate est aussi compilable en Rust 1.89.0 sans résolveur de dépendances : compiler `crates/sml-core/src/lib.rs` comme rlib `sml_core`, puis l'exemple avec `--extern sml_core=...`. Les champs `total`, `issued`, `exact` et `abs_error_sum` permettent de rétablir les mesures. Le vrai Testtest reste fermé.

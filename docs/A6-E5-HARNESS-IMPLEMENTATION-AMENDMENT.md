# A6-E5 — amendement d'implémentation du harnais, AVANT toute exécution sur Flaubert

**Statut : écrit le 3 décembre 2026, avant toute exécution du harnais sur le corpus Flaubert. Le harnais n'a tourné que sur des corpus de substitution (synthétique et CC0).** Ce document ne modifie aucun seuil des préenregistrements [A6-E5-SPECTRAL-BEAM-PREREGISTRATION.md](A6-E5-SPECTRAL-BEAM-PREREGISTRATION.md) et [A6-E5-NUMERIC-FROZEN-BEFORE-CODE.md](A6-E5-NUMERIC-FROZEN-BEFORE-CODE.md). Il fixe les points que ces textes laissaient ouverts, pour que le binaire `sml-a6e5-flaubert-bench` les applique sans choix après lecture des données.

## Segments

- TRAIN = les 80 % initiaux (`CharSplits`). Dans TRAIN, en octets contigus : `TRAIN_fit` = [0, 60 %), `TRAIN_probe` = [60 %, 80 %), `TRAIN_inner_VAL` (A) = [80 %, 100 %). Chaque segment a sa propre disposition à 64 voies, avec un contexte réinitialisé, et ses événements commencent à t ≥ 4.
- `E` = [0, 80 %) de TRAIN, soit `TRAIN_fit` et `TRAIN_probe` en un seul segment : 459 008 événements sur Flaubert. Toutes les tables de comptes déployées, pour tous les bras, sont ajustées sur E. Le TRAIN complet (573 824 événements) dépasse le plafond de 500 000 lignes de `SparseByteBackoff` et de `fit_joint`. On applique donc le même plafond à tous les bras.
- NG4 Witten–Bell : `NG4_fit` (sur `TRAIN_fit`) produit les résidus de Walsh sur `TRAIN_probe` et les références du faisceau sur A ; les deux sont hors échantillon. `NG4_E` (sur E) sert aux lignes OOF de l'arbitre sur A. `NG4` déployé (sur tout TRAIN) est **le même pour tous les bras** en VAL et en TEST.

## Proposition et sélection

- Résidus : 8192 lignes au plus de `TRAIN_probe`, prises à pas constant dans l'ordre des voies, sans filtre sur les erreurs. 96 masques (32 bits, 32 paires XOR, 32 triplets XOR de la grammaire publique A6-E3). Les 24 meilleurs servent de graines.
- Faisceau séquentiel : on fait au plus 8 étapes de `discover_beam`, avec λ = 0,1 dans le score du noyau. À l'étape s, la référence de chaque ligne de A est le modèle courant : `0,9·NG4_fit + 0,1·p_local(signature des s portes déjà retenues, α)`, avec des comptes sur `TRAIN_fit`. Une porte est retenue si son gain MDL ajusté est strictement positif. On s'arrête si aucune porte n'est retenue ou si la porte retenue l'a déjà été.
- RAW32 Beam reprend le même noyau, le même score et la même valeur de W, limité aux 32 masques à un seul bit (24 graines par score de Walsh) et à une profondeur de 1.
- Les contrôles RAW32 greedy et ANF greedy reprennent le critère LOO exact d'A6-E3 (β = 128) sur E, avec 8 portes. ANF-JOINT #517 appelle `fit_joint` sur E avec sa configuration par défaut.
- Grille choisie sur l'outer VAL, chaque famille séparément : W ∈ {16, 32}, γ ∈ {1, 2}, α ∈ {0,5 ; 4}, τ ∈ {16, 64}. Le mélange fixe utilise λ ∈ {0 ; 0,1}, et λ = 0 reproduit NG4. En cas d'égalité, la première configuration de la grille l'emporte.

## Arbitre

- L'arbitre est ajusté sur les lignes de A, avec les experts `NG4_E` et la table E ; on a `fitted_until = |E| < scored_at`. Les hyperparamètres sont ceux gelés : 16 époques, η = 0,02, L2 = 10⁻³, b = −3.
- Les signaux restent les quatre signaux gelés. Le support est le compte de la signature complète dans la table E, avec `N_cap = 65 536`. Le coût est le nombre de termes de parité des portes retenues, divisé par 24 (le maximum : 8 portes de 3 termes). C'est une constante par modèle, déclarée comme telle.
- En déploiement, NG4 est réajusté sur tout TRAIN, et les poids de l'arbitre restent gelés.

## Gel avant TEST et critères

- Avant de lire TEST, le binaire publie chaque choix (familles, configurations, portes, poids de l'arbitre en bits IEEE) et leur SHA-256 dans `A6_E5_FROZEN`. Sans `--open-test`, TEST n'est jamais évalué. Avec `--open-test SHA`, TEST ne s'ouvre que si le SHA recalculé est égal à celui publié par une exécution VAL précédente.
- **REPRESENTATION_PASS** : le pipeline doit être en dessous de min(RAW32 Beam en mélange fixe, RAW32 Beam + BACKOFF + arbitre) − 0,01 bit/octet, et en dessous d'ANF greedy − 0,01. Il faut aussi au moins une porte composée qui diffère, quelque part sur TRAIN, de chacun des 32 bits bruts et de leur complément. Le choix du plus fort des deux bras RAW Beam est la lecture stricte.
- **MODEL_PASS** : REPRESENTATION_PASS, et le pipeline doit être en dessous de NG4 − 0,02, d'ANF-JOINT − 0,02 et du faisceau spectral sans BACKOFF ni arbitre − 0,02.
- **RESOURCE_GATE** : ce critère est publié, mais il n'entre pas dans la décision. Les tables, le backoff et l'arbitre (en octets logiques) doivent tenir dans 8 Mio au plus. Le coût de décodage doit rester au plus le double de celui du contrôle RAW Beam **apparié**, c'est-à-dire RAW32 Beam + BACKOFF + arbitre, mesuré sur VAL sur le même runner. Le rapport au RAW Beam en mélange fixe est publié aussi : les signaux de l'arbitre calculent environ 768 logarithmes par événement, ce qui rend ce rapport de l'ordre de 10 à 16 sur les corpus de substitution.
- Le bootstrap porte sur des blocs de voies : 1000 répétitions, graine 20261012, IC à 95 %. Les différences par voie sont publiées pour chaque bras. Ablation : le pipeline gelé sans ses portes composées, réajusté avec les mêmes hyperparamètres. Le planificateur de matérialisation (`anf_e5_materialization`) est alimenté par des coûts mesurés sur les contextes VAL.

## Contrôles du code

Les tests unitaires du binaire vérifient : le dictionnaire de 96 masques et les 128 portes publiques contre `WideAnfGate` ; le refus de tout corpus autre que Flaubert en mode gelé ; un bootstrap déterministe ; le rejet des bits bruts et de leurs compléments comme « composés » ; et le déterminisme d'une exécution complète. Sur un corpus synthétique où le bit de poids faible vaut, dans 95 % des cas, le XOR des bits de poids faible des retards 1 et 2, le faisceau retrouve le masque `0x101` et la décision est MODEL_PASS. Ce résultat valide uniquement le câblage, pas une hypothèse sur le français.

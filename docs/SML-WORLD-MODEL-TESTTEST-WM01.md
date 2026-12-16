# WM01 — Testtest d'apprentissage observationnel

Base SML-GENIUS : 421d81fc4c8f761fb56cf4d4fab0b41d2b6ab348. Protocole initial, avant exécution du banc. Ce lot ne modifie aucun modèle de production et ne réutilise ni ENG-1c TESTTEST ni les corpus d'évaluation existants.

## Question
Un prédicteur d'état peut-il apprendre sur des trajectoires visibles, propager l'état pendant une occlusion, distinguer retrait du support et simple occultation, et réviser un état incompatible avec une nouvelle observation ? Pas d'action, d'image ou de Transformer requis.

## Données et contrat
- Scènes synthétiques 1D d'un objet au-dessus d'un support. La position et le fait observable « support présent » sont les seules entrées; l'absence d'une mesure est explicite. Le générateur et l'oracle sont hors du prédicteur. Pas de hauteur future, vitesse vraie, accélération vraie, identifiant de scène ni horizon de masque fournis au prédicteur. Pas d'impact au sol dans WM01.
- TRAIN : 32 trajectoires pleinement visibles, hauteurs 200–231, maintien/retrait, accélération constante du générateur inconnue du candidat. Le candidat estime les différences secondes entières conditionnées au support en ne lisant que trois observations consécutives visibles. Pas de physique instanciée dans le candidat : le biais de représentation (position, vitesse, différence seconde et séparation par support) est explicite. Encodage des deux coefficients appris en ANF native de SML.
- PUBLIC_SMOKE : 12 hauteurs 1000–1011 × 3 durées d'occlusion (2, 4, 6 pas), même scénario à support maintenu et retiré. Deux autres scènes appariées à 1500 cachent aussi le support à la divergence : les préfixes visibles sont identiques, les hauteurs vraies diffèrent. 12 scènes hors régime à 2000–2011 vérifient l'assimilation après réapparition et un second masque.
- Pas de sélection sur le smoke public. Le vrai TESTTEST doit être gelé par une autre personne ou un autre générateur, inclure plusieurs régimes, formes de trajectoires, masques et contacts inédits, et rester fermé jusqu'à un candidat exact. Ce dépôt ne contient pas ce TESTTEST secret.

## Témoins et mesures
Persistance de dernière position, extrapolation à vitesse constante, référence dynamique apprise avec filtre d'observation et variante sans assimilation. Prédiction causale à un pas sur flux, sans correction interne à partir d'une cible masquée. Mesurer couverture, erreur absolue et exactitude sur les pas masqués, séparément par scénario ; abstention distincte d'échec. Ne pas comparer l'erreur conditionnelle à couverture différente sans le dire. Couverture et abstention attendues sur le préfixe non identifiable; mesurer le retour à l'exactitude après nouvelle observation dans le régime connu. La réapparition n'enseigne pas un nouveau coefficient global; le cas hors régime ne doit pas être vendu comme une découverte en ligne de la dynamique.

## Admission
CPU Rust local borné, sans dépendance de modèle, GPU, Mac, Thor, donnée externe ou action distante. Un succès du smoke valide le câblage et la sensibilité aux contrôles, pas l'apprentissage de la physique réelle ni le modèle SML-GENIUS complet. La prochaine étape est d'adapter le predict/observe au véritable état récurrent SML et de figer un TESTTEST indépendant avant toute mesure.

# LANGLANDS-ANF-04 | Comparaison DEV préspécifiée

Base SML-GENIUS `361f0bb4161e3bf79fefb08903ab64a4213ef507` (#1427).
Aucun changement de production. Une correction des adresses ne suffit jamais à promouvoir un modèle.

1. Un seul apprentissage Tutor par configuration sur le TRAIN autorisé ANF-03
   (`da030ec9208afc45cbe0ce79b85391609e86435bfe1191c0ddcff8b6fda26e4b`).
   Conserver l'ordre des six actions, les dix traits, la sélection des prémisses,
   le lissage α=4, les égalités départagées dans l'ordre de la grammaire.
   Aucun ajustement après mesure.
2. DEV principal neuf, 24 en-têtes gln provenant de 24 fichiers distincts hors des fichiers
   du préfixe de découverte de 160 lignes, avant tout essai de tactique.
   Prendre dans l'ordre de l'inventaire les premiers éligibles selon holdout04.py
   (déduplication normalisée, exclusion des identifiants longs hors vocabulaire).
   Vérifier leur élaboration sous autoImplicit false. Pas de remplacement selon succès.
   DEV de réplication séparé, 244 énoncés miniF2F Valid, déjà étudié dans #1427.
   Aucun regroupement des dénominateurs. Aucun accès aux épreuves officielles réservées.
3. Avant de scorer les politiques, mesurer la réunion des six actions
   `norm_num at * <;> {assumption, omega, ring, linarith, nlinarith, simp_all}`
   sur chaque DEV. Une preuve nécessite un succès Lean isolé et un contrôle des axiomes.
   Les incidents restent dans le dénominateur, sans crédit. Montrer aussi une borne haute
   si toutes les lignes encore incertaines étaient prouvables. Les maxima constants
   observés sur DEV sont descriptifs et ne deviennent jamais une politique.
4. À largeur totale 8, réserver trois bits pour l'action et au plus cinq produits ANF
   de contexte sélectionnés sur TRAIN. Comparer à l'ancienne projection, aux variantes
   fixe, linéaire et sans prémisses de chacune des deux architectures et à la référence
   constante nlinarith puis omega. Figer les choix pour les 1 024 signatures, hors oracle.
5. Mesurer pass@1 du premier choix, puis succès en deux essais distincts.
   Protocole ancré ANF-03 à deux essais, nlinarith puis premier choix (omega si redondant).
   Mesurer aussi les deux premiers choix libres pour isoler l'effet de l'ancrage.
   Les essais s'arrêtent au premier succès. Le même couple énoncé/action partage
   le même verdict pour tous les bras. Les comparaisons sont appariées.
6. Exiger un gain strict **et** aucune perte face à chacun des meilleurs ex æquo
   à chaque budget, sur les deux panels, sans ambiguïté due à un incident.
   Sinon ne pas promouvoir. Rapporter le verrou de couverture séparément de la marge
   récupérable par le routage. Ne pas élargir TRAIN ni consulter TEST ou MATH-500.

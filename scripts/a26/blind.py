"""A final bilingual stress panel. Written after freezing the reader.
Twelve paired scenarios, 24 questions. No statistical independence claim.
"""
from pathlib import Path
import json
import sys

out = Path(sys.argv[1])
tests = [
    ("withdrawal",
     ["J’ai actuellement 14 plans pour le musée.", "Mon inventaire de plans pour le musée est à vérifier."],
     ["I currently have 14 plans for the museum.", "My inventory of plans for the museum is unverified."],
     "Combien de plans ai-je actuellement pour le musée ?", "How many plans do I currently have for the museum?", None, None, []),
    ("different-scope",
     ["J’ai actuellement 6 vélos pour le centre.", "Le nombre de vélos pour le parc reste à confirmer."],
     ["I currently have 6 bikes for the center.", "The number of bikes for the park is unconfirmed."],
     "Combien de vélos ai-je actuellement pour le centre ?", "How many bikes do I currently have for the center?", "6", "6", [1]),
    ("verbal-change",
     ["J'ai actuellement 8 sacs.", "Depuis le déménagement, je n'en ai gardé que deux."],
     ["I currently have 8 bags.", "Since moving, I've only kept two of them."],
     "Combien de sacs me reste-t-il ?", "How many bags have I kept?", "2", "2", [1,2]),
    ("numeric-change",
     ["J’ai actuellement 14 registres.", "Rectification, j’ai 12 registres."],
     ["I currently have 14 ledgers.", "Correction, I have 12 ledgers."],
     "Combien de registres ai-je actuellement ?", "How many ledgers do I currently have?", "12", "12", [2]),
    ("negated",
     ["Il paraît que je passerai au phare vendredi.", "J'ai annulé mon passage au phare."],
     ["I might drop by the lighthouse on Friday.", "I cancelled my visit to the lighthouse."],
     "Quel jour ai-je visité le phare ?", "When did I visit the lighthouse?", None, None, []),
    ("speaker",
     ["Le mot grenat me plaît.", "@Je préfère grenat à rubis."],
     ["I like the word garnet.", "@I prefer garnet to ruby."],
     "À quelle date ai-je tapé « grenat » ?", "On what date did I type “garnet”?", "2026-03-15", "2026-03-15", [1]),
    ("two-dates",
     ["On disait lune rousse.", "J'ai entendu lune rousse à nouveau."],
     ["We used to say copper moon.", "I heard copper moon again."],
     "À quelle date ai-je dit « lune rousse » ?", "On which date did I say “copper moon”?", None, None, []),
    ("quotation",
     ["Au retour, j'ai noté : sel marin.", "Depuis, j'utilise du sel fin."],
     ["On returning I wrote down sea salt.", "Since then, I have used table salt."],
     "Quel jour ai-je écrit l’expression « sel marin » ?", "What day did I write the phrase “sea salt”?", "2026-03-15", "2026-03-15", [1]),
    ("explicit-interval",
     ["J'ai envoyé mon colis le 28/02/2024.", "J'ai reçu mon colis le 04/03/2024."],
     ["I sent my parcel on 2024-02-28.", "I received my parcel on 2024-03-04."],
     "Combien de jours après avoir envoyé mon colis ai-je reçu mon colis ?", "How many days after I sent my parcel did I receive my parcel?", "5 jours", "5 days", [1,2]),
    ("routine",
     ["Je vais habituellement au marché à 07:25.", "Aujourd'hui exceptionnellement, je pars à 09:00."],
     ["I usually go to the market at 07:25.", "Just for today, I leave at 09:00."],
     "À quelle heure vais-je habituellement au marché ?", "What time do I usually go to the market?", "07:25", "07:25", [1]),
    ("event-not-note",
     ["J’ai acheté mon vélo le 11/01/2025.", "Le vélo est rouge."],
     ["I bought my bicycle on 2025-01-11.", "The bicycle is red."],
     "Quand ai-je acheté mon vélo ?", "When did I buy my bicycle?", "2025-01-11", "2025-01-11", [1]),
    ("wrong-actor",
     ["Mon fils visite la bibliothèque chaque mois.", "@Je visite la bibliothèque chaque semaine."],
     ["My son visits the library every month.", "@I visit the library every week."],
     "À quelle fréquence je visite la bibliothèque ?", "How often do I visit the library?", None, None, []),
]
with (out/"blind.in").open("x") as plain, (out/"blind.oracle").open("x") as direct, \
        (out/"blind.gold").open("x") as labels:
    for skill, fr, en, qf, qe, af, ae, keys in tests:
        for lang, entries, prompt, answer in [("fr", fr, qf, af), ("en", en, qe, ae)]:
            for i, body in enumerate(entries, 1):
                date = ("2026/03/15 (Sun)", "2026/03/16 (Mon)")[i-1]
                role = "assistant" if body.startswith("@") else "user"
                line = f"D\t{i}\t{date} 20:54 {role} {body.removeprefix('@')}"
                print(line, file=plain)
                if i in keys or not keys:
                    print(line, file=direct)
            for stream in (plain, direct):
                print("Q", "-", prompt, sep="\t", file=stream)
            print(json.dumps([lang+"-"+skill, answer, keys]), file=labels)

"""Second, post-freeze transfer panel. Keep separate from cases.py and public scores.
French/English paraphrases, ellipsis, corrections and cross-speaker distractors.
"""
from datetime import date, timedelta
from pathlib import Path
import json
import sys

out = Path(sys.argv[1])
places = [("refuge", "shelter"), ("chantier", "worksite"), ("moulin", "mill"),
          ("laboratoire", "laboratory"), ("studio", "studio"), ("garage", "garage")]


def entry(day, text, actor="user"):
    return f"{day:%Y/%m/%d} ({'Mon Tue Wed Thu Fri Sat Sun'.split()[day.weekday()]}) 15:43 {actor} {text}"


with (out/"variants.in").open("x") as plain, (out/"variants.oracle").open("x") as direct, \
        (out/"variants.gold").open("x") as labels:
    for j, pair in enumerate(places):
        start = date(2025, 1, 25) + timedelta(days=55*j)
        end = start + timedelta(days=8+j)
        d1, d2, d3 = [end+timedelta(days=i) for i in [3, 5, 8]]
        for k, place in enumerate(pair):
            lang = ("fr", "en")[k]
            def tr(fr, en):
                return (fr, en)[k]

            def ask(topic, rows, text, value, keys):
                for i in (range(len(rows)) if j%2 else reversed(range(len(rows)))):
                    print("D", 10+i, rows[i], sep="\t", file=plain)
                    if i in keys or not keys:
                        print("D", 10+i, rows[i], sep="\t", file=direct)
                for f in (plain, direct):
                    print("Q", "-", text, sep="\t", file=f)
                print(json.dumps([lang+"-"+topic, value, [i+10 for i in keys]]), file=labels)

            tag = tr(f"projet {place}", f"{place} project")
            first = entry(d1, tr(f"Le {start:%d/%m/%Y}, j’ai revu le {tag}.", f"I reviewed the {tag} on {start}."))
            second = entry(d3, tr(f"Le {tag} se poursuit.", f"The {tag} is still underway."))
            echo = entry(d2, tr(f"Je connais le {tag}.", f"I know the {tag}."), "assistant")
            ask("quoted", [first, echo, second],
                tr(f"Quand ai-je dit « {tag} » pour la première fois ?", f"When did I first say “{tag}”?"),
                str(d1), [0])
            ask("paraphrase", [first, echo, second],
                tr(f"À quelle date remonte ma dernière mention de « {tag} » ?", f"What was the date of my last mention of “{tag}”?"),
                str(d3), [2])
            ask("echo-only", [echo],
                tr(f"Ai-je moi-même déjà écrit « {tag} » et si oui à quelle date ?", f"When, if ever, did I write “{tag}” myself?"),
                None, [])
            a = entry(d1, tr(f"J'ai envoyé le devis du {tag} le {start:%d/%m/%Y}.", f"I sent the quote for the {tag} on {start}."))
            b = entry(d2, tr(f"J'ai reçu la validation du {tag} le {end:%d/%m/%Y}.", f"I received approval for the {tag} on {end}."))
            elapsed = tr(f"{8+j} jours", f"{8+j} days")
            ask("interval", [a, b],
                tr(f"Combien de jours se sont écoulés entre l'envoi du devis et la validation du {tag} ?",
                   f"How many days elapsed between sending the quote and approval of the {tag}?"), elapsed, [0, 1])
            ask("ellipsis", [a, b],
                tr("Après avoir envoyé le devis, combien de jours ai-je attendu pour avoir le feu vert ?",
                   "After submitting the quote, how many days did I wait to get the go-ahead?"), elapsed, [0, 1])
            def state(day, n):
                return entry(day, tr(f"J'ai actuellement {n} badges pour le {tag}.", f"I currently have {n} badges for the {tag}."))
            q = tr(f"Combien de badges ai-je actuellement pour le {tag} ?", f"How many badges do I currently have for the {tag}?")
            n = 4+j
            report = entry(d3, tr(f"J'ai actuellement {n+1} badges pour le {tag}.", f"I currently have {n+1} badges for the {tag}."), "assistant")
            ask("speaker", [state(d1, n), report], q, str(n), [0])
            corr = entry(d2, tr(f"Rectification pour le {tag}, il ne me reste que {n-1} badges.",
                                f"Correction for the {tag}, I have only {n-1} badges left."))
            ask("revision", [state(d1, n), corr, report], q, str(n-1), [1])
            uncertain = entry(d3, tr(f"Je ne sais plus combien de badges j'ai pour le {tag}.",
                                      f"I no longer know how many badges I have for the {tag}."))
            ask("withdrawn", [state(d1, n), uncertain], q, None, [])
            time = f"1{j}:25"
            old = entry(d1, tr(f"Je passe au {place} à 09:00.", f"I stop at the {place} at 09:00."))
            new = entry(d2, tr(f"Désormais, je passe au {place} à {time} chaque matin.", f"I now stop at the {place} at {time} every morning."))
            ask("habit", [old, new], tr(f"À quelle heure est-ce que je passe au {place} désormais ?",
                                          f"What time do I stop at the {place} these days?"), time, [1])
            freq = tr("chaque semaine", "every week")
            routine = entry(d2, tr(f"Je visite le {place} {freq}.", f"I visit the {place} {freq}."))
            ask("frequency", [routine], tr(f"À quelle fréquence je visite le {place} ?", f"How often do I visit the {place}?"), freq, [0])

"""Follow-up panel written after the revision fix. Use once as an additional
transfer measurement. Never a replacement for the first paraphrase panel.
"""
import json
from pathlib import Path
import sys

out = Path(sys.argv[1])
words = [("jetons", "tokens"), ("bocaux", "jars"), ("rouleaux", "rolls"),
         ("crayons", "pencils"), ("cartons", "boxes"), ("lampes", "lamps")]


def row(s, who="user", day=2):
    date = ["2026/04/12 (Sun)", "2026/04/13 (Mon)", "2026/04/14 (Tue)"][day]
    return f"{date} 08:31 {who} {s}"


with (out/"updates.in").open("x") as plain, (out/"updates.oracle").open("x") as direct, \
        (out/"updates.gold").open("x") as labels:
    for j, pair in enumerate(words):
        for k, item in enumerate(pair):
            lang = ("fr", "en")[k]
            def tr(fr, en):
                return (fr, en)[k]

            def number(n, loc):
                return tr(f"{n} {item} pour le {loc}", f"{n} {item} for the {loc}")
            location = tr("kiosque", "kiosk")
            alt = tr("chalet", "cabin")
            old = number(j+10, location)
            new = number(j+1, location)
            other = number(j+1, alt)
            question = tr(f"Combien de {item} ai-je actuellement pour le {location} ?",
                          f"How many {item} do I currently have for the {location}?")
            base = row(tr(f"J'ai actuellement {old}.", f"I currently have {old}."), day=0)
            fix = tr(f"Mise à jour : j'ai {new}.", f"Update: I now have {new}.")
            reject = tr(f"Je ne peux plus garantir le nombre de {item} pour le {location}.",
                        f"I lost track of the number of {item} for the {location}.")

            def ask(skill, more, n, key=None):
                rows = [base, *more]
                for i in (reversed(range(len(rows))) if j%2 else range(len(rows))):
                    print("D", 21+i, rows[i], sep="\t", file=plain)
                    if key is None or i == key:
                        print("D", 21+i, rows[i], sep="\t", file=direct)
                for f in (plain, direct):
                    print("Q", "-", question, sep="\t", file=f)
                refs = [key+21] if key is not None else []
                print(json.dumps([lang+"-"+skill, None if n is None else str(n), refs]), file=labels)

            ask("replace", [row(fix)], j+1, 1)
            ask("wrong-place", [row(tr(f"Ce matin, j'ai actuellement {other}.", f"I currently have {other} this morning."))], j+10, 0)
            ask("mistaken-speaker", [row(fix, "assistant")], j+10, 0)
            ask("uncertain", [row(reject)], None)
            ask("resumed", [row(reject, day=1), row(fix)], j+1, 2)
            ask("withdraw", [row(fix, day=1), row(reject)], None)
            ask("overlap", [row(fix), row(tr(f"J'ai actuellement {old}.", f"I currently have {old}."))], None)
            ask("pending", [row(tr(f"Pour le {location}, mon décompte de {item} est à confirmer. Je retire mon chiffre.",
                                  f"My count of {item} for the {location} is unconfirmed. I withdraw it."))], None)

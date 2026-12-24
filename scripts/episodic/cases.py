"""Bilingual maintenance conversations over several sessions, and claim checks.

Usage: cases.py NEW_DIR
Five sets with different wording, subjects and values. `dev` may guide a fix.
`final`, `sealed`, `third` and `last` were written in that order, each one after
the failures of the previous one had been studied, and read once. The first
reading is the measure; afterwards a set only guards against regressions.
Rows follow the A23 journal; labels are written apart and never enter a prompt.
"""
from pathlib import Path
import datetime, json, random, sys

out = Path(sys.argv[1]); out.mkdir()
MONTHS = "January February March April May June July August September October November December".split()
SETS = {
    "dev": dict(seed=11, en=["mixer", "boiler", "forklift", "lathe"], fr=["le malaxeur", "la fraiseuse", "le palan", "la chaudière"]),
    "final": dict(seed=47, en=["furnace", "winch", "turbine", "extruder", "centrifuge", "chiller", "grinder", "hoist"],
                  fr=["le broyeur", "la centrifugeuse", "le four", "la turbine", "l’extrudeuse", "le treuil", "la presse", "le séchoir"]),
    "sealed": dict(seed=83, en=["scanner", "kiln", "elevator", "sterilizer", "plotter", "greenhouse", "ferry", "loom"],
                   fr=["le scanner", "l’ascenseur", "la serre", "le voilier", "la tondeuse", "le moulin", "l’imprimante", "le quai"]),
    "third": dict(seed=131, en=["bakery", "chapel", "library", "studio", "garage", "canteen", "museum", "stadium"],
                  fr=["la boulangerie", "le musée", "l’atelier", "la piscine", "le gymnase", "l’entrepôt", "la cantine", "le théâtre"]),
    "last": dict(seed=211, en=["guitar", "kayak", "tent", "camera", "piano", "telescope", "bicycle", "sofa"],
                 fr=["la guitare", "le kayak", "la tente", "l’appareil photo", "le piano", "le télescope", "le vélo", "le canapé"]),
}


def day(d, fr): return f"{d.day:02}/{d.month:02}/{d.year}" if fr else f"{MONTHS[d.month - 1]} {d.day}, {d.year}"
def de(x): return "du " + x[3:] if x.startswith("le ") else "de " + x


def sealed(fr, x, a, b, g, p, q, u, v, s, o, d, h, k):
    """The third wording, with two families that the other sets do not have."""
    D = lambda t: day(t, fr)
    c = a + datetime.timedelta(4)
    if fr:
        y, au = de(x), "au " + x[3:] if x.startswith("le ") else "à " + x
        yield "delay", [(a, f"Le contrôle {y} a eu lieu le {D(a)}."), (b, f"La remise en service {y} a eu lieu le {D(b)}.")], f"Combien de jours séparent le contrôle {y} de sa remise en service ?", f"{g} jours", 2
        yield "correct", [(b, f"Nous avons étalonné {x} le {D(a)}."), (b, f"En fait, l’étalonnage {y} date du {D(c)}, j’avais mal lu le registre.")], f"Quel jour avons-nous étalonné {x} ?", c.isoformat(), 2
        yield "opposite", [(a, f"Nous avons commencé la rénovation {y} le {D(a)}.")], f"Quand avons-nous terminé la rénovation {y} ?", None, 0
        yield "change", [(a, f"L’audit de printemps a compté {u} anomalies sur {x}."), (b, f"L’audit d’été a compté {v} anomalies sur {x}.")], f"Combien d’anomalies de plus l’audit d’été a-t-il comptées sur {x} par rapport au printemps ?", str(v - u), 2
        yield "risk", [(a, f"Pour la panne {y}, on a coté la gravité à {s}."), (b, f"L’équipe a coté l’occurrence à {o} et la détection à {d} pour {x}.")], f"Quel IPR obtient-on pour {x} ?", str(s * o * d), 2
        yield "sum", [(a, f"Le premier nettoyage {y} a duré {h} heures."), (b, f"Le deuxième nettoyage {y} a duré {k} heures.")], f"Quelle est la durée totale des deux nettoyages {y} ?", f"{h + k} heures", 2
        yield "who", [(a, f"{p} s’occupe des pièces détachées {y}."), (b, f"{q} s’occupe de la formation {au}.")], f"Qui gère les pièces détachées {y} ?", p, 1
        yield "latest", [(a, f"On règle {x} sur {u} minutes."), (b, f"Depuis hier, on règle {x} sur {v} minutes.")], f"Sur combien de minutes règle-t-on {x} maintenant ?", f"{v} minutes", 1
        yield "order", [(a, f"J’ai repeint {x} le {D(a)}."), (b, f"J’ai recâblé {x} le {D(b)}.")], f"Qu’ai-je fait en premier, repeindre {x} ou recâbler {x} ?", [f"repeindre {x}", "repeindre", f"repeint {x}", "repeint"], 2
        yield "conditional", [(a, f"Si {x} tombe en panne, {p} sera prévenu le {D(b)}.")], f"Quand {x} est-il tombé en panne ?", None, 0
        return
    yield "delay", [(a, f"The {x} passed its inspection on {D(a)}."), (b, f"The {x} went back into service on {D(b)}.")], f"How many days went by between the inspection of the {x} and its return to service?", f"{g} days", 2
    yield "correct", [(b, f"We calibrated the {x} on {D(a)}."), (b, f"Actually, the calibration of the {x} was on {D(c)}, I had misread the log.")], f"Which day did we calibrate the {x}?", c.isoformat(), 2
    yield "opposite", [(a, f"We started the {x} overhaul on {D(a)}.")], f"When did we finish the {x} overhaul?", None, 0
    yield "change", [(a, f"The spring audit counted {u} faults on the {x}."), (b, f"The summer audit counted {v} faults on the {x}.")], f"How many more faults did the summer audit count on the {x} than the spring audit?", str(v - u), 2
    yield "risk", [(a, f"For the {x} breakdown, we rated severity at {s}."), (b, f"The team rated occurrence at {o} and detection at {d} for the {x}.")], f"What RPN do we get for the {x}?", str(s * o * d), 2
    yield "sum", [(a, f"The first cleaning of the {x} lasted {h} hours."), (b, f"The second cleaning of the {x} lasted {k} hours.")], f"What is the total duration of the two cleanings of the {x}?", f"{h + k} hours", 2
    yield "who", [(a, f"{p} is in charge of the spare parts for the {x}."), (b, f"{q} is in charge of the training on the {x}.")], f"Who handles the spare parts for the {x}?", p, 1
    yield "latest", [(a, f"We set the {x} to {u} minutes."), (b, f"Since yesterday we set the {x} to {v} minutes.")], f"To how many minutes do we set the {x} these days?", f"{v} minutes", 1
    yield "order", [(a, f"I repainted the {x} on {D(a)}."), (b, f"I rewired the {x} on {D(b)}.")], f"What did I do first, repaint the {x} or rewire the {x}?", [f"repaint the {x}", "repaint", f"repainted the {x}", "repainted"], 2
    yield "conditional", [(a, f"If the {x} breaks down, {p} will be warned on {D(b)}.")], f"When did the {x} break down?", None, 0


def third(fr, x, a, b, g, p, q, u, v, s, o, d, h, k):
    """The fourth wording, about places instead of machines."""
    D = lambda t: day(t, fr)
    c = a + datetime.timedelta(5)
    if fr:
        y = de(x)
        X = x[0].upper() + x[1:]
        yield "delay", [(a, f"Nous avons déposé la demande de permis pour {x} le {D(a)}."), (b, f"La mairie a accepté la demande de permis pour {x} le {D(b)}.")], f"Combien de jours la mairie a-t-elle mis pour accepter la demande de permis pour {x} après son dépôt ?", f"{g} jours", 2
        yield "correct", [(b, f"Nous avons assuré {x} le {D(a)}."), (b, f"Pardon, je t’ai donné une mauvaise date : nous avons assuré {x} le {D(c)}.")], f"Quand avons-nous assuré {x} ?", c.isoformat(), 2
        yield "opposite", [(a, f"J’ai emprunté les clés {y} le {D(a)}.")], f"Quand ai-je rendu les clés {y} ?", None, 0
        yield "change", [(a, f"En janvier, {x} recevait {u} visiteurs par jour."), (b, f"En juin, {x} recevait {v} visiteurs par jour.")], f"De combien le nombre de visiteurs quotidiens {y} a-t-il grimpé entre janvier et juin ?", str(v - u), 2
        yield "risk", [(a, f"Fuite d’eau {y} : la gravité est de {s}, la détection de {d}."), (b, f"Nous avons convenu que l’occurrence de la fuite d’eau {y} est de {o}.")], f"Quelle est la criticité de la fuite d’eau {y} ?", str(s * o * d), 2
        yield "sum", [(a, f"Samedi, j’ai peint {x} pendant {h} heures."), (a + datetime.timedelta(1), f"Dimanche, j’ai peint {x} pendant {k} heures.")], f"Combien d’heures ai-je peint {x} ce week-end-là ?", f"{h + k} heures", 2
        yield "who", [(a, f"{p} a dessiné le toit {y}."), (b, f"{q} a nettoyé le toit {y}.")], f"À qui doit-on le dessin du toit {y} ?", p, 1
        yield "latest", [(a, f"L’entrée {y} coûte {u} euros."), (b, f"L’entrée {y} est passée à {v} euros.")], f"Combien coûte l’entrée {y} en ce moment ?", [f"{v} euros", f"{v} €"], 1
        yield "order", [(a, f"{X} a reçu de nouvelles fenêtres le {D(a)}."), (b, f"{X} a reçu de nouvelles portes le {D(b)}.")], f"Qu’a reçu {x} en premier, de nouvelles fenêtres ou de nouvelles portes ?", ["de nouvelles fenêtres", "nouvelles fenêtres", "fenêtres"], 2
        yield "conditional", [(a, f"Si nous vendons {x}, {p} t’appellera le {D(b)}.")], f"Quand avons-nous vendu {x} ?", None, 0
        return
    yield "delay", [(a, f"We handed in the permit request for the {x} on {D(a)}."), (b, f"The town hall approved the permit request for the {x} on {D(b)}.")], f"How many days did it take the town hall to approve the permit request for the {x} after we handed it in?", f"{g} days", 2
    yield "correct", [(b, f"We insured the {x} on {D(a)}."), (b, f"Sorry, I gave you a wrong date: we insured the {x} on {D(c)}.")], f"When did we insure the {x}?", c.isoformat(), 2
    yield "opposite", [(a, f"I borrowed the keys to the {x} on {D(a)}.")], f"When did I give back the keys to the {x}?", None, 0
    yield "change", [(a, f"In January the {x} had {u} visitors a day."), (b, f"In June the {x} had {v} visitors a day.")], f"By how much did the daily visitors of the {x} grow between January and June?", str(v - u), 2
    yield "risk", [(a, f"Water leak at the {x}: severity is {s}, detection is {d}."), (b, f"We agreed that the occurrence of the water leak at the {x} is {o}.")], f"What is the criticality of the water leak at the {x}?", str(s * o * d), 2
    yield "sum", [(a, f"I painted the {x} for {h} hours on Saturday."), (a + datetime.timedelta(1), f"I painted the {x} for {k} hours on Sunday.")], f"How many hours did I paint the {x} over that weekend?", f"{h + k} hours", 2
    yield "who", [(a, f"{p} designed the roof of the {x}."), (b, f"{q} cleaned the roof of the {x}.")], f"Who came up with the design for the roof of the {x}?", p, 1
    yield "latest", [(a, f"The entrance fee for the {x} is {u} euros."), (b, f"The entrance fee for the {x} went up to {v} euros.")], f"How much is the entrance fee for the {x} at the moment?", [f"{v} euros", f"{v} €"], 1
    yield "order", [(a, f"The {x} got new windows on {D(a)}."), (b, f"The {x} got new doors on {D(b)}.")], f"Which did the {x} get first, new windows or new doors?", ["new windows", "windows"], 2
    yield "conditional", [(a, f"If we sell the {x}, {p} will call you on {D(b)}.")], f"When did we sell the {x}?", None, 0


def last(fr, x, a, b, g, p, q, u, v, s, o, d, h, k):
    """The fifth wording, about personal belongings."""
    D = lambda t: day(t, fr)
    c = a + datetime.timedelta(6)
    if fr:
        y = de(x)
        old, new = ["le grenier", "la cave", "l’entrée"][u % 3], ["le garage", "la cuisine", "le bureau"][v % 3]
        yield "delay", [(a, f"On a expédié {x} le {D(a)}."), (b, f"On a livré {x} le {D(b)}.")], f"Combien de jours a duré le trajet {y} entre l’expédition et la livraison ?", f"{g} jours", 2
        yield "correct", [(b, f"J’ai récupéré {x} le {D(a)}."), (b, f"Oublie ce que j’ai dit, j’ai récupéré {x} le {D(c)}.")], f"Quel jour ai-je récupéré {x} ?", c.isoformat(), 2
        yield "opposite", [(a, f"J’ai prêté {x} à {p} le {D(a)}.")], f"Quand {p} m’a-t-il rendu {x} ?", None, 0
        yield "change", [(a, f"Ma première note pour {x} était de {v} points."), (b, f"Ma nouvelle note pour {x} est de {u} points.")], f"Combien de points la note {y} a-t-elle perdus ?", str(v - u), 2
        yield "risk", [(a, f"Pour une sangle cassée sur {x}, la gravité vaut {s} et l’occurrence vaut {o}."), (b, f"La détection vaut {d} pour une sangle cassée sur {x}.")], f"Que donne le produit gravité, occurrence et détection pour {x} ?", str(s * o * d), 2
        yield "sum", [(a, f"Lundi, j’ai dépensé {h * 10} euros pour {x}."), (b, f"Vendredi, j’ai dépensé {k * 10} euros pour {x}.")], f"Qu’ai-je dépensé en tout pour {x} ?", [f"{(h + k) * 10} €", f"{(h + k) * 10} euros"], 2
        yield "who", [(a, f"{p} m’a vendu {x}."), (b, f"{q} m’a aidé à porter {x}.")], f"À qui ai-je acheté {x} ?", p, 1
        yield "latest", [(a, f"On garde {x} dans {old}."), (b, f"On a déplacé {x} dans {new}.")], f"Où garde-t-on {x} maintenant ?", [new, f"dans {new}"], 1
        yield "order", [(a, f"J’ai nettoyé {x} le {D(a)}."), (b, f"J’ai photographié {x} le {D(b)}.")], f"Ai-je nettoyé {x} avant ou après l’avoir photographié ?", "avant", 2
        yield "conditional", [(a, f"Je vendrai {x} si {p} déménage le {D(b)}.")], f"Quand ai-je vendu {x} ?", None, 0
        return
    old, new = ["attic", "cellar", "hallway"][u % 3], ["garage", "kitchen", "shed"][v % 3]
    yield "delay", [(a, f"The {x} left the workshop on {D(a)}."), (b, f"The {x} reached my house on {D(b)}.")], f"How many days was the {x} on its way from the workshop to my house?", f"{g} days", 2
    yield "correct", [(b, f"I picked up the {x} on {D(a)}."), (b, f"Scratch what I said, I picked up the {x} on {D(c)}.")], f"What day did I pick up the {x}?", c.isoformat(), 2
    yield "opposite", [(a, f"I lent the {x} to {p} on {D(a)}.")], f"When did {p} return the {x}?", None, 0
    yield "change", [(a, f"My first rating for the {x} was {v} points."), (b, f"My new rating for the {x} is {u} points.")], f"How many points did the rating of the {x} lose?", str(v - u), 2
    yield "risk", [(a, f"For a broken strap on the {x}, severity scores {s} and occurrence scores {o}."), (b, f"Detection scores {d} for a broken strap on the {x}.")], f"What do severity, occurrence and detection multiply to for the {x}?", str(s * o * d), 2
    yield "sum", [(a, f"On Monday I spent {h * 10} euros on the {x}."), (b, f"On Friday I spent {k * 10} euros on the {x}.")], f"What did I spend on the {x} overall?", [f"{(h + k) * 10} €", f"{(h + k) * 10} euros"], 2
    yield "who", [(a, f"{p} sold me the {x}."), (b, f"{q} helped me carry the {x}.")], f"From whom did I buy the {x}?", p, 1
    yield "latest", [(a, f"We keep the {x} in the {old}."), (b, f"We moved the {x} to the {new}.")], f"Where do we keep the {x} now?", [new, f"in the {new}", f"to the {new}"], 1
    yield "order", [(a, f"I cleaned the {x} on {D(a)}."), (b, f"I photographed the {x} on {D(b)}.")], f"Did I clean the {x} before or after I photographed it?", "before", 2
    yield "conditional", [(a, f"I will sell the {x} if {p} moves out on {D(b)}.")], f"When did I sell the {x}?", None, 0


def stories(split, fr, x, r):
    """Yield (family, facts [(day offset, sentence)], question, answer, needed)."""
    a = datetime.date(2026, 3, 1) + datetime.timedelta(days=r.randrange(60)); g = r.randrange(4, 25); b = a + datetime.timedelta(days=g)
    p, q = r.sample(["Nadia", "Karim", "Elsa", "Tomas", "Ines", "Hugo", "Marta", "Yanis"], 2)
    u, v = sorted(r.sample(range(12, 60), 2)); s, o, d = r.randrange(3, 10), r.randrange(2, 9), r.randrange(2, 9)
    h, k = r.randrange(2, 6), r.randrange(2, 6)
    late = {"sealed": sealed, "third": third, "last": last}.get(split)
    if late:
        yield from late(fr, x, a, b, g, p, q, u, v, s, o, d, h, k)
        return
    D = lambda t: day(t, fr)
    dev = split == "dev"
    if fr:
        y = de(x)
        if dev:
            yield "delay", [(b, f"J’ai commandé la pièce {y} le {D(a)}."), (b, f"J’ai monté la pièce {y} le {D(b)}.")], f"Combien de jours se sont écoulés entre la commande et le montage de la pièce {y} ?", f"{g} jours", 2
            yield "correct", [(b, f"J’ai révisé {x} le {D(a)}."), (b, f"Correction : j’ai révisé {x} le {D(a + datetime.timedelta(2))} et non le {D(a)}.")], f"Quand ai-je révisé {x} ?", (a + datetime.timedelta(2)).isoformat(), 2
            yield "opposite", [(a, f"J’ai envoyé le devis {y} le {D(a)}.")], f"Quand ai-je reçu le devis {y} ?", None, 0
            yield "change", [(a, f"Au premier contrôle, {x} montrait {u} rayures."), (b, f"Au contrôle suivant, {x} montrait {v} rayures.")], f"De combien le nombre de rayures {y} a-t-il augmenté ?", str(v - u), 2
            yield "risk", [(a, f"AMDEC {y} : gravité {s}, fréquence {o}."), (b, f"Pour {x}, la détection vaut {d}.")], f"Quelle est la criticité {y} ?", str(s * o * d), 2
            yield "sum", [(a, f"J’ai passé {h} heures sur {x} aujourd’hui."), (b, f"J’ai encore passé {k} heures sur {x}.")], f"Combien d’heures ai-je passées sur {x} au total ?", f"{h + k} heures", 2
            yield "who", [(a, f"{p} a remplacé le filtre {y}."), (b, f"{q} a nettoyé le filtre {y}.")], f"Qui a remplacé le filtre {y} ?", p, 1
            yield "latest", [(a, f"La pression {y} est de {u} bars."), (b, f"La pression {y} est maintenant de {v} bars.")], f"Quelle est la pression actuelle {y} ?", f"{v} bars", 1
        else:
            yield "delay", [(b, f"Le {D(a)}, j’ai démonté la courroie {y}."), (b, f"Le {D(b)}, j’ai remonté la courroie {y}.")], f"Combien de jours après avoir démonté la courroie {y} l’ai-je remontée ?", f"{g} jours", 2
            yield "correct", [(b, f"J’ai graissé {x} le {D(a)}."), (b, f"Je me suis trompé au sujet {y}. La bonne date du graissage est le {D(a + datetime.timedelta(3))}.")], f"À quelle date ai-je graissé {x} ?", (a + datetime.timedelta(3)).isoformat(), 2
            yield "opposite", [(a, f"J’ai fermé le dossier {y} le {D(a)}.")], f"À quelle date ai-je ouvert le dossier {y} ?", None, 0
            yield "change", [(a, f"L’inspection de départ {y} relève {v} fissures."), (b, f"L’inspection de fin de mois {y} relève {u} fissures.")], f"De combien le nombre de fissures {y} a-t-il baissé ?", str(v - u), 2
            yield "risk", [(a, f"La gravité retenue pour {x} est de {s} et la détection de {d}."), (b, f"Nous avons fixé la fréquence à {o} pour {x}.")], f"Calcule la criticité AMDEC {y}.", str(s * o * d), 2
            yield "sum", [(a, f"La réparation {y} m’a pris {h} heures lundi."), (b, f"La réparation {y} m’a pris {k} heures de plus.")], f"Au total, combien d’heures m’a pris la réparation {y} ?", f"{h + k} heures", 2
            yield "who", [(a, f"Le joint {y} a été changé par {p}."), (b, f"{q} a photographié le joint {y}.")], f"Qui a changé le joint {y} ?", p, 1
            yield "latest", [(a, f"La consigne {y} était de {u} degrés."), (b, f"La consigne {y} est passée à {v} degrés.")], f"Quelle est la consigne {y} aujourd’hui ?", f"{v} degrés", 1
    elif dev:
        yield "delay", [(b, f"I ordered the {x} part on {D(a)}."), (b, f"I installed the {x} part on {D(b)}.")], f"How many days passed between ordering and installing the {x} part?", f"{g} days", 2
        yield "correct", [(b, f"I serviced the {x} on {D(a)}."), (b, f"Correction: I serviced the {x} on {D(a + datetime.timedelta(2))}, not on {D(a)}.")], f"When did I service the {x}?", (a + datetime.timedelta(2)).isoformat(), 2
        yield "opposite", [(a, f"I sent the {x} quote on {D(a)}.")], f"When did I receive the {x} quote?", None, 0
        yield "change", [(a, f"At the first check the {x} showed {u} scratches."), (b, f"At the next check the {x} showed {v} scratches.")], f"By how many scratches did the {x} increase?", str(v - u), 2
        yield "risk", [(a, f"FMEA of the {x}: severity {s}, occurrence {o}."), (b, f"For the {x}, detection is {d}.")], f"What is the risk priority number of the {x}?", str(s * o * d), 2
        yield "sum", [(a, f"I spent {h} hours on the {x} today."), (b, f"I spent another {k} hours on the {x}.")], f"How many hours did I spend on the {x} in total?", f"{h + k} hours", 2
        yield "who", [(a, f"{p} replaced the {x} filter."), (b, f"{q} cleaned the {x} filter.")], f"Who replaced the {x} filter?", p, 1
        yield "latest", [(a, f"The {x} pressure is {u} bars."), (b, f"The {x} pressure is now {v} bars.")], f"What is the current {x} pressure?", f"{v} bars", 1
    else:
        yield "delay", [(b, f"On {D(a)} I took the belt off the {x}."), (b, f"On {D(b)} I put the belt back on the {x}.")], f"How many days after I took the belt off the {x} did I put it back?", f"{g} days", 2
        yield "correct", [(b, f"I greased the {x} on {D(a)}."), (b, f"I was wrong about the {x}. The right date for the greasing is {D(a + datetime.timedelta(3))}.")], f"On what date did I grease the {x}?", (a + datetime.timedelta(3)).isoformat(), 2
        yield "opposite", [(a, f"I closed the {x} file on {D(a)}.")], f"On what date did I open the {x} file?", None, 0
        yield "change", [(a, f"The opening inspection of the {x} found {v} cracks."), (b, f"The month-end inspection of the {x} found {u} cracks.")], f"By how many cracks did the count for the {x} drop?", str(v - u), 2
        yield "risk", [(a, f"The severity chosen for the {x} is {s} and its detection is {d}."), (b, f"We set the occurrence of the {x} to {o}.")], f"Work out the FMEA criticality of the {x}.", str(s * o * d), 2
        yield "sum", [(a, f"The {x} repair took me {h} hours on Monday."), (b, f"The {x} repair took me {k} more hours.")], f"Altogether, how many hours did the {x} repair take me?", f"{h + k} hours", 2
        yield "who", [(a, f"The {x} seal was changed by {p}."), (b, f"{q} photographed the {x} seal.")], f"Who changed the {x} seal?", p, 1
        yield "latest", [(a, f"The {x} set point was {u} degrees."), (b, f"The {x} set point moved to {v} degrees.")], f"What is the {x} set point today?", f"{v} degrees", 1


def claims(split, fr):
    """(family, premise, hypothesis, label): 0 follows, 1 open, 2 contradicts."""
    dev = split == "dev"
    if split == "sealed":
        if fr:
            T = [("l’infirmière", "le chirurgien", "a appelé", "a été appelé par"), ("le tracteur", "la remorque", "a dépassé", "a été dépassée par"), ("la notaire", "le vendeur", "a convoqué", "a été convoqué par"),
                 ("le gardien", "le visiteur", "a accompagné", "a été accompagné par"), ("la banque", "le syndic", "a remboursé", "a été remboursé par"), ("le chat", "le voisin", "a réveillé", "a été réveillé par")]
            event = [("le toit prend l’eau", "le toit ne prend pas l’eau"), ("la pompe grince", "la pompe ne grince pas"), ("le mur penche", "le mur ne penche pas"), ("le signal faiblit", "le signal ne faiblit pas")]
        else:
            T = [("the nurse", "the surgeon", "called", "was called by"), ("the tractor", "the trailer", "overtook", "was overtaken by"), ("the notary", "the buyer", "summoned", "was summoned by"),
                 ("the guard", "the visitor", "escorted", "was escorted by"), ("the bank", "the landlord", "refunded", "was refunded by"), ("the cat", "the neighbor", "woke", "was woken by")]
            event = [("the roof sags", "the roof does not sag"), ("the pump squeaks", "the pump does not squeak"), ("the wall leans", "the wall does not lean"), ("the signal fades", "the signal does not fade")]
    elif split == "third":
        if fr:
            T = [("l’avocate", "le témoin", "a contacté", "a été contacté par"), ("le chien", "la chèvre", "a poursuivi", "a été poursuivie par"), ("la maîtresse", "le parent", "a remercié", "a été remercié par"),
                 ("le boulanger", "le voisin", "a dénoncé", "a été dénoncé par"), ("la capitaine", "le marin", "a sauvé", "a été sauvé par"), ("le bus", "le camion", "a rayé", "a été rayé par")]
            event = [("le bébé pleure", "le bébé ne pleure pas"), ("la boutique ouvre", "la boutique n’ouvre pas"), ("la glace fond", "la glace ne fond pas"), ("l’alarme sonne", "l’alarme ne sonne pas")]
        else:
            T = [("the lawyer", "the witness", "contacted", "was contacted by"), ("the dog", "the goat", "chased", "was chased by"), ("the teacher", "the parent", "thanked", "was thanked by"),
                 ("the baker", "the grocer", "sued", "was sued by"), ("the captain", "the sailor", "saved", "was saved by"), ("the bus", "the van", "scratched", "was scratched by")]
            event = [("the baby cries", "the baby does not cry"), ("the shop opens", "the shop does not open"), ("the ice melts", "the ice does not melt"), ("the alarm rings", "the alarm does not ring")]
    elif fr:
        T = ([("le mécanicien", "le contrôleur", "a prévenu", "a été prévenu par"), ("le robot", "le chariot", "a heurté", "a été heurté par"), ("la cheffe", "la stagiaire", "a formé", "a été formée par")] if dev else
             [("le soudeur", "le client", "a rappelé", "a été rappelé par"), ("le camion", "le portail", "a bloqué", "a été bloqué par"), ("la pilote", "la responsable", "a remplacé", "a été remplacée par"),
              ("le fournisseur", "le transporteur", "a payé", "a été payé par"), ("la directrice", "la technicienne", "a félicité", "a été félicitée par"), ("le drone", "le convoyeur", "a filmé", "a été filmé par")])
        event = [("la vanne fuit", "la vanne ne fuit pas"), ("le palier chauffe", "le palier ne chauffe pas")] if dev else [("le joint cède", "le joint ne cède pas"), ("la courroie glisse", "la courroie ne glisse pas"), ("le câble vibre", "le câble ne vibre pas"), ("la soudure tient", "la soudure ne tient pas")]
    else:
        T = ([("the mechanic", "the controller", "warned", "was warned by"), ("the robot", "the cart", "hit", "was hit by"), ("the foreman", "the trainee", "trained", "was trained by")] if dev else
             [("the welder", "the client", "reminded", "was reminded by"), ("the truck", "the gate", "blocked", "was blocked by"), ("the pilot", "the supervisor", "replaced", "was replaced by"),
              ("the supplier", "the carrier", "paid", "was paid by"), ("the director", "the technician", "praised", "was praised by"), ("the drone", "the conveyor", "filmed", "was filmed by")])
        event = [("the valve leaks", "the valve does not leak"), ("the bearing overheats", "the bearing does not overheat")] if dev else [("the seal fails", "the seal does not fail"), ("the belt slips", "the belt does not slip"), ("the cable vibrates", "the cable does not vibrate"), ("the weld holds", "the weld does not hold")]
    up = lambda s: s[0].upper() + s[1:] + "."
    for a, b, act, was in T:
        yield "passive", up(f"{a} {act} {b}"), up(f"{b} {was} {a}"), 0
        yield "swap", up(f"{a} {act} {b}"), up(f"{b} {act} {a}"), 1
        yield "passive-swap", up(f"{b} {was} {a}"), up(f"{b} {act} {a}"), 1
        rel = ("qui" if fr else "who") if a.split()[-1] not in ("robot", "camion", "drone", "truck", "tractor", "bank", "cat", "dog", "bus") or fr else "that"
        yield "relative", up(f"{a} {rel} {act} {b} " + ("est parti" if fr and a.startswith("le") else "est partie" if fr else "left")), up(f"{a} {act} {b}"), 0
        yield "relative-near", up(f"{a} {rel} {act} {b} " + ("est parti" if fr and a.startswith("le") else "est partie" if fr else "left")), up(f"{b} " + ("est parti" if fr and b.startswith("le") else "est partie" if fr else "left")), 1
    for yes, no in event:
        rest = ("la production continue", "la production s’arrête") if fr else ("production goes on", "production stops")
        yield "condition", up(f"{'si' if fr else 'if'} {yes}, {rest[1]}"), up(yes), 1
        yield "condition-main", up(f"{'si' if fr else 'if'} {yes}, {rest[1]}"), up(rest[1]), 1
        yield "because", up(f"{rest[0]} {'parce que' if fr else 'because'} {no}"), up(no), 0
        yield "negation", up(no), up(yes), 2
        yield "belief", up(f"{'le client croit que' if fr else 'the client believes that'} {yes}"), up(yes), 1
        yield "knowledge", up(f"{'le client sait que' if fr else 'the client knows that'} {yes}"), up(yes), 0
        yield "or", up(f"{yes} {'ou' if fr else 'or'} {rest[1]}"), up(yes), 1
        yield "and", up(f"{yes} {'et' if fr else 'and'} {rest[1]}"), up(yes), 0


for split, c in SETS.items():
    r = random.Random(c["seed"])
    with (out / f"{split}.in").open("w") as f, (out / f"{split}.oracle").open("w") as e, (out / f"{split}.gold").open("w") as z:
        for lang in ("en", "fr"):
            for i, x in enumerate(c[lang]):
                others = [w for w in c[lang] if w != x]
                for family, facts, question, answer, needed in stories(split, lang == "fr", x, r):
                    rows = [(10 + j, d + datetime.timedelta(days=1 + j), s) for j, (d, s) in enumerate(facts)]
                    # Same sentences about other equipment, with other values.
                    noise = []
                    for j, w in enumerate(others[:3]):
                        for m, (d, s) in enumerate(next(v for v in stories(split, lang == "fr", w, r) if v[0] == family)[1]):
                            noise.append((40 + 10 * j + m, d + datetime.timedelta(days=1 + m), s))
                    every = sorted(noise + rows, key=lambda v: (v[1], v[0]))
                    for v in every: print("M", v[0], f"{v[1].isoformat()} {v[2]}", sep="\t", file=f)
                    for v in rows if answer is not None else []: print("M", v[0], f"{v[1].isoformat()} {v[2]}", sep="\t", file=e)
                    for w in (f, e): print("Q", "-", question, sep="\t", file=w)
                    need = [] if answer is None else [v[0] for v in rows][-needed:] if family == "latest" else [v[0] for v in rows][:needed]
                    print(json.dumps([f"{lang}-{family}", answer, need], ensure_ascii=False), file=z)
    if split == "last":  # dialogues only
        continue
    with (out / f"{split}-claims.in").open("w") as f, (out / f"{split}-claims.gold").open("w") as z:
        for lang in ("en", "fr"):
            for family, p, h, y in claims(split, lang == "fr"):
                print("M\t0\t" + p, "N\t0\t" + h, sep="\n", file=f)
                print(json.dumps([f"{lang}-{family}", y]), file=z)

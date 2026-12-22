"""Bilingual controlled textual entailment with independent evidence labels.

A scene describes agents, a directed action, an object and an optional time.
Three reports on the same claim affirm it, deny it or leave it open. Negative
evidence is an explicit denial of the same event, never absence from a report.
Premises, hypotheses and spans are produced from the event, not by reading
a classifier's answers or features. These are authored scenarios and surface
realizations, not independent samples of real text. French and English share
the same scenes. Use the same row order for both languages. As in a short
report, different descriptions denote distinct participants and objects.
Weekdays refer to the same week, and negative clauses deny the whole event
at the specified time. Unmentioned events are open, not presumed false.
"""
from hashlib import sha256
from typing import NamedTuple


# English, French with article, feminine French noun marked * for agreement.
# Verb entries give English base, third person, past participle, French
# present and masculine past participle. All use avoir in active perfect.
def nouns(s):
    result = []
    for line in s.strip().splitlines():
        en, fr = line.split("/")
        result.append(("the " + en, fr.rstrip("*"), fr.endswith("*")))
    return tuple(result)


def verbs(s):
    return tuple(tuple(line.split()) for line in s.strip().splitlines())


ART = nouns("""
curator/le conservateur
sculptor/la sculptrice*
collector/le collectionneur
painter/la peintre*
visitor/le visiteur
photographer/la photographe*
critic/le critique
guide/la guide*
gallery owner/le galeriste
artist/l’artiste*
illustrator/l’illustrateur
restorer/la restauratrice*
""")
WORKS = nouns("""
painting/le tableau
bust/le buste
statue/la statue*
mask/le masque
vase/le vase
miniature/la miniature*
portrait/le portrait
mosaic/la mosaïque*
collage/le collage
fresco/la fresque*
sketch/le croquis
engraving/la gravure*
""")
ANIMALS = nouns("""
fox/le renard
hare/le lièvre
wolf/le loup
doe/la biche*
otter/la loutre*
raven/le corbeau
heron/le héron
magpie/la pie*
weasel/la belette*
badger/le blaireau
squirrel/l’écureuil
wild boar/le sanglier
eagle/l’aigle
goose/l’oie*
""")
READERS = nouns("""
archivist/l’archiviste*
historian/l’historien
librarian/la bibliothécaire*
student/l’étudiant
editor/l’éditrice*
biographer/le biographe
author/l’autrice*
genealogist/le généalogiste
researcher/la chercheuse*
clerk/le greffier
journalist/la journaliste*
translator/le traducteur
""")
DOCUMENTS = nouns("""
ledger/le registre
letter/la lettre*
map/la carte*
album/l’album
notebook/le carnet
diary/le journal intime
report/le rapport
manuscript/le manuscrit
petition/la pétition*
invoice/la facture*
charter/la charte*
inventory/l’inventaire
""")
TEAM = nouns("""
captain/le capitaine
goalkeeper/la gardienne*
referee/l’arbitre
coach/l’entraîneuse*
defender/le défenseur
striker/l’attaquante*
substitute/le remplaçant
physiotherapist/la kinésithérapeute*
manager/le dirigeant
journalist/la journaliste*
photographer/le photographe
supporter/la supportrice*
midfielder/le milieu de terrain
doctor/la médecin*
""")
TRAVELLERS = nouns("""
tourist/le touriste
traveller/la voyageuse*
pilot/le pilote
passenger/la passagère*
driver/le chauffeur
messenger/la messagère*
porter/le porteur
hostess/l’hôtesse*
courier/le coursier
receptionist/la réceptionniste*
guide/le guide
hiker/la randonneuse*
""")
BAGS = nouns("""
suitcase/la valise*
trunk/la malle*
backpack/le sac à dos
parcel/le colis
cooler/la glacière*
basket/le panier
satchel/le cartable
pouch/la pochette*
briefcase/la mallette*
crate/la caisse*
duffel bag/le sac de sport
hatbox/la boîte à chapeaux*
""")

FAMILIES = {
    "arts": (ART, WORKS, verbs("""
photograph photographs photographed photographie photographié
examine examines examined examine examiné
describe describes described décrit décrit
sketch sketches sketched dessine dessiné
admire admires admired admire admiré
film films filmed filme filmé
observe observes observed observe observé
""")),
    "wildlife": (ANIMALS, ANIMALS, verbs("""
follow follows followed suit suivi
watch watches watched observe observé
frighten frightens frightened effraie effrayé
disturb disturbs disturbed dérange dérangé
chase chases chased poursuit poursuivi
notice notices noticed remarque remarqué
surprise surprises surprised surprend surpris
""")),
    "archives": (READERS, DOCUMENTS, verbs("""
scan scans scanned numérise numérisé
examine examines examined examine examiné
copy copies copied copie copié
consult consults consulted consulte consulté
photograph photographs photographed photographie photographié
annotate annotates annotated annote annoté
study studies studied étudie étudié
""")),
    "sport": (TEAM, TEAM, verbs("""
thank thanks thanked remercie remercié
congratulate congratulates congratulated félicite félicité
question questions questioned interroge interrogé
greet greets greeted salue salué
call calls called appelle appelé
applaud applauds applauded applaudit applaudi
encourage encourages encouraged encourage encouragé
""")),
    "travel": (TRAVELLERS, BAGS, verbs("""
inspect inspects inspected inspecte inspecté
open opens opened ouvre ouvert
carry carries carried porte porté
move moves moved déplace déplacé
weigh weighs weighed pèse pesé
label labels labelled étiquette étiqueté
collect collects collected récupère récupéré
""")),
}

TIMES = (
    ("on Monday", "lundi"), ("on Tuesday", "mardi"),
    ("on Wednesday", "mercredi"), ("on Thursday", "jeudi"),
    ("on Friday", "vendredi"), ("on Saturday", "samedi"),
    ("on Sunday", "dimanche"),
)


class Event(NamedTuple):
    actor: tuple
    action: tuple
    patient: tuple
    day: int


def cap(s):
    return s[:1].upper() + s[1:]


def negate_fr(verb):
    return ("n’" if verb[0] in "aeioué" else "ne ") + verb + " pas"


def clause(e, french, negative, passive, perfect, front):
    """Realize the same roles and polarity in two voices and tenses."""
    subject, obj = (e.patient, e.actor) if passive else (e.actor, e.patient)
    base, third, pp, present, ppf = e.action
    if french:
        if passive:
            aux = "a" if perfect else "est"
            verb = (negate_fr(aux) if negative else aux) + (" été " if perfect else " ")
            verb += ppf + ("e" if subject[2] else "") + " par"
        elif perfect:
            verb = ("n’a pas " if negative else "a ") + ppf
        else:
            verb = negate_fr(present) if negative else present
    elif passive:
        verb = ("was" if perfect else "is") + (" not " if negative else " ") + pp + " by"
    elif negative:
        verb = ("did not " if perfect else "does not ") + base
    else:
        # All English verbs in this inventory are regular (past = participle).
        verb = pp if perfect else third
    text = " ".join((subject[french], verb, obj[french]))
    if e.day < 0:
        return text
    day = TIMES[e.day][french]
    return day + ", " + text if front else text + " " + day


def draw(pool, count, bits):
    remaining = list(pool)
    return [remaining.pop(next(bits) % len(remaining)) for _ in range(count)]


def scene(family, seed):
    """Independent agents prevent distractors from deciding the target."""
    people, patients, actions = FAMILIES[family]
    bits = iter(sha256(f"grounded-scenes-v1/{family}/{seed}".encode()).digest())
    if people is patients:
        a, b, c, x, y, z = draw(people, 6, bits)
    else:
        a, b, c = draw(people, 3, bits)
        x, y, z = draw(patients, 3, bits)
    action, other = draw(actions, 2, bits)
    day, later = draw(range(len(TIMES)), 2, bits)
    if next(bits) % 4 == 0:
        day = -1
    claim = Event(a, action, x, day)
    side = Event(c, action, z, day)
    background = Event(b, other, y, later)
    # Substitute an argument, reverse a directed action, change the day, or
    # leave the original event under the scope of an unanswered question.
    alternatives = [claim._replace(actor=b), claim._replace(patient=y)]
    if people is patients:
        alternatives.append(claim._replace(actor=x, patient=a))
    if day >= 0:
        alternatives.append(claim._replace(day=later))
    alternative = alternatives[next(bits) % len(alternatives)]
    flags = next(bits)
    return (claim, side, background, alternative, flags, next(bits) % 6,
            next(bits) % 3, next(bits) % 2, next(bits) % 2)


def realize(s, french, label):
    claim, side, background, alt, flags, pattern, place, inverted, hidden = s
    tense = bool(flags & 1)
    neg = bool(flags & 2)
    voice = bool(flags & 4)
    front = bool(flags & 8)
    h = cap(clause(claim, french, neg, voice, tense, front)) + "."
    # Voice changes and adverb movement apply regardless of the verdict.
    report_voice = not voice if flags & 16 else voice
    report_front = not front if flags & 32 else front
    if pattern in (1, 2) and inverted:
        report_front = False
    polarity = bool(hidden) if label == 1 else neg != (label == 2)
    target = alt if label == 1 else claim
    focus = clause(target, french, polarity, report_voice, tense, report_front)
    foil = clause(side, french, not polarity, bool(flags & 64), tense, False)
    context = clause(background, french, bool(flags & 128), False, tense, False)
    line = cap(focus) + "."
    evidence = line
    others = [cap(context) + ".", cap(foil) + "."]
    if pattern in (1, 2):
        link = (", mais " if french else ", but ") if pattern == 1 else (" et " if french else " and ")
        # Cite just the independent clause, without its coordinate.
        if inverted:
            evidence = focus
            line = cap(foil) + link + focus + "."
        else:
            evidence = cap(focus)
            line = evidence + link + foil + "."
        others = others[:1]
    elif pattern == 3:
        # The question is never evidence, regardless of its polarity.
        asked = claim if label == 1 else alt
        question = clause(asked, french, neg, voice, tense, False)
        others[1] = ("Reste à savoir si " if french else "It is unclear whether ") + question + "."
    elif pattern == 4:
        # Same predicate under the opposite polarity, with a different
        # agent and a different object, in a separate sentence.
        others.reverse()
    elif pattern == 5:
        others = others[1:]
    others.insert(place % (len(others) + 1), line)
    return " ".join(others), h, "-" if label == 1 else evidence


def rows():
    """Yield 50,000 co-indexed rows in each language, interleaved by family."""
    schedule = []
    for i, family in enumerate(FAMILIES):
        seen = [set(), set()]
        accepted = seed = 0
        # 3,333 complete triplets plus one extra case per family. Rotate
        # the last label. No example is selected on the basis of a result.
        while accepted < 3334:
            s = scene(family, seed)
            seed += 1
            cases = []
            for label in (range(3) if accepted < 3333 else [i % 3]):
                pair = []
                for f, lang in enumerate(("en", "fr")):
                    p, h, span = realize(s, f, label)
                    if label != 1 and p.count(span) != 1:
                        raise ValueError("ambiguous evidence")
                    pair.append((lang, family, p, h, label, span))
                cases.append(pair)
            if any(row[3] in seen[f] for f, row in enumerate(cases[0])):
                continue
            for f, row in enumerate(cases[0]):
                seen[f].add(row[3])
            for pair in cases:
                key = f"grounded-order-v1/{family}/{accepted}/{pair[0][4]}"
                schedule.append((sha256(key.encode()).digest(), pair))
            accepted += 1
    for _, pair in sorted(schedule):
        yield from pair

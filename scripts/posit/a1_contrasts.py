"""Authored teaching contrasts, not factual knowledge or independent exams."""
from itertools import permutations

NAMES = "Lou Mila Oscar Sofia Sam Inès Zoé Amir Ada Milo Nora Eden Aya Jade Ruben Clara Jeanne Simon Oscarine Omar Anna Max Lina Victor Rita Iris Léon Émile Tom Malik Élise Léo Sacha Alba Anouk Pablo Yara Paul Hana Boris Kim Eva".split()
# Each tuple gives the hypothesis and three alternative premises in NLI order.
FR = [
 ("{a} a remis le dossier à {b}.", "{b} a reçu le dossier des mains de {a}.", "{a} envisage de remettre le dossier à {b}.", "{a} a renoncé à remettre le dossier à {b} et ne le lui a jamais remis."),
 ("{b} a rendu visite à {a}.", "{a} confirme avoir reçu la visite de {b} et le registre le prouve.", "{b} croit avoir rendu visite à {a}, sans certitude.", "{b} n’a jamais rendu visite à {a}."),
 ("{a} a peur de la réaction de {b}.", "{a} redoute la réaction de {b}.", "{b} se demande si {a} craint sa réaction.", "{a} ne ressent aucune peur face à la réaction de {b}."),
 ("{a} a prêté le vélo à {b}.", "{a} a prêté le vélo à {b}, et non le contraire.", "{b} a prêté le vélo à {a}.", "{b} a prêté le vélo à {a}, et non le contraire."),
 ("{a} a accepté la proposition de {b}.", "{a} a accepté la proposition de {b} mais pas le calendrier.", "{a} a accepté le calendrier de {b}.", "{a} a accepté le calendrier mais pas la proposition de {b}."),
 ("La fuite a causé la panne du four de {a}.", "Selon les mesures de {b}, la panne du four de {a} est effectivement due à la fuite.", "{b} soupçonne une fuite parmi les causes possibles de la panne du four de {a}.", "Les mesures de {b} excluent la fuite comme cause de la panne du four de {a}."),
 ("{a} a publié son étude avant {b}.", "{b} a publié son étude après {a}.", "{a} et {b} ont publié leurs études la même année.", "{b} a publié son étude avant {a}."),
 ("{a} a reçu exactement trois livres de {b}.", "{b} a donné au total trois livres à {a}.", "{b} a donné au moins deux livres à {a}.", "{b} a donné au total quatre livres à {a}."),
 ("{a} a assisté au vote de {b}.", "{a} a assisté au vote de {b}, comme chaque année.", "{a} a reçu une invitation pour le vote de {b}.", "{a} n’a pas assisté au vote de {b}."),
 ("{a} a approuvé le budget de {b}.", "Après examen, {a} a approuvé le budget de {b}.", "Si {a} approuve le budget de {b}, le chantier débutera.", "{a} a étudié le budget de {b} sans jamais l’approuver."),
]
EN = [
 ("{a} handed the file to {b}.", "{b} received the file directly from {a} by hand.", "{a} intends to hand the file to {b}.", "{a} never handed the file to {b}."),
 ("{b} visited {a}.", "The visitor log proves that {a} received a visit from {b}.", "{b} thinks they visited {a} but is unsure.", "{b} has never visited {a}."),
 ("{a} fears the reaction of {b}.", "{a} is afraid of how {b} will react.", "{b} wonders whether {a} fears their reaction.", "{a} feels no fear about how {b} will react."),
 ("{a} lent the bike to {b}.", "{a} lent the bike to {b}, not the other way around.", "{b} lent the bike to {a}.", "{b} lent the bike to {a}, not the other way around."),
 ("{a} accepted the proposal from {b}.", "{a} accepted the proposal from {b} but not the schedule.", "{a} accepted the schedule from {b}.", "{a} accepted the schedule but not the proposal from {b}."),
 ("The leak caused the failure of the oven owned by {a}.", "Measurements by {b} confirm that the oven owned by {a} failed because of the leak.", "{b} suspects a leak as a possible cause of the failure of the oven owned by {a}.", "The tests by {b} ruled out the leak as a cause of the failure of the oven owned by {a}."),
 ("{a} published a study before {b} did.", "{b} published a study after {a} did.", "{a} and {b} each published a study in the same year.", "{b} published the only study they wrote before {a} published their only study."),
 ("{a} received exactly three books from {b}.", "{b} gave {a} a total of three books.", "{b} gave {a} at least two books.", "{b} gave {a} a total of four books."),
 ("{a} attended the vote held by {b}.", "As usual, {a} attended the vote held by {b}.", "{a} was invited to attend the vote held by {b}.", "{a} did not attend the vote held by {b}."),
 ("{a} approved the budget proposed by {b}.", "After reviewing it, {a} approved the budget proposed by {b}.", "If {a} approves the budget proposed by {b}, construction will begin.", "{a} reviewed the budget proposed by {b} but never approved it."),
]


def generate(lang):
    forms = {"fr": FR, "en": EN}[lang]
    pairs = list(permutations(NAMES, 2))
    for k, forms_k in enumerate(forms):
        for i in range(2000):
            a, b = pairs[(i//3*113 + k*79) % len(pairs)]
            y = (i+k) % 3
            h = forms_k[0].format(a=a,b=b)
            p = forms_k[y+1].format(a=a,b=b)
            # Vary settings without using the answer to generate a context.
            context = SETTINGS[lang][(i//3 + k) % len(SETTINGS[lang])]
            yield (p+" "+context if (i//3)%2 else context+" "+p),h,y


SETTINGS = {
    "fr": (
        "La réunion a lieu dans un centre de recherche.",
        "La coopérative est ouverte depuis mardi.",
        "Le conservatoire prépare une exposition.",
        "La prochaine séance est prévue en juin.",
        "Le laboratoire publie une lettre mensuelle.",
        "Le tribunal est en travaux.",
        "La bibliothèque accueille un atelier de philosophie.",
        "La formation porte sur les finances publiques.",
        "La société de transport a déménagé.",
        "Le musée a rénové sa galerie des sciences.",
        "La prochaine enquête portera sur la perception du risque.",
    ),
    "en": (
        "The meeting takes place at a research centre.",
        "The cooperative has been open since Tuesday.",
        "The conservatory is preparing an exhibition.",
        "The next session is scheduled for June.",
        "The lab publishes a monthly newsletter.",
        "The courthouse is under renovation.",
        "The library hosts a philosophy workshop.",
        "The course covers public finance.",
        "The transport company has moved.",
        "The museum has renovated its science gallery.",
        "The next survey will cover risk perception.",
    ),
}

"""Targeted syntax lesson: French and English sentences with exact trees.

Usage: grammar.py {en|fr} COUNT SEED [HANS_TRAIN.tsv]
Rows are `form \t category \t head \t relation`. The generator teaches clause
structure (relatives, passives, embedded, conditional and coordinate clauses).
Its content words are disjoint from HANS; the optional file only checks that.
"""
import random, re, sys

lang, count, seed = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
R = random.Random(seed)
FR = lang == "fr"
if not FR:
    N = [w.split("/") for w in """pump/pumps valve/valves motor/motors robot/robots conveyor/conveyors sensor/sensors crane/cranes
    operator/operators technician/technicians supplier/suppliers welder/welders auditor/auditors driver/drivers engineer/engineers
    controller/controllers compressor/compressors bearing/bearings press/presses planner/planners inspector/inspectors
    mechanic/mechanics customer/customers nurse/nurses neighbor/neighbors teacher/teachers cousin/cousins dog/dogs child/children
    woman/women man/men girl/girls boy/boys team/teams company/companies pilot/pilots farmer/farmers waiter/waiters singer/singers
    chef/chefs plumber/plumbers coach/coaches player/players visitor/visitors guard/guards editor/editors sister/sisters""".split()]
    VT = [w.split("/") for w in """repair/repairs/repaired/repaired/repairing inspect/inspects/inspected/inspected/inspecting shift/shifts/shifted/shifted/shifting
    push/pushes/pushed/pushed/pushing follow/follows/followed/followed/following block/blocks/blocked/blocked/blocking
    drive/drives/drove/driven/driving check/checks/checked/checked/checking replace/replaces/replaced/replaced/replacing
    protect/protects/protected/protected/protecting carry/carries/carried/carried/carrying warn/warns/warned/warned/warning
    train/trains/trained/trained/training hit/hits/hit/hit/hitting watch/watches/watched/watched/watching
    feed/feeds/fed/fed/feeding greet/greets/greeted/greeted/greeting choose/chooses/chose/chosen/choosing hold/holds/held/held/holding
    find/finds/found/found/finding damage/damages/damaged/damaged/damaging visit/visits/visited/visited/visiting
    hire/hires/hired/hired/hiring teach/teaches/taught/taught/teaching send/sends/sent/sent/sending""".split()]
    VI = [w.split("/") for w in """stall/stalls/stalled/stalled/stalling vibrate/vibrates/vibrated/vibrated/vibrating depart/departs/departed/departed/departing
    fall/falls/fell/fallen/falling work/works/worked/worked/working hesitate/hesitates/hesitated/hesitated/hesitating jam/jams/jammed/jammed/jamming
    return/returns/returned/returned/returning overheat/overheats/overheated/overheated/overheating rest/rests/rested/rested/resting
    sing/sings/sang/sung/singing cook/cooks/cooked/cooked/cooking smile/smiles/smiled/smiled/smiling""".split()]
    # Third persons that are plural nouns as well.
    VI += [w.split("/") for w in """leak/leaks/leaked/leaked/leaking start/starts/started/started/starting drop/drops/dropped/dropped/dropping
    rise/rises/rose/risen/rising crack/cracks/cracked/cracked/cracking slip/slips/slipped/slipped/slipping spark/sparks/sparked/sparked/sparking
    rust/rusts/rusted/rusted/rusting burn/burns/burned/burned/burning squeak/squeaks/squeaked/squeaked/squeaking trip/trips/tripped/tripped/tripping
    drift/drifts/drifted/drifted/drifting break/breaks/broke/broken/breaking turn/turns/turned/turned/turning click/clicks/clicked/clicked/clicking""".split()]
    VS = [w.split("/") for w in """note/notes/noted state/states/stated confirm/confirms/confirmed suspect/suspects/suspected dread/dreads/dreaded
    discover/discovers/discovered fear/fears/feared notice/notices/noticed explain/explains/explained feel/feels/felt
    understand/understands/understood announce/announces/announced guess/guesses/guessed realize/realizes/realized repeat/repeats/repeated""".split()]
    MASS = "production water pressure oil steam power smoke traffic dust noise gas output".split()
    ADJ = "old new red faulty large small heavy broken green tired quick noisy hot main spare tall calm".split()
    PREP = [["near"], ["behind"], ["beside"], ["by"], ["under"], ["with"], ["above"], ["next", "to"], ["in", "front", "of"], ["from"]]
    PLACE = "workshop warehouse kitchen garden factory yard office street station school hall market".split()
    MARK = "although because after before when while since if unless as though until once in+case even+if whether+or+not even+though as+if so+that".split()
    SADV = "clearly perhaps yesterday today certainly maybe unfortunately suddenly probably apparently finally luckily possibly surely of+course in+fact in+short".split()
    MADV = "slowly quickly often again carefully twice early late".split()
    AND, OR = ["and", "but"], ["or"]
else:
    N = [w.split("/") for w in """pompe/pompes/f vanne/vannes/f moteur/moteurs/m robot/robots/m convoyeur/convoyeurs/m capteur/capteurs/m grue/grues/f
    opérateur/opérateurs/m technicien/techniciens/m fournisseur/fournisseurs/m soudeuse/soudeuses/f auditrice/auditrices/f chauffeur/chauffeurs/m
    ingénieure/ingénieures/f compresseur/compresseurs/m palier/paliers/m presse/presses/f mécanicien/mécaniciens/m cliente/clientes/f
    infirmier/infirmiers/m voisine/voisines/f professeure/professeures/f cousin/cousins/m chien/chiens/m femme/femmes/f homme/hommes/m
    fille/filles/f garçon/garçons/m équipe/équipes/f société/sociétés/f pilote/pilotes/m agricultrice/agricultrices/f serveur/serveurs/m
    chanteuse/chanteuses/f joueur/joueurs/m visiteuse/visiteuses/f gardien/gardiens/m sœur/sœurs/f machine/machines/f chaudière/chaudières/f""".split()]
    # infinitive / present 3s / 3p / participle (m)
    VT = [w.split("/") for w in """réparer/répare/réparent/réparé inspecter/inspecte/inspectent/inspecté déplacer/déplace/déplacent/déplacé pousser/pousse/poussent/poussé
    suivre/suit/suivent/suivi bloquer/bloque/bloquent/bloqué conduire/conduit/conduisent/conduit contrôler/contrôle/contrôlent/contrôlé
    remplacer/remplace/remplacent/remplacé protéger/protège/protègent/protégé porter/porte/portent/porté avertir/avertit/avertissent/averti
    former/forme/forment/formé heurter/heurte/heurtent/heurté surveiller/surveille/surveillent/surveillé nourrir/nourrit/nourrissent/nourri
    appeler/appelle/appellent/appelé choisir/choisit/choisissent/choisi tenir/tient/tiennent/tenu trouver/trouve/trouvent/trouvé
    abîmer/abîme/abîment/abîmé visiter/visite/visitent/visité recruter/recrute/recrutent/recruté alimenter/alimente/alimentent/alimenté
    déclencher/déclenche/déclenchent/déclenché voir/voit/voient/vu""".split()]
    VI = [w.split("/") for w in """vibrer/vibre/vibrent/vibré travailler/travaille/travaillent/travaillé attendre/attend/attendent/attendu chauffer/chauffe/chauffent/chauffé
    dormir/dort/dorment/dormi chanter/chante/chantent/chanté cuisiner/cuisine/cuisinent/cuisiné sourire/sourit/sourient/souri
    fonctionner/fonctionne/fonctionnent/fonctionné fuir/fuit/fuient/fui courir/court/courent/couru patienter/patiente/patientent/patienté""".split()]
    VS = [w.split("/") for w in """noter/note/notent/noté dire/dit/disent/dit signaler/signale/signalent/signalé voir/voit/voient/vu confirmer/confirme/confirment/confirmé
    soupçonner/soupçonne/soupçonnent/soupçonné savoir/sait/savent/su croire/croit/croient/cru découvrir/découvre/découvrent/découvert
    penser/pense/pensent/pensé craindre/craint/craignent/craint constater/constate/constatent/constaté expliquer/explique/expliquent/expliqué
    comprendre/comprend/comprennent/compris affirmer/affirme/affirment/affirmé espérer/espère/espèrent/espéré""".split()]
    ADJ = "rouge usé neuf défectueux lourd bruyant fatigué chaud principal vert rapide malade".split()
    AFEM = dict(usé="usée", neuf="neuve", défectueux="défectueuse", lourd="lourde", bruyant="bruyante", fatigué="fatiguée", chaud="chaude", principal="principale", vert="verte")
    PREP = [["derrière"], ["devant"], ["avec"], ["sous"], ["près", "de"], ["à", "côté", "de"], ["sur"], ["au-dessus", "de"], ["contre"]]
    PLACE = "atelier entrepôt cuisine jardin usine cour bureau rue gare école salle marché".split()
    MARK = ["quand", "si", "lorsque", "puisque", "comme", "parce+que", "alors+que", "pendant+que", "après+que", "dès+que", "tandis+que", "au+cas+où", "même+si", "à+moins+que", "bien+que", "sauf+si", "pour+que"]
    SADV = "clairement hier aujourd'hui certainement malheureusement soudain probablement apparemment finalement heureusement sûrement bien+sûr en+effet peut-être en+fait".split()
    MADV = "lentement rapidement souvent encore soigneusement vite tôt tard".split()
    AND, OR = ["et", "mais"], ["ou"]


class Tree:
    def __init__(self): self.rows = []
    def add(self, form, tag, label=None):
        self.rows.append([form, tag, None, label]); return len(self.rows) - 1
    def tie(self, d, h, label=None):
        self.rows[d][2] = h
        if label: self.rows[d][3] = label


def vowel(w): return w[0].lower() in "aeiouyéèêâîôœh" and w not in ("hangar",)


def noun(t, depth, label, plural=None, bare=False):
    """Returns (head, plural, feminine)."""
    if not FR and not plural and R.random() < .07:
        return t.add(R.choice(MASS), "NOUN", label), False, False
    e = R.choice(N); pl = R.random() < .4 if plural is None else plural
    fem = FR and e[2] == "f"
    form = e[1] if pl else e[0]
    adj = R.choice(ADJ) if R.random() < .2 else None
    own = R.random()
    if FR:
        if own < .1: det = ["ses" if pl else ("sa" if fem and not vowel(form) else "son")]
        elif own < .25: det = ["des" if pl else ("une" if fem else "un")]
        elif own < .3: det = ["ces" if pl else ("cette" if fem else ("cet" if vowel(form) else "ce"))]
        else: det = ["les" if pl else ("l'" if vowel(form) else ("la" if fem else "le"))]
    else:
        det = [R.choice(["his", "her", "their", "our"])] if own < .1 else [("some" if pl else ("an" if vowel(adj or form) else "a"))] if own < .25 else [R.choice(["these", "two", "three"]) if pl else "this"] if own < .3 else ["the"]
    if R.random() < .05 and not FR and pl: det = []
    ds = [t.add(d, "NUM" if d in ("two", "three") else "DET", "nummod" if d in ("two", "three") else "det") for d in det]
    a = t.add(adj, "ADJ", "amod") if adj and not FR else None
    h = t.add(form, "NOUN", label)
    if adj and FR:
        f = AFEM.get(adj, adj) if fem else adj
        if pl and f[-1] not in "sx": f = "principaux" if f == "principal" else f + "s"
        a = t.add(f, "ADJ", "amod")
    for d in ds: t.tie(d, h)
    if a is not None: t.tie(a, h)
    if depth > 0:
        x = R.random()
        if x < .22: pp(t, h, "nmod", depth - 1)
        elif x < .5: relative(t, h, pl, fem, depth - 1)
        elif x < .56: reduced(t, h, pl, fem)
    return h, pl, fem


def pp(t, h, label, depth, place=False):
    p = [R.choice(["in", "at", "inside"])] if place and not FR else ["dans"] if place else R.choice(PREP)
    if FR and p[-1] == "de":
        # Contraction with the article keeps one word: du, des.
        ks = [t.add(x, "ADV" if x in ("près", "au-dessus") else "ADP" if x == "à" else "NOUN", "case") for x in p[:-1]]
        e = R.choice(N); pl = R.random() < .4; f = e[1] if pl else e[0]
        if pl: c = [t.add("des", "ADP", "case")]
        elif e[2] == "m" and not vowel(f): c = [t.add("du", "ADP", "case")]
        else: c = [t.add("de", "ADP", "case"), t.add("l'" if vowel(f) else "la", "DET", "det")]
        n = t.add(f, "NOUN", label)
        for k in c: t.tie(k, n)
    else:
        ks = [t.add(x, {"next": "ADV", "front": "NOUN"}.get(x, "ADP"), "case") for x in p]
        if place:
            w = R.choice(PLACE)
            d = t.add(("l'" if vowel(w) else "le" if w in ("jardin", "bureau", "marché") else "la") if FR else "the", "DET", "det")
            n = t.add(w, "NOUN", label); t.tie(d, n)
        else: n = noun(t, depth, label)[0]
    t.tie(ks[0], n)
    for k in ks[1:]: t.tie(k, ks[0], "fixed")
    t.tie(n, h)


def neg(t): return R.random() < .15


def agree(v, pl, fem):
    return v + ("e" if fem else "") + ("s" if pl and not (v + ("e" if fem else "")).endswith("s") else "")


def verb(t, e, pl, fem, passive=False):
    """Finite group. Returns the head of the clause; arcs inside are closed."""
    no = neg(t); x = R.random(); pre = []; W = (lambda s, p: p if pl else s)
    if FR:
        if no: pre.append(("n'" if passive and not pl and x < .7 or (not passive and x < .5) or vowel(e[2 if pl else 1]) and not passive else "ne", "ADV.Neg", "advmod"))
        p = R.choice(["pas", "pas", "plus", "jamais"]) if no else None
        if passive:
            if x < .3: aux = [(W("est", "sont"), "AUX.Fin", "aux:pass")]
            elif x < .8: aux = [(W("a", "ont"), "AUX.Fin", "aux"), ("été", "AUX.Ppart", "aux:pass")]
            else: aux = [(W("était", "étaient"), "AUX.Fin", "aux:pass")]
            if no:
                pre[0] = ("n'" if aux[0][0][0] in "aeoé" else "ne",) + pre[0][1:]
                aux.insert(1, (p, "ADV.Neg", "advmod"))
            main, post = (agree(e[3], pl, fem), "VERB.Ppart"), []
        elif x < .5:
            aux = [(W("a", "ont"), "AUX.Fin", "aux")] + ([(p, "ADV.Neg", "advmod")] if no else [])
            main, post = (e[3], "VERB.Ppart"), []
        else: aux, main, post = [], (e[2] if pl else e[1], "VERB.Fin"), [(p, "ADV.Neg", "advmod")] if no else []
    else:
        n = [(R.choice(["not", "n't"]), "PART.Neg", "advmod")] if no else []
        if passive:
            a = W(*R.choice([("is", "are"), ("was", "were"), ("was", "were")]))
            if x < .15: aux = [(W("has", "have"), "AUX.Fin", "aux")] + n + [("been", "AUX.Ppart", "aux:pass")]
            elif x < .25: aux = [(R.choice(["may", "will", "could", "should"]), "AUX.Fin", "aux")] + ([("not", "PART.Neg", "advmod")] if no else []) + [("be", "AUX.Inf", "aux:pass")]
            else: aux = [(a, "AUX.Fin", "aux:pass")] + n
            main = (e[3], "VERB.Ppart")
        elif x < .12: aux, main = [(W("has", "have"), "AUX.Fin", "aux")] + n, (e[3], "VERB.Ppart")
        elif x < .25: aux, main = [(W(*R.choice([("is", "are"), ("was", "were")])), "AUX.Fin", "aux")] + n, (e[4], "VERB.Ger")
        elif x < .35: aux, main = [(R.choice(["may", "will", "could", "can", "might"]), "AUX.Fin", "aux")] + ([("not", "PART.Neg", "advmod")] if no else []), (e[0], "VERB.Inf")
        elif no: aux, main = [(R.choice([W("does", "do"), "did"]), "AUX.Fin", "aux")] + n, (e[0], "VERB.Inf")
        else: aux, main = [], ((e[2] if R.random() < .6 else e[0] if pl else e[1]), "VERB.Fin")
        post = []
    ks = [t.add(*k) for k in pre + aux]
    h = t.add(*main)
    ks += [t.add(*k) for k in post]
    for k in ks: t.tie(k, h)
    return h


def tail(t, h):
    if R.random() < .12: t.tie(t.add(R.choice(MADV), "ADV", "advmod"), h)
    if R.random() < .18: pp(t, h, "obl", 0, True)


def predicate(t, subj, pl, fem, depth):
    """Verb phrase whose subject is already placed (or relativised, None)."""
    x = R.random()
    if x < .5:
        h = verb(t, R.choice(VT), pl, fem); things(t, h, "obj", depth)
    elif x < .72:
        h = verb(t, R.choice(VT), pl, fem, True)
        if R.random() < .8:
            k = t.add("par" if FR else "by", "ADP", "case"); n = noun(t, depth - 1, "obl:agent")[0]; t.tie(k, n); t.tie(n, h)
        if subj is not None and t.rows[subj][3] == "nsubj": t.rows[subj][3] = "nsubj:pass"
    else: h = verb(t, R.choice(VI), pl, fem)
    tail(t, h)
    if subj is not None: t.tie(subj, h)
    return h


def things(t, h, label, depth):
    a, pl, fem = noun(t, depth - 1, label); t.tie(a, h)
    if R.random() < .15:
        c = t.add(R.choice(AND[:1] * 3 + OR), "CCONJ", "cc"); b = noun(t, 0, "conj")[0]; t.tie(c, b); t.tie(b, a); return a, True, fem
    return a, pl, fem


def relative(t, h, pl, fem, depth):
    comma = R.random() < .15
    if comma: c = t.add(",", "PUNCT", "punct")
    x = R.random()
    if x < .5:
        r = t.add("qui" if FR else R.choice(["who", "that", "which"]), "PRON.Rel", "nsubj")
        v = predicate(t, r, pl, fem, depth); lab = "acl:relcl"
    else:
        bare = not FR and x > .85 and not comma
        k = len(t.rows)
        r = None if bare else t.add("que" if FR else R.choice(["who", "that", "which", "whom"]), "PRON.Rel", "obj")
        s, p2, f2 = noun(t, 0, "nsubj")
        if FR and vowel(t.rows[k + 1][0]): t.rows[r][0] = "qu'"
        v = verb(t, R.choice(VT), p2, f2); t.tie(s, v)
        if r is not None: t.tie(r, v)
        lab = "acl:relcl"
    t.tie(v, h, lab)
    if comma:
        t.tie(c, v); t.tie(t.add(",", "PUNCT", "punct"), v)


def reduced(t, h, pl, fem):
    e = R.choice(VT)
    v = t.add(agree(e[3], pl, fem) if FR else e[3], "VERB.Ppart", "acl"); t.tie(v, h)
    if R.random() < .5:
        k = t.add("par" if FR else "by", "ADP", "case"); n = noun(t, 0, "obl:agent")[0]; t.tie(k, n); t.tie(n, v)
    else: pp(t, v, "obl", 0, True)


def clause(t, depth):
    s, pl, fem = noun(t, depth, "nsubj")
    if R.random() < .12:
        c = t.add(R.choice(AND[:1] * 3 + OR), "CCONJ", "cc"); b = noun(t, 0, "conj")[0]; t.tie(c, b); t.tie(b, s); pl = True
    if R.random() < .2:
        e = R.choice(VS)
        v = t.add(e[2] if FR and pl else e[1] if FR else R.choice([e[2], e[2], e[0] if pl else e[1]]), "VERB.Fin"); t.tie(s, v)
        m = t.add("que" if FR else "that", "SCONJ", "mark") if FR or R.random() < .6 else None
        k = len(t.rows)
        c = clause(t, 0)
        if FR and vowel(t.rows[k][0]): t.rows[m][0] = "qu'"
        t.tie(c, v, "ccomp")
        if m is not None: t.tie(m, c)
        return v
    return predicate(t, s, pl, fem, depth)


CLASS = {"in": "ADP", "of": "ADP", "case": "NOUN", "course": "NOUN", "fact": "NOUN", "short": "ADJ", "even": "ADV", "not": "PART.Neg", "or": "CCONJ",
         "au": "ADP", "cas": "NOUN", "où": "ADV", "même": "ADV", "à": "ADP", "moins": "ADV", "bien": "ADV", "sauf": "ADP", "pour": "ADP", "en": "ADP",
         "effet": "NOUN", "fait": "NOUN", "sûr": "ADJ", "parce": "ADV", "alors": "ADV", "pendant": "ADP", "après": "ADP", "dès": "ADP", "tandis": "ADV"}


def fixed(t, words, one, label):
    m = words.split("+")
    ks = [t.add(x, CLASS.get(x, one) if len(m) > 1 else one, label) for x in m]
    for k in ks[1:]: t.tie(k, ks[0], "fixed")
    return ks[0]


def existence(t):
    """There is (no) NP doing or that does; il y a, il n'y a pas de NP qui."""
    no = R.random() < .5; pl = R.random() < .3
    if FR:
        s = t.add("il", "PRON", "expl"); ks = [s]
        if no: ks.append(t.add("n'", "ADV.Neg", "advmod"))
        ks.append(t.add("y", "PRON", "expl")); v = t.add("a", "VERB.Fin")
        if no: ks.append(t.add("pas", "ADV.Neg", "advmod"))
    else:
        s = t.add("there", "PRON", "expl"); ks = [s]; v = t.add("are" if pl else "is", "VERB.Fin")
    for k in ks: t.tie(k, v)
    k = len(t.rows)
    n, pl, fem = noun(t, 0, "obj" if FR else "nsubj", pl); t.tie(n, v)
    if no and t.rows[k][3] == "det":
        t.rows[k][0] = ("d'" if vowel(t.rows[k + 1][0]) else "de") if FR else "no"
    x = R.random()
    if FR or x < .25: relative(t, n, pl, fem, 0)
    elif x < .9:
        o = R.random() < .6; e = R.choice(VT if o else VI)
        g = t.add(e[4], "VERB.Ger", "acl"); t.tie(g, n)
        if o: things(t, g, "obj", 0)
        if R.random() < .5: pp(t, g, "obl", 0, R.random() < .5)
    return v


def mark(t):
    return fixed(t, R.choice(MARK), "SCONJ", "mark")


def sentence():
    t = Tree(); x = R.random()
    if x < .2:
        m = mark(t); a = clause(t, 0); t.tie(m, a)
        c = t.add(",", "PUNCT", "punct") if R.random() < .85 else None
        h = clause(t, 1); t.tie(a, h, "advcl")
        if c is not None: t.tie(c, a)
    elif x < .27:
        h = clause(t, 1); m = mark(t); a = clause(t, 0); t.tie(m, a); t.tie(a, h, "advcl")
    elif x < .39:
        h = clause(t, 0); p = t.add(",", "PUNCT", "punct") if R.random() < .7 else None
        c = t.add(R.choice(AND * 2 + OR), "CCONJ", "cc"); b = clause(t, 0)
        for k in (p, c):
            if k is not None: t.tie(k, b)
        t.tie(b, h, "conj")
    elif x < .47:
        a = fixed(t, R.choice(SADV), "ADV", "advmod"); c = t.add(",", "PUNCT", "punct") if R.random() < .5 else None
        h = clause(t, 0)
        for k in (a, c):
            if k is not None: t.tie(k, h)
    elif x < .53: h = existence(t)
    elif x < .63:
        s, pl, fem = noun(t, 0, "nsubj"); h = verb(t, R.choice(VI + VT), pl, fem); t.tie(s, h)
    else: h = clause(t, 2)
    if R.random() < .93: t.tie(t.add(".", "PUNCT", "punct"), h)
    t.rows[h][2], t.rows[h][3] = -1, "root"
    f = t.rows[0][0]; t.rows[0][0] = f[0].upper() + f[1:]
    return t.rows


if len(sys.argv) > 4:
    used = {w for l in open(sys.argv[4]).read().splitlines()[1:] for w in l.split("\t")[5].lower().split()}
    mine = {f for e in N + VT + VI + VS for f in e} | set(ADJ)
    clash = sorted(mine & used)
    if clash: print("shared with HANS:", *clash, file=sys.stderr)
for _ in range(count):
    rows = sentence()
    assert all(r[2] is not None and r[3] for r in rows), rows
    print("\n".join(f"{a}\t{b}\t{h + 1}\t{l}" for a, b, h, l in rows) + "\n")

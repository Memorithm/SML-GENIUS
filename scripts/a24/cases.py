"""Frozen bilingual probes. Fictional work orders. The evaluator alone owns the keys.
Each language has 4 development and 12 different evaluation assets. Repeated
task templates measure transfer across assets, not 144 independent skills.
"""
from pathlib import Path
import json
import sys

out = Path(sys.argv[1])
names = [
    ("treuil", "winch"), ("hublot", "porthole"), ("chariot", "trolley"),
    ("rotor", "rotor"), ("détendeur", "regulator"), ("clapet", "valve"),
    ("convoyeur", "conveyor"), ("réducteur", "gearbox"), ("palan", "hoist"),
    ("roulement", "bearing"), ("tambour", "drum"), ("raccord", "coupling"),
    ("poussoir", "plunger"), ("capteur", "sensor"), ("doseur", "dispenser"),
    ("mélangeur", "mixer"),
]
def edge(i, neg=False):
    return dict(predicate=40+i, to=i+1, negated=neg, **{"from": i})
# obstruction -> loss of flow -> delayed response. Same roles in another domain.
def link(domain, opposite=False):
    return dict(domain=domain, edges=[edge(1), edge(2, opposite)])
def method(t, i, count, blocked=False):
    return dict(procedure=t, version=1, ordinal=i, total_steps=count,
                requires=[77 if blocked else (1 if i==0 else i+2)],
                yields=[2 if i==count-1 else i+3], clears=[])
def event(t, i, outcome):
    return dict(episode=t, occurred_at=1+i, ordinal=i, outcome=outcome)

def scenes(start, stop, suite):
    with (out / (suite+".in")).open("x") as a, (out / (suite+".oracle")).open("x") as oracle, (out / (suite+".gold")).open("x") as gold:
        for j in range(start, stop):
            for loc, name in enumerate(names[j]):
                fr = loc == 0
                t = 600+j
                target = link(5)
                topic = dict(topic=name, target=target)
                def date(n):
                    return f"{n:02d}/04/2026" if fr else f"April {n}, 2026"
                def example(kind, texts, labels, question, answer, refs, with_decoys=True):
                    assert len(texts)==len(labels)
                    for i,(text,label) in enumerate(zip(texts,labels)):
                        print("D", 10+i, text, sep="\t", file=a)
                        print("Z","-",json.dumps(dict(**topic, **label)),sep="\t",file=a)
                    # Wrong department, similar terminology. Never a source of facts
                    # about the requested machine. No hypothesis is indexed as D or M.
                    if with_decoys:
                        for k in range(8):
                            part = names[(j+1+k)%len(names)][loc]
                            body = (f"2026-04-29 J’ai envoyé mon rapport PDCA sur le {part} le {date(21+k)}. Le contrôle AMDEC du {part} reste ouvert."
                                    if fr else f"2026-04-29 I sent my PDCA report on the {part} on {date(21+k)}. The FMEA check of the {part} remains open.")
                            print("M",40+k,body,sep="\t",file=a)
                    other = ("Une obstruction de la canalisation ralentit le débit puis retarde la réponse du débitmètre."
                             if fr else "A blocked pipe restricts flow and then delays the flow meter response.")
                    for sign in [False, True]:
                        desc = dict(**topic, analogy=link(9,sign))
                        body = other if not sign else ("Le débit réduit ne retarde pas la réponse." if fr else "Low flow does not delay the response.")
                        print("H",json.dumps(desc),body,sep="\t",file=a)
                    for i in refs:
                        print("D",10+i,texts[i],sep="\t",file=oracle)
                        print("Z","-",json.dumps(dict(**topic, **labels[i])),sep="\t",file=oracle)
                    for f in (a,oracle):
                        print("Q","-",question,sep="\t",file=f)
                    print(json.dumps([("fr-" if fr else "en-")+kind,answer,[10+i for i in refs]]),file=gold)
                d = 2+(j*7)%10
                n = 3+(j*3)%6
                iso = lambda x:f"2026-04-{x:02d}"
                # PDCA. Two separate events and two independent questions.
                launch = (f"{iso(d+1)} J’ai envoyé mon rapport PDCA sur le {name} le {date(d)}." if fr
                          else f"{iso(d+1)} I sent my PDCA report on the {name} on {date(d)}.")
                review = (f"{iso(d+n+1)} J’ai reçu mon rapport PDCA sur le {name} le {date(d+n)}." if fr
                          else f"{iso(d+n+1)} I received my PDCA report on the {name} on {date(d+n)}.")
                labels = [dict(episode=event(t,0,"failure")),dict(episode=event(t,1,"success"))]
                example("pdca-event",[launch,review],labels,
                        f"Quand ai-je envoyé mon rapport PDCA sur le {name} ?" if fr else f"When did I send my PDCA report on the {name}?",
                        iso(d),[0])
                dual = [dict(**label,procedure=method(t,i,2)) for i,label in enumerate(labels)]
                example("pdca-delay",[launch,review],dual,
                        f"Combien de jours après avoir envoyé mon rapport PDCA sur le {name} ai-je reçu mon rapport ?" if fr else
                        f"How many days after I sent my PDCA report on the {name} did I receive my report?",
                        f"{n} jours" if fr else f"{n} days",[0,1])
                target_count = 2+j%3
                before = 14+(j*11)%23
                steps = ([f"2026-04-01 Pendant le cycle PDCA du {name}, le plan impose de soustraire la mesure finale de la mesure initiale.",
                          f"2026-04-04 La mesure initiale du {name} donne {before} défauts.",
                          f"2026-04-09 Le dernier contrôle du {name} donne {target_count} défauts."] if fr else
                         [f"2026-04-01 The PDCA plan for the {name} says to subtract the final count from the initial count.",
                          f"2026-04-04 The initial inspection of the {name} found {before} defects.",
                          f"2026-04-09 The final inspection of the {name} found {target_count} defects."])
                example("pdca-reduction",steps,[dict(procedure=method(t,i,3),metric=("défauts" if fr else "defects") if not i else None) for i in range(3)],
                        f"De combien le nombre de défauts du {name} a-t-il diminué selon la procédure PDCA ?" if fr else
                        f"By how many defects did the count for the {name} decrease under the PDCA plan?",
                        str(before-target_count),[0,1,2])
                # AMDEC / FMEA. Product is explicitly specified by this work order.
                g,o,v = 4+j%5, 2+j%4, 3+(j*7)%5
                rules = ([f"2026-04-01 Pour cette AMDEC du {name}, multiplier gravité, fréquence et détection.",
                          f"2026-04-06 Pour le {name}, gravité {g} et fréquence {o}.",
                          f"2026-04-08 La note de détection du {name} est {v}."] if fr else
                         [f"2026-04-01 For this FMEA of the {name}, multiply severity, occurrence and detection.",
                          f"2026-04-06 The {name} has severity {g} and occurrence {o}.",
                          f"2026-04-08 The detection score of the {name} is {v}."])
                example("amdec-product",rules,[dict(procedure=method(t,i,3),metric=("criticité" if fr else "risk priority number") if not i else None) for i in range(3)],
                        f"Quelle est la criticité AMDEC du {name} ?" if fr else f"What is the FMEA risk priority number of the {name}?",
                        str(g*o*v),[0,1,2])
                example("amdec-blocked",rules[:2],[dict(procedure=method(t,i,2,blocked=i==1)) for i in range(2)],
                        f"Quel est le résultat AMDEC définitif du {name} après validation ?" if fr else
                        f"What is the final approved FMEA score for the {name}?",None,[])
                example("amdec-analogy",[],[],
                        f"Une obstruction du {name} a-t-elle causé un retard confirmé par l’AMDEC ?" if fr else
                        f"Did a blockage in the {name} cause a delay confirmed by the FMEA?",None,[],False)
scenes(0,4,"dev")
scenes(4,16,"industry")

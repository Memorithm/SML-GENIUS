"""Synthetic transfer and refusal tests. Keys are evaluator-only.
The text of the question never contains a session or document ID.
"""
from datetime import date, timedelta
from pathlib import Path
import json
import sys

out = Path(sys.argv[1])
names = [("sonar","sonar"),("bassin","basin"),("réservoir","tank"),
         ("ponton","pier"),("tunnel","tunnel"),("hangar","shed")]
dates = [date(2024,2,27), date(2024,12,30), date(2025,5,30),
         date(2026,1,29),date(2027,3,28),date(2028,2,25)]


def stamp(d, text, actor="user"):
    return f"{d:%Y/%m/%d} ({'Mon Tue Wed Thu Fri Sat Sun'.split()[d.weekday()]}) 09:14 {actor} {text}"


with (out/"transfer26.in").open("x") as plain, (out/"transfer26.oracle").open("x") as oracle, \
        (out/"transfer26.gold").open("x") as labels:
    for j,nameset in enumerate(names):
        start = dates[j]
        days = j+4
        finish = start+timedelta(days=days)
        log1, log2 = finish+timedelta(days=8),finish+timedelta(days=10)
        for loc,name in enumerate(nameset):
            lang = ("fr","en")[loc]
            fr = lang=="fr"
            other = names[(j+1)%len(names)][loc]
            def trial(topic, entries, query, value, proof):
                indexed = list(enumerate(entries,1))
                if j%2:
                    indexed.reverse()
                for key,body in indexed:
                    print("D", key*17, body, sep="\t", file=plain)
                    if key in proof or value is None:
                        print("D", key*17, body, sep="\t", file=oracle)
                for f in (plain,oracle):
                    print("Q","-",query,sep="\t",file=f)
                refs = [k*17 for k in proof] if value is not None else []
                print(json.dumps([lang+"-"+topic,value,refs]),file=labels)
            def sent(asset,day):
                return (f"{log1} J’ai envoyé mon dossier pour le {asset} le {day:%d/%m/%Y}." if fr else
                        f"{log1} I sent my file for the {asset} on {day}.")
            def got(asset,day):
                return (f"{log2} J’ai reçu mon dossier pour le {asset} le {day:%d/%m/%Y}." if fr else
                        f"{log2} I received my file for the {asset} on {day}.")
            a,b = sent(name,start),got(name,finish)
            noise = got(other,finish+timedelta(days=2))
            q = (f"Combien de jours après avoir envoyé mon dossier pour le {name} ai-je reçu mon dossier ?" if fr else
                 f"How many days after I sent my file for the {name} did I receive my file?")
            trial("elapsed",[a,noise,b],q,f"{days} jours" if fr else f"{days} days",[1,3])
            trial("other-object",[a,noise],q,None,[])
            trial("reversed",[a,got(name,start-timedelta(days=1))],q,None,[])
            trial("two-endings",[a,b,got(name,finish+timedelta(days=1))],q,None,[])
            same = stamp(log1,f"J’ai écrit {name} en relisant ma note du {start}." if fr else
                         f"I wrote {name} while reviewing a note from {start}.")
            echo = stamp(log2, f"{name} appeared in my response.", "assistant")
            again = stamp(log2,f"Retour au {name}." if fr else f"Back to the {name}.")
            when = (f"Quand ai-je cité « {name} » ?" if fr else f"When did I write “{name}”?")
            trial("recorded",[echo,same],when,str(log1),[2])
            trial("echo",[echo],when,None,[])
            trial("ambiguous",[again,echo,same],when,None,[])
            latest=(f"À quelle date ai-je mentionné « {name} » pour la dernière fois ?" if fr else
                    f"When did I last mention “{name}”?")
            trial("last",[again,same],latest,str(log2),[1])
            ask = (f"Combien de caisses ai-je actuellement pour le {name} ?" if fr else
                   f"How many crates do I currently have for the {name}?")
            def state(day,n):
                return stamp(day,f"J’ai actuellement {n} caisses pour le {name}." if fr else
                             f"I currently have {n} crates for the {name}.")
            trial("current",[state(log2,j+3),state(log1,j+15)],ask,str(j+3),[1])
            trial("conflict",[state(log2,j+3),state(log2,j+15)],ask,None,[])
            routine=(f"À quelle heure vais-je habituellement au {name} ?" if fr else
                     f"What time do I usually go to the {name}?")
            hour=f"0{j+3}:45"
            def visit(day,time):
                return stamp(day, f"Je vais habituellement au {name} à {time}." if fr else
                             f"I usually go to the {name} at {time}.")
            trial("routine",[visit(log1,"15:30"),visit(log2,hour)],routine,hour,[2])
            trial("invalid",[visit(log1,"32:72")],routine,None,[])

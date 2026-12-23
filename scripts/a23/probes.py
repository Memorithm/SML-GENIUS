"""Fixed bilingual probes and spaced capacity needles. Offline, no model feedback."""
from pathlib import Path
import sys,json
out=Path(sys.argv[1])
def probes():
    with (out/"fresh.in").open("x") as a,(out/"fresh.oracle").open("x") as b,(out/"fresh.gold").open("x") as g:
        def add(kind,rows,q,answer,proof,clock=None,edge=None):
            for i,(tag,session,s) in enumerate(rows):
                print(tag,session,s,sep="\t",file=a)
                if i in proof:print("M",session.split(",")[0],s,sep="\t",file=b)
            if edge:
                for rel in edge: print("E",rel,"1,2,1",sep="\t",file=a)
            if clock:print("T",*clock,sep="\t",file=a)
            for f in (a,b):print("Q","-",q,sep="\t",file=f)
            print(json.dumps([kind,answer,[int(rows[i][1].split(',')[0]) for i in proof]]),file=g)
        for fr,names in [(True,["devis","contrat","mandat"]),(False,["report","contract","invoice"])]:
            lg="fr-" if fr else "en-"
            for j,name in enumerate(names):
                q=f"Quand ai-je signé mon {name} ?" if fr else f"When did I send my {name}?"
                def body(day):
                    return (f"2026-06-18 J’ai signé mon {name} le {day:02d}/06/2026." if fr else f"2026-06-18 I sent my {name} on June {day}, 2026.")
                old,new=body(5+j),body(10+j)
                add(lg+"local",[("M","3",old)],q,f"2026-06-0{5+j}",[0])
                items=[("D","3,2,1,-,1,7",old),("D","9,2,1,-,7,-",new)]
                add(lg+"corrected",items,q,f"2026-06-{10+j}",[1],(8,7))
                add(lg+"past",items,q,f"2026-06-0{5+j}",[0],(8,6))
                add(lg+"conflict",[("D","3,2,1,-,1,-",old),items[1]],q,None,[])
                add(lg+"expired",[("D","8,2,1,4,1,-",new)],q,None,[],(4,8))
                add(lg+"absent",[("M","3","2026-07-08 The weather is cloudy.")],q,None,[])
            for j,(x,y) in enumerate([("tablier","casque"),("pinceau","rouleau"),("marteau","burin")] if fr else [("silver watch","white scarf"),("wooden box","green hat"),("water bottle","paper bag")]):
                first=f"2026-02-04 J’ai acheté le {x} pour {7+j},25 €." if fr else f"2026-02-04 I bought a {x} for ${7+j}.25."
                second=f"2026-02-16 J’ai payé 13,75 € pour le {y}." if fr else f"2026-02-16 I purchased a {y} for $13.75."
                q=f"Combien ai-je payé au total pour le {x} et le {y} ?" if fr else f"What is the total cost of the {x} and the {y}?"
                add(lg+"two",[("D","2",first),("M","7",second)],q,str(21+j)+(" €" if fr else " $"),[0,1])
            rows=[("D","1","2026-05-01 J’ai envoyé mon colis le 01/05/2026." if fr else "2026-05-01 I sent my parcel on May 1, 2026."),("D","2","2026-05-09 J’ai reçu mon colis le 09/05/2026." if fr else "2026-05-09 I received my parcel on May 9, 2026.")]
            q="Combien de jours après avoir envoyé mon colis ai-je reçu mon colis ?" if fr else "How many days after I sent my parcel did I receive my parcel?"
            add(lg+"linked",rows,q,"8 jours" if fr else "8 days",[0,1],edge=["support"])
            add(lg+"objection",rows,q,None,[],edge=["support","object"])
def capacity(n):
    # Each filler page has 200 A7 text units (100 short words + spaces).
    # Filler is generated from a counter unrelated to the probe vocabulary.
    targets=["alder","maple","peach","elm","birch","pine","oak","plum","reed","ash","cedar","fir","rose","berry","fern","poppy","clover","mint","vine","sage","iris","palm","spruce","thyme"]
    with (out/f"size{n}.in").open('x') as a,(out/f"size{n}.oracle").open('x') as b,(out/f"size{n}.gold").open('x') as g:
        for i in range(n//200):
            if i%(n//200//24)==0 and i//(n//200//24)<24:
                k=i//(n//200//24)
                print("D",i,f"2026-08-31 I sent my {targets[k]} on August {k+1}, 2026.",sep="\t",file=a)
                print(json.dumps(["needle",f"2026-08-{k+1:02d}",[i]]),file=g)
            else:
                print("M",i," ".join([f"lot{i}"]+["zone"]*98+["stop."]),sep="\t",file=a)
        # Top up with nonmatching short terms to reach at least n.
        for j in range(22):print("M",50000+j," ".join(["area"]*99+["end."]),sep="\t",file=a)
        for k,name in enumerate(targets):
            q=f"When did I send my {name}?"
            print("R",0,q,sep="\t",file=a)
            print("M",k*(n//200//24),f"2026-08-31 I sent my {name} on August {k+1}, 2026.",sep="\t",file=b)
            print("Q",0,q,sep="\t",file=b)
probes()
for n in [256000,1000000,2000000,4000000,8000000]:capacity(n)

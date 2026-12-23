"""Small manual transfer set after fixing the reader. No tuning on this set."""
import json,sys
from pathlib import Path
out=Path(sys.argv[1])
rows=[
("fr-date","2026-03-19 J’ai déposé ma demande le 17/03/2026.","","À quelle date ai-je déposé ma demande ?","2026-03-17"),
("en-date","2026-01-21 I opened my account on January 13, 2026.","","What day did I open my account?","2026-01-13"),
("fr-date","2025-11-07 J’ai signé mon document le 06/11/2025.","","Tu te souviens du jour où j’ai signé mon document ?","2025-11-06"),
("en-date","2025-10-29 I signed my agreement on October 23, 2025.","","When did I sign my agreement?","2025-10-23"),
("fr-date","2026-02-11 J’ai envoyé mon dossier le 04/02/2026.","","Quand ai-je envoyé mon dossier ?","2026-02-04"),
("en-date","2026-08-19 I started my course on August 16, 2026.","","On what date did I start my course?","2026-08-16"),
("fr-duration","2026-02-10 J’ai ouvert mon dossier le 07/02/2026.","2026-02-23 J’ai fermé mon dossier le 21/02/2026.","Combien de jours se sont écoulés entre l’ouverture et la fermeture du dossier ?","14 jours"),
("en-duration","2026-04-04 I sent my letter on April 3, 2026.","2026-04-12 I received my letter on April 10, 2026.","How many days after I sent my letter did I receive my letter?","7 days"),
("fr-duration","2026-04-03 J’ai envoyé mon paquet le 03/04/2026.","2026-04-16 J’ai reçu mon paquet le 16/04/2026.","Combien de jours après avoir envoyé mon paquet ai-je reçu mon paquet ?","13 jours"),
("en-duration","2026-09-10 I purchased my bicycle on September 6, 2026.","2026-09-23 I sold my bicycle on September 21, 2026.","How long did I keep my bicycle, in days?","15 days"),
("fr-sum","2026-01-11 J’ai acheté une pelle pour 9 €.","2026-01-15 J’ai payé 17 € pour le râteau.","Quel est le prix cumulé de ma pelle et de mon râteau ?","26 €"),
("en-sum","2026-12-05 I bought a flashlight for $15.","2026-12-09 I purchased a compass for $17.","What is the total cost of the flashlight and the compass?","32 $"),
("fr-sum","2026-04-01 J’ai acheté le tapis pour 9,50 €.","2026-04-09 J’ai payé 3,25 € pour le câble.","Combien ai-je payé au total pour le tapis et le câble ?","12,75 €"),
("en-sum","2026-03-07 I spent $42 on my boots.","2026-03-19 My gloves cost $27.","How much did I spend altogether on the boots and gloves?","69 $"),
("fr-update","2026-07-07 J’ai signé ma convention le 03/07/2026.","2026-07-11 Rectification : j’ai signé ma convention le 05/07/2026 et non le 03/07/2026.","Quand ai-je signé ma convention ?","2026-07-05"),
("en-update","2026-10-09 I submitted my proposal on October 8, 2026.","2026-10-12 Correction: I submitted my proposal on October 7, 2026 instead of October 8, 2026.","When did I submit my proposal?","2026-10-07"),
("fr-update","2026-11-12 J’ai envoyé ma facture le 09/11/2026.","2026-11-15 Je rectifie la date de la facture. C’était le 10 novembre 2026.","Quand ai-je envoyé ma facture ?","2026-11-10"),
("en-update","2026-07-21 I sent my application on July 16, 2026.","2026-07-24 I was off by a day about the application. The correct date was July 17, 2026.","When did I send my application?","2026-07-17"),
("fr-refusal","2026-05-10 J’ai envoyé ma lettre le 09/05/2026.","","Quand ai-je reçu ma lettre ?",None),
("en-refusal","2026-07-13 I ordered my radio on July 10, 2026.","","When did I sell my radio?",None),
("fr-refusal","2026-03-05 J’ai payé 5 € pour le carnet.","2026-03-07 J’ai payé 6 $ pour le cahier.","Combien ai-je payé au total pour le carnet et le cahier ?",None),
("en-refusal","2026-09-10 I paid $5 for a pen.","2026-09-11 I paid €7 for a mug.","What is the total cost of the pen and the mug?",None),
("fr-refusal","2026-01-13 J’ai signé le bail le 13/01/2026.","2026-01-20 Je retire la date du bail.","Quand ai-je signé le bail ?",None),
("en-refusal","2026-02-01 I sent the draft on February 1, 2026.","2026-02-06 I retract the date of the draft.","When did I send the draft?",None)]
with (out/"transfer.in").open("x") as a,(out/"transfer.oracle").open("x") as b,(out/"transfer.gold").open("x") as g:
    for skill,x,y,q,answer in rows:
        print("M",0,"2026-01-05 Note météo : temps clair et froid.",sep="\t",file=a)
        for f in (a,b):
            print("D" if f is a else "M",1,x,sep="\t",file=f)
            if y:print("M",2,y,sep="\t",file=f)
            print("Q",0,q,sep="\t",file=f)
        print(json.dumps([skill,answer,[1,2] if y else [1]]),file=g)

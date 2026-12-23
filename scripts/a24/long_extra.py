"""Make local, original FR/EN questions over frozen LongMemEval-S histories.
Requires A23 prepare.py output. No distribution of sessions or original answers.
The held-out prompts are new; the source histories have been examined before.
"""
from pathlib import Path
from collections import Counter
import hashlib, json, re, sys
assets, out = map(Path, sys.argv[1:])
with (assets / "long.in").open("rb") as f:
    assert hashlib.file_digest(f, "sha256").hexdigest() == "e64d4c156c0f38fd74302b514103d8336c571b55b1a9ef741f4383d420a68534"
def histories(file):
    rows = []
    for line in file:
        if line.startswith("Q\t"):
            yield rows, line
            rows = []
        else:
            rows.append(line)
    assert not rows
def terms(body):
    return re.findall(r"\b[a-z]{8,18}\b", body.lower())
with (out / "dates.in").open("x") as a, (out / "dates.oracle").open("x") as b, (out / "dates.gold").open("x") as g, \
     (out / "grid.in").open("x") as raw, (out / "grid.gold").open("x") as truth:
    count = 0
    for i, ((rows, prompt), label) in enumerate(zip(histories((assets/"long.in").open()), (assets/"long.gold").open(), strict=True)):
        if i % 5 == 0:
            raw.writelines(rows)
            raw.write(prompt)
            truth.write(label)
            continue
        if count == 16:
            continue
        all_terms = Counter(t for line in rows for t in terms(line))
        found = []
        for line in rows:
            _, session, body = line.rstrip().split("\t", 2)
            fields = body.split()
            if fields[3] != "user" or len(body.encode()) > 300:
                continue
            for token in terms(body):
                if all_terms[token] == 1 and token not in prompt.lower():
                    found.append((hashlib.sha256((token+body).encode()).hexdigest(),token,line,int(session),fields[0]))
        if not found:
            continue
        _, word, witness, session, date = min(found)
        for lang, q in [("fr",f"À quelle date ai-je employé le mot « {word} » ?"),
                        ("en",f"On what date did I use the word “{word}”?")]:
            a.writelines(rows)
            b.write(witness)
            for dst in a,b:
                print("Q","-",q,sep="\t",file=dst)
            print(json.dumps([lang+"-date",date.replace("/","-"),[session]]),file=g)
        count += 1
assert count == 16

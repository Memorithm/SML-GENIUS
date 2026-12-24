"""Additional FR/EN mention tests on previously replayed LongMemEval-S
histories. Keep raw histories local. Do not select by reader output.
Run only after freezing the reader. These are not official benchmark items.
"""
import hashlib
import json
from pathlib import Path
import re
import sys
from collections import defaultdict

src, dest = map(Path, sys.argv[1:])
with (src/"long.in").open("rb") as f:
    if hashlib.file_digest(f,"sha256").hexdigest() != "e64d4c156c0f38fd74302b514103d8336c571b55b1a9ef741f4383d420a68534":
        raise ValueError("unexpected source")


def histories(f):
    batch = []
    for line in f:
        if line.startswith("Q\t"):
            yield batch
            batch = []
        else:
            batch.append(line)
    if batch:
        raise ValueError("truncated history")


def cases(lines):
    pairs, other, raw = defaultdict(list), defaultdict(list), []
    for i, row in enumerate(lines):
        _, session, body = row.rstrip().split("\t", 2)
        date, _, _, role, content = body.split(" ", 4)
        raw.append((date.replace("/", "-"), int(session), len(body.encode()), len(body)))
        tokens = set(re.findall(r"\b[a-z]{7,16}\b", content.lower()))
        for term in tokens:
            (pairs if role=="user" else other)[term].append(i)
    def ordered(seq):
        return sorted(seq,key=lambda s:hashlib.sha256(("A26"+"|"+s).encode()).digest())
    # Eligibility depends on speaker, count and the fixed evidence envelope.
    # A same-session echo does not count as a second date.
    multi = ordered(t for t, ids in pairs.items()
                    if len(ids)==2 and raw[ids[0]][:2]!=raw[ids[1]][:2]
                    and raw[ids[0]][0]!=raw[ids[1]][0]
                    and max(raw[i][2] for i in ids)<=440)
    echo = ordered(t for t, ids in other.items()
                   if t not in pairs and any(raw[i][2]<=480 for i in ids))
    if not multi or not echo:
        return
    token = multi[0]
    ids = sorted(pairs[token],key=lambda i:raw[i][0])
    stray = next(i for i in other[echo[0]] if raw[i][2]<=480)
    for lang in ("fr","en"):
        for group, target, refs in [
            ("first",ids[0],ids), ("last",ids[1],ids),
            ("ambiguous",None,ids), ("other",None,[stray]),
        ]:
            word = echo[0] if group=="other" else token
            when = {"first":" pour la première fois","last":" pour la dernière fois"}.get(group,"")
            order = {"first":"first ","last":"last "}.get(group,"")
            prompt = (f"Quel jour ai-je écrit le terme « {word} »{when} ?" if lang=="fr" else
                      f"On which day did I {order}mention the term “{word}”?")
            expected = raw[target][0] if target is not None else None
            expected_sessions = [] if target is None else [raw[target][1]]
            def page(n):
                return 1+max(0,(raw[n][3]-512+447)//448)
            direct=sorted(refs)
            page_ids = [] if target is None else [sum(page(n) for n in seq if n<target)
                       for seq in (range(len(lines)),direct)]
            yield [lang+"-"+group,expected,expected_sessions], page_ids, prompt, [lines[i] for i in direct]


with (dest/"mentions.in").open("x") as plain, (dest/"mentions.oracle").open("x") as oracle, \
        (dest/"mentions.gold").open("x") as gold, (dest/"mentions.pages").open("x") as turns:
    total=0
    for i,batch in enumerate(histories((src/"long.in").open())):
        # Exclude the first 100 histories and every fifth history (DEV).
        if i<100 or i%5==0:
            continue
        sample=list(cases(batch))
        if not sample:
            continue
        for expected,ids,prompt,direct in sample:
            plain.writelines(batch)
            oracle.writelines(direct)
            for out in (plain,oracle):
                print("Q","-",prompt,sep="\t",file=out)
            print(json.dumps(expected),file=gold)
            print(json.dumps([i,ids]),file=turns)
        total+=1
        if total==20:
            break
    if total!=20:
        raise ValueError("not enough histories")

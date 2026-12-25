"""Offline paired audit after prediction. Export no passage, link payload or question.
LongMemEval-S uses internal normalized answer EM, and a separate strict
citation metric resolved down to original turns. Other QA requires exact text
and the exact set of evidence sessions. NLI uses the historical A23 mapping.
"""
from pathlib import Path
import collections, csv, json, math, re, sys, unicodedata

def norm(s):
    return ' '.join(re.findall(r'\w+',unicodedata.normalize("NFKC",str(s)).casefold()))
def quantile(xs,q):
    return sorted(xs)[math.ceil(len(xs)*q)-1]
def by_turn(assets):
    # Reconstruct the answer-turn offsets, never passed to inference. Match
    # the filtered oracle as an ordered subsequence. Refuse ambiguous copies.
    def items(path):
        item = []
        for line in path.open():
            if line.startswith("Q\t"):
                yield item
                item = []
            else:
                item.append(line)
        assert not item
    for full, oracle in zip(items(assets/"long.in"),items(assets/"long.oracle"),strict=True):
        target, raw, direct = set(), [], []
        counts=collections.Counter(full)
        index=0
        for i,line in enumerate(full):
            _,session,text = line.rstrip("\n").split("\t",2)
            hits = [(int(session),i)]*(1+max(0,(len(text)-512+447)//448))
            raw.extend(hits)
            if index < len(oracle) and line == oracle[index]:
                if counts[line]!=1:
                    raise ValueError("ambiguous turn, use explicit private annotation")
                index += 1
                target.add(i)
                direct.extend(hits)
        assert index==len(oracle)
        yield raw,direct,target

def grade(suite,case,row,turns,oracle):
    group, truth, *expected = case
    text=row[7]
    if suite=="nli":
        assert text in ("0","1","2","-")
        ok = text!="-" and (min(int(text),1) if group.startswith("hans-") else int(text))==truth
        return ok,ok,False,False,False,False
    ids={}
    for entry in row[6].split(","):
        if not entry:
            continue
        key,session,page=map(int,entry.split(":"))
        if turns is not None:
            owner,turn=turns[int(oracle)][page]
            assert session==owner
            ids[key]=turn
        else:
            ids[key]=session
    cited={ids[int(x)] for x in re.findall(r'(?:\[(?:\d{4}-\d\d-\d\d )?| • )#(\d+)(?= |\])',text)}
    plain=re.sub(r' \[(?:\d{4}-\d\d-\d\d )?#\d+\]','',text).removeprefix('> ')
    refused=norm(plain) in ('je ne sais pas','i don t know')
    if group=="absent" or truth is None:
        return refused and not cited,refused,False,False,bool(cited),refused
    exact=not refused and (norm(plain)==norm(truth) if suite in ("long","grid") else plain==str(truth))
    targets = turns[2] if turns else set(expected[0]) if expected else set()
    pure=bool(targets) and cited==targets
    selected=bool(targets) and targets<=set(ids.values())
    ok=exact and (pure or suite in ("long","grid"))
    return ok,exact,pure,selected,bool(cited),refused

def audit(assets,results,suite,width,budget,arms):
    cases=list(map(json.loads,(assets/(suite+".gold")).open()))
    index=list(by_turn(assets)) if suite=="long" else [None]*len(cases)
    assert len(index)==len(cases)
    prefix=f"{suite}-{width}-{budget}"
    paired={}
    for arm in arms:
        key=f"{prefix}-{arm}"
        metrics=(results/(key+".log")).read_text().splitlines()
        # A26 on the historical six-argument grammar announces its profile
        # before the load record. Older readers emit only the load record.
        if metrics and metrics[0] == "a26_profile=baseline_explicit; prefer --a26-baseline-read for replay":
            metrics=metrics[1:]
        if len(metrics)!=len(cases)+2 or not metrics[0].startswith("load_us="):
            raise ValueError("unexpected reader profile or observation count")
        _,elapsed,_,ram=metrics[-1].split()
        lines=(results/(key+".out")).read_text().splitlines()
        stats=[]
        for i,(case,line,log,turns) in enumerate(zip(cases,lines,metrics[1:-1],index,strict=True)):
            row=line.split("\t")
            assert len(row)==8 and 0<=int(row[2])<=int(budget)
            tag,outcome,e,p,a,visits,links=log.split("\t")
            assert tag=="a24"
            v=grade(suite,case,row,turns,arm=="oracle")
            ok,exact,pure,selected,cited,refused=map(int,v)
            stats.append(dict(i=i,group=case[0],ok=ok,answer=exact,proof=pure,eligible=selected,cited=cited,
                              refusal=refused,exact_cited=exact*pure,us=round(int(row[0])/1000,3),
                              bytes=int(row[2]),state=outcome,events=int(e),steps=int(p),analogies=int(a),
                              proposals=0 if links=="-" else len(links.split(",")),visits=int(visits)))
        paired[arm]=stats
        ns=[z["us"] for z in stats]
        print(key,len(stats),"ok",sum(z["ok"] for z in stats),"p50/p95",round(quantile(ns,.5),1),round(quantile(ns,.95),1),
              "reader_qps",round(1e6*len(ns)/sum(ns),1),"wall_qps",round(len(ns)/float(elapsed),2),
              "MiB",round(int(ram)/1024,2),"load_ms",round(int(metrics[0].split()[0][8:])/1000,1))
    with (results/(prefix+".tsv")).open('w') as f:
        w=csv.writer(f,delimiter='\t',lineterminator='\n')
        w.writerow(["arm",*next(iter(paired.values()))[0],"delta"])
        for arm,stats in paired.items():
            for i,z in enumerate(stats):
                w.writerow([arm,*z.values(),z["ok"]-paired["off"][i]["ok"] if "off" in paired else ""])

if __name__=="__main__":
    assets,results,suite,width,budget,*arms=sys.argv[1:]
    audit(Path(assets),Path(results),suite,width,budget,arms or "off e p a ep ea pa epa oracle".split())

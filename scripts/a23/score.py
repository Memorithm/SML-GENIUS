"""Paired exact comparison. Reads labels only after collecting all three outputs."""
from pathlib import Path
import collections,json,math,re,sys,unicodedata
root=Path(sys.argv[1])
def norm(s):return ' '.join(re.findall(r'\w+',unicodedata.normalize("NFKC",str(s)).casefold()))
def grade(suite,cols,case):
    ns,units,n,wakes,paths,conflict,refs,text=cols
    assert 0<=int(n)<=1024
    name,y,*required=case
    if suite=="nli":
        assert text in "012-"
        return int(text!="-" and (min(int(text),1) if name.startswith("hans-") else int(text))==y)
    origin={int(t.split(':')[0]):int(t.split(':')[1]) for t in refs.split(',') if t}
    cited=[int(v) for v in re.findall(r'(?:\[(?:\d{4}-\d\d-\d\d )?| • )#(\d+)(?= |\])',text)]
    assert all(v in origin for v in cited),(name,text,origin)
    answer=re.sub(r' \[(?:\d{4}-\d\d-\d\d )?#\d+\]','',text).removeprefix('> ')
    refused=norm(answer) in ['je ne sais pas','i don t know']
    if name=="absent" or y is None:return int(refused and not cited)
    if suite=="long":return int(not refused and norm(y)==norm(answer))
    return int(answer==str(y) and {origin[i] for i in cited}==set(required[0]))
def p(values,q):return sorted(values)[math.ceil(len(values)*q)-1]
for suite in sys.argv[2:]:
    arms=["local","ccos","oracle"]
    raw=[[line.rstrip('\n').split('\t') for line in open(root/f"{suite}.{arm}.out")] for arm in arms]
    rows=list(zip(map(json.loads,open(root/f"{suite}.gold")),*raw,strict=True))
    groups=collections.defaultdict(list)
    for i,(case,*xs) in enumerate(rows):
        v=[grade(suite,x,case) for x in xs]
        keys={case[0],"all",case[0].split('-')[0]}
        if suite=="long" and case[0]!="absent":keys.add("answerable")
        if case[0].startswith("industry"):keys.add(case[0][:11])
        for k in keys:groups[k].append(v)
        if v[0]!=v[1] and suite in ("long","nli"):print("change",suite,i,case[0],v)
    for k,g in sorted(groups.items()):
        print(suite,k,len(g),*map(sum,zip(*g)),sum(b>a for a,b,c in g),sum(a>b for a,b,c in g))
    for arm,xs in zip(arms,raw):
        log=open(root/f"{suite}.{arm}.log").read().splitlines()
        _,elapsed,_,ram=log[-1].split()
        ns=[int(x[0]) for x in xs]
        print("cost",suite,arm,"p50/p95_us",round(p(ns,.5)/1000,1),round(p(ns,.95)/1000,1),"qps",round(len(ns)*1e9/sum(ns),1),"wall_s",round(float(elapsed),3),"load_s",round(int(log[0].split()[0][8:])/1e6,3),"MiB",round(int(ram)/1024,2),"units",max(int(x[1]) for x in xs),"active",max(int(x[2]) for x in xs),"wakes",sum(int(x[3]) for x in xs))

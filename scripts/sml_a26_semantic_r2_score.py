import collections,json,statistics,hashlib,sys
from pathlib import Path
if len(sys.argv)!=6:raise SystemExit("usage: score INPUT_JSONL GOLD_TSV ORIGINAL_DEPTH_TSV CANDIDATE_DEPTH_TSV MAX_DEPTH")
input_path,gold_path,original_path,candidate_path=map(Path,sys.argv[1:5])
max_depth=int(sys.argv[5]);assert max_depth>0
gold={int(i):int(y) for i,y in (r.split() for r in gold_path.open())}
ids=[json.loads(r)['id'] for r in input_path.open()]
assert len(ids)==len(set(ids))==len(gold)==9842 and set(ids)==set(gold)
base={}
for l in original_path.open():
 a=l.rstrip('\n').split('\t')
 if a[1]=='1':base[int(a[0])]=int(a[2])
assert len(base)==9842 and sum(base[i]==gold[i] for i in ids)==2672
c=[collections.Counter() for _ in range(max_depth+1)];times=[[] for _ in c];execs=[[] for _ in c]
with candidate_path.open() as f:
 for i in ids:
  prior=None
  for d in range(1,max_depth+1):
   row=f.readline();assert row,('missing',i,d)
   x=list(map(int,row.rstrip('\n').split('\t')))
   assert len(x)==11 and x[:2]==[i,d],x
   _,_,actual,pending,proposal,relation,hyp,verdict,terminal,evidence,ns=x
   assert 1<=actual<=d and pending>=0 and proposal in (-1,0,1,2) and relation in (-1,0,1,2) and hyp in (-1,0,1,2)
   assert verdict in (-2,-1,0,2) and terminal in (0,1) and evidence>=0 and ns>=0
   if d==1:assert proposal==base[i],('native baseline drift',i,proposal,base[i])
   if prior:
    assert actual>=prior[2] and ns>=prior[-1]
    if prior[8]:assert x[2:]==prior[2:],('terminal mutated',i,d)
   if terminal:assert pending==0
   y=gold[i];b=base[i];a=c[d]
   a['n']+=1;a['correct']+=proposal==y;a['abstention']+=proposal==-1;a['changed']+=proposal!=b
   a['gained']+=proposal==y and b!=y;a['lost']+=proposal!=y and b==y
   a['relation_covered']+=relation!=-1;a['relation_correct']+=relation==y
   a['hypothesis_covered']+=hyp!=-1;a['hypothesis_correct']+=hyp==y
   a['certified']+=verdict in (0,2);a['certified_correct']+=verdict==y
   a['certified_wrong']+=verdict in (0,2) and verdict!=y
   a['inconsistent']+=verdict==-2;a['terminal']+=terminal
   a['class_'+str(proposal)]+=1
   times[d].append(ns/1e6);execs[d].append(actual)
   prior=x
 assert not f.readline(),'extra records'
results=[]
for d in range(1,max_depth+1):
 a=c[d];assert a['n']==9842 and a['correct']==2672+a['gained']-a['lost']
 a=dict(a);a.update(depth=d,accuracy=a['correct']/9842,p50_actual_cumulative_ms=statistics.median(times[d]),actual_min=min(execs[d]),actual_max=max(execs[d]),actual_p50=statistics.median(execs[d]))
 results.append(a)
print(json.dumps(dict(complete=True,rows=9842,depths=results,output_sha256=hashlib.sha256(candidate_path.read_bytes()).hexdigest()),sort_keys=True))

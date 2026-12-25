#!/usr/bin/env python3
"""Independent all-pair oracle for partitioned on-disk Jaccard, synthetic only."""
import hashlib
import itertools
from pathlib import Path
import subprocess
import sys
import tempfile

BIN=Path(sys.argv[1]).resolve(strict=True)
H=lambda b:hashlib.sha256(b).hexdigest()
S=lambda p:H(p.read_bytes())
def ident(x):return H(b"SML_CORPUS_INDEX_KEY_V1\0\x00"+x.encode())
def words(s):
    v=s.lower().split();return set(zip(*(v[i:] for i in range(5))))
def run(args,ok=True):
    p=subprocess.run([str(x) for x in args],capture_output=True,text=True,timeout=60)
    assert (p.returncode==0)==ok,(args,p.returncode,p.stdout,p.stderr)
    return p.stdout+p.stderr
HEADER="document\tpath\tbytes\tsha256\tsource\trevision\turl\ttitle\tcreator\tauthor_group\tsource_family\ttranslation_group\tlanguage\tdomain\tlicense\n"
docs={}
# Three overlapping windows, exact A-B and B-C with nonmatching A-C, plus many disjoint groups.
for group in range(20):
    toks=[f"g{group:03}term{i:03}" for i in range(28)]
    for k in range(3):docs[f"d-{group:03}-{k}"]=" ".join(toks[2*k:2*k+24])
docs["duplicate-exact"]=docs["d-000-0"]
docs["duplicate-space"]="  "+docs["d-000-0"].upper().replace(" "," \t ")+"\n"
oracle=set()
for a,b in itertools.combinations(sorted(docs),2):
    x,y=words(docs[a]),words(docs[b])
    if 5*len(x&y)>=4*len(x|y): oracle.add(tuple(sorted((ident(a),ident(b)))))
assert len(oracle)==45
with tempfile.TemporaryDirectory(prefix="sml-external-prefix-fixture-") as td:
    root=Path(td);roots=[]
    for rank in range(4):
        d=root/f"rank-{rank}";d.mkdir();(d/"documents").mkdir();lines=[]
        for i,k in enumerate(sorted(docs)):
            if i%4!=rank:continue
            raw=docs[k].encode();rel=f"documents/{k}.txt";(d/rel).write_bytes(raw)
            lines.append("\t".join((k,rel,str(len(raw)),H(raw),"synthetic","d"*40,"https://example.invalid/"+k,k,"fixture","author-"+k,"family-"+k,"translation-"+k,"fr","technical","CC0-1.0")))
        (d/"candidates.tsv").write_text(HEADER+"\n".join(lines)+"\n")
        roots.append(d)
    def go(name,inputs=roots,ok=True,cap=16777216,part=1048576,rare=False):
        out=root/name;args=[BIN]+(["--rare-first"] if rare else [])+[out,1048576,cap,part]
        for d in inputs:args.extend([d,S(d/"candidates.tsv")])
        log=run(args,ok);assert out.exists()==ok
        return out,log
    a,log=go("all");b,_=go("reordered",roots[::-1]);c,_=go("rare",roots[::-1],rare=True)
    exact=lambda p:{tuple(x.split("\t")) for x in (p/"exact.tsv").read_text().splitlines()[1:]}
    assert exact(a)==oracle==exact(b)==exact(c);assert (a/"exact.tsv").read_bytes()==(b/"exact.tsv").read_bytes()==(c/"exact.tsv").read_bytes()
    receipt=dict(line.split("\t") for line in (a/"receipt.tsv").read_text().splitlines())
    assert receipt["complete_prefix_join"]=="true" and receipt["rights_admitted"]==receipt["training_started"]=="false"
    assert receipt["exact_sha256"]==S(a/"exact.tsv")
    _,msg=go("duplicate",roots+[roots[0]],False);assert "duplicate candidate" in msg
    _,msg=go("spoolcap",ok=False,cap=512);assert "spool byte cap" in msg
    _,msg=go("partcap",ok=False,part=36);assert "partition byte cap" in msg
    path=next((roots[0]/"documents").glob("*.txt"));original=path.read_bytes();path.write_bytes(b"X"+original[1:])
    _,msg=go("bodydrift",ok=False);assert "body digest mismatch" in msg;path.write_bytes(original)
    assert not list(root.glob(".prefix-stage-*"))
    print(log.strip())
    print(f"CORPUS_R4_EXTERNAL_PREFIX_SYNTHETIC_OK originals={len(docs)} all_pairs={len(docs)*(len(docs)-1)//2} positives={len(oracle)} reversed_equal=true rare_frequency_equal=true negative_controls=4 training_started=false")

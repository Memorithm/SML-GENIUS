#!/usr/bin/env python3
"""Authored short-document and exact non-empty 5-gram controls, no training."""
import csv
import hashlib
import itertools
from pathlib import Path
import subprocess
import sys
import tempfile

PREFIX, INDEX = [Path(p).resolve(strict=True) for p in sys.argv[1:]]
H = lambda b: hashlib.sha256(b).hexdigest()
S = lambda p: H(p.read_bytes())
def idhash(name):
    return H(b'SML_CORPUS_INDEX_KEY_V1\0\x00' + name.encode())
def grams(s):
    w = s.lower().split()
    return set(zip(*(w[i:] for i in range(5))))
def run(args, ok=True):
    r = subprocess.run([str(x) for x in args], capture_output=True, text=True, timeout=60)
    assert (r.returncode == 0) == ok, (r.returncode, r.stdout, r.stderr)
    return r.stdout + r.stderr
HEADER = 'document\tpath\tbytes\tsha256\tsource\trevision\turl\ttitle\tcreator\tauthor_group\tsource_family\ttranslation_group\tlanguage\tdomain\tlicense\n'
texts = {'short-a':'one two', 'short-b':' ONE   TWO ', 'short-c':'one two three four', 'long-a':'one two three four five', 'long-b':'ONE TWO THREE FOUR FIVE', 'long-c':'one two three four other', 'long-d':'unrelated five word test fixture'}
with tempfile.TemporaryDirectory(prefix='sml-short-quarantine-') as td:
    p=Path(td)
    def root(name, records):
        d=p/name; (d/'docs').mkdir(parents=True); rows=[]
        for k,t in sorted(records.items()):
            b=(t+' '*128).encode(); rel='docs/'+k+'.txt';(d/rel).write_bytes(b)
            rows.append('\t'.join((k,rel,str(len(b)),H(b),'fixture','a'*40,'https://example.invalid/'+k,k,'fixture','author-'+k,'family-'+k,'translation-'+k,'en','technical','CC0-1.0')))
        (d/'candidates.tsv').write_text(HEADER+'\n'.join(rows)+'\n');return d
    a=root('a',{k:v for i,(k,v) in enumerate(texts.items()) if i%2==0}); b=root('b',{k:v for i,(k,v) in enumerate(texts.items()) if i%2==1})
    def go(name,inputs,flags,ok=True):
        dst=p/name;args=[PREFIX,*flags,dst,1048576,16777216,1048576]
        for d in inputs: args.extend([d,S(d/'candidates.tsv')])
        msg=run(args,ok);assert dst.exists()==ok;return dst,msg
    _,msg=go('strict',[a,b],[],False);assert 'too few words' in msg, msg
    x,_=go('mode',[a,b],['--short-quarantine']);y,_=go('rare',[b,a],['--rare-first','--short-quarantine'])
    want=set()
    for (n,t),(m,u) in itertools.combinations(texts.items(),2):
        g,j=grams(t),grams(u)
        if g and j and 5*len(g&j)>=4*len(g|j):want.add(tuple(sorted((idhash(n),idhash(m)))))
    assert len(want)==1
    for d in (x,y):
        assert set(tuple(r.split('\t')) for r in (d/'exact.tsv').read_text().splitlines()[1:])==want
        r=dict(line.split('\t') for line in (d/'receipt.tsv').read_text().splitlines());assert r['near_eligible_documents']=='4' and r['short_no_fivegrams_documents']=='3' and r['all_documents_near_evaluated']=='false' and r['all_originals_identity_provenance_index_required']=='true'
        assert r['short_ledger_sha256']==S(d/'short-documents.tsv');q=list(csv.DictReader((d/'short-documents.tsv').open(),delimiter='\t'));assert {k['document_sha256'] for k in q}=={idhash(n) for n in ('short-a','short-b','short-c')};assert {k['disposition'] for k in q}=={'WITHHELD_NO_FIVEGRAMS'}
    assert (x/'short-documents.tsv').read_bytes()==(y/'short-documents.tsv').read_bytes()
    seg=[]
    for d in (a,b):
        dst=p/('idx-'+d.name);run([INDEX,'build-candidates',d,S(d/'candidates.tsv'),dst,100,1048576]);seg.extend([dst/'index.bin',S(dst/'index.bin')])
    merged=p/'merged';run([INDEX,'merge',merged,100000,*seg]);r=dict(l.split('\t') for l in (merged/'receipt.tsv').read_text().splitlines());assert int(r['postings'])==len(texts)*6 and int(r['edges'])>=1
    only=root('only',{'short-only':'one'});z,_=go('all-short',[only],['--rare-first','--short-quarantine']);assert len((z/'exact.tsv').read_text().splitlines())==1
    rr=dict(line.split('\t') for line in (z/'receipt.tsv').read_text().splitlines());assert rr['near_eligible_documents']=='0' and rr['short_no_fivegrams_documents']=='1'
    _,msg=go('repeated',[a],['--short-quarantine','--short-quarantine'],False);assert 'unknown or repeated' in msg
    print('CORPUS_R6_SHORT_QUARANTINE_SYNTHETIC_OK exact_nonempty_oracle=true modes_equal=true short_roster=3 originals_indexed=7 all_short_refused_for_near=true')
